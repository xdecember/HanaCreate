#!/usr/bin/env python3
"""One entry point for Clip Studio Paint Android static analysis.

Commands:

    analyze   read an APK and write the SQLite evidence database and note
    summary   print the shape of an evidence database
    sql       run one read-only SQL query and print the rows
    findings  list the recorded conclusions, optionally by confidence
    audit     fail when a findings statement has no database row behind it
    manifest  print the parsed binary AndroidManifest facts
    fixtures  write a JSON manifest of the APK members, with group and SHA-256
    extract   copy members out of the APK into a chosen directory
    verify    run the Rust byte check, the Zig ZIP check and the APK structure checks
    zipcheck  check the APK ZIP structure with the Zig tool
    schema    build a brush schema map from .sut files

The APK and its content stay outside the repository. Only the manifest, the database
and the generated note are committed. The Python path uses no third-party package.
The byte check is a Rust binary and the ZIP check is a Zig binary, both built from this
directory. The Rust verifier and the Zig checker read any ZIP container, so the same
binaries work on an IPA when another toolkit points them at one.

Examples:

    python3 tools/clipstudio/toolkit.py analyze \\
      --apk ../Databases/base.apk \\
      --sqlite ../Databases/clipstudio-5.1.4-evidence.sqlite \\
      --markdown docs/CLIPSTUDIO_ANDROID_EVIDENCE.md

    python3 tools/clipstudio/toolkit.py verify \\
      --apk ../Databases/base.apk \\
      --manifest tools/clipstudio/fixtures.json \\
      --sqlite ../Databases/clipstudio-verify.sqlite
"""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import os
import platform
import shutil
import sqlite3
import subprocess
import sys
import time
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import analyze  # noqa: E402
import sut_schema  # noqa: E402

MANIFEST_VERSION = 1
TOOL_DIR = Path(__file__).resolve().parent
REPO_ROOT = TOOL_DIR.parents[1]
RUST_BIN = REPO_ROOT / "target" / "release" / "archive-verify"
ZIG_SOURCE = TOOL_DIR.parent / "zipcheck.zig"
ZIG_BIN = REPO_ROOT / "target" / "clipstudio-zipcheck"

GROUPS = ("manifest", "dex", "native", "asset-bundle", "asset", "resource", "signature", "meta", "kotlin", "other")


def member_group(path: str) -> str:
    """Classify one member. The group drives the extract selection and the fixture review."""
    if path in ("AndroidManifest.xml", "resources.arsc") or path.startswith("res/"):
        return "resource"
    if path.startswith("classes") and path.endswith(".dex"):
        return "dex"
    if path.startswith("lib/") and path.endswith(".so"):
        return "native"
    if path.startswith("assets/") and path.endswith(".zip"):
        return "asset-bundle"
    if path.startswith("assets/"):
        return "asset"
    if path.startswith("META-INF/"):
        # A v1 signature file sits directly in META-INF/. A MANIFEST.MF deeper in the
        # tree, such as META-INF/versions/9/OSGI-INF/MANIFEST.MF, is not a signature.
        rest = path[len("META-INF/"):]
        if "/" not in rest and rest.endswith((".RSA", ".DSA", ".EC", ".SF", ".MF")):
            return "signature"
        return "meta"
    if path.startswith("kotlin/"):
        return "kotlin"
    return "other"


def rust_verifier() -> Path:
    """The release byte verifier, built once if it is missing."""
    override = os.environ.get("CLIPSTUDIO_VERIFY")
    if override:
        path = Path(override)
        if not path.is_file():
            raise SystemExit("error: CLIPSTUDIO_VERIFY is not a file: %s" % path)
        return path
    if not RUST_BIN.is_file():
        cargo = os.environ.get("CARGO") or shutil.which("cargo")
        if not cargo:
            raise SystemExit("error: cargo is required to build archive-verify")
        print("building the Rust byte verifier", file=sys.stderr)
        subprocess.run(
            [cargo, "build", "--release", "-p", "archive-verify"], cwd=REPO_ROOT, check=True
        )
    return RUST_BIN


def find_zig() -> str:
    """A Zig compiler that answers `version`; the host's `zig` shim may not."""
    candidates: list[str] = []
    for name in ("ZIG", "PROCREATE_ZIG"):
        value = os.environ.get(name)
        if value:
            candidates.append(value)
    which = shutil.which("zig")
    if which:
        candidates.append(which)
    candidates.extend(str(path) for path in sorted(Path("/host/alpine/opt/zig").glob("*/zig"), reverse=True))
    for candidate in candidates:
        try:
            probe = subprocess.run([candidate, "version"], capture_output=True, text=True, timeout=10)
        except OSError:
            continue
        if probe.returncode == 0 and probe.stdout.strip().startswith("0."):
            return candidate
    raise SystemExit("error: no working Zig compiler; set ZIG to the compiler path")


def zig_checker() -> Path:
    """The ZIP structure checker, built for the host architecture when it is stale."""
    if ZIG_BIN.is_file() and ZIG_BIN.stat().st_mtime >= ZIG_SOURCE.stat().st_mtime:
        return ZIG_BIN
    zig = find_zig()
    machine = platform.machine().lower()
    target = "aarch64-linux-musl" if machine in ("aarch64", "arm64") else "x86_64-linux-musl"
    print("building the Zig ZIP checker", file=sys.stderr)
    subprocess.run(
        [
            zig, "build-exe", str(ZIG_SOURCE), "-target", target, "-mcpu=generic",
            "-O", "ReleaseSafe", "-lc", f"-femit-bin={ZIG_BIN}",
            "--cache-dir", str(REPO_ROOT / "target" / "zig-cache"),
        ],
        cwd=REPO_ROOT,
        check=True,
    )
    return ZIG_BIN


def runtime_env() -> dict:
    """The loader path the Rust binary needs on this host.

    The binary is linked against the host's musl libc, libsqlite3 and libgcc, which live
    under /host/alpine. A plain exec does not search that directory, so add it when present.
    """
    env = dict(os.environ)
    libraries = [path for path in ("/host/alpine/lib", "/host/alpine/usr/lib") if Path(path).is_dir()]
    if not libraries:
        return env
    existing = env.get("LD_LIBRARY_PATH", "")
    parts = [part for part in existing.split(":") if part]
    for path in libraries:
        if path not in parts:
            parts.append(path)
    env["LD_LIBRARY_PATH"] = ":".join(parts)
    return env


def run_rust(apk: Path, manifest_path: Path, sqlite_path: Path | None) -> dict:
    command = [
        str(rust_verifier()), "--apk", str(apk), "--manifest", str(manifest_path),
        "--check-apk-hash",
    ]
    if sqlite_path is not None:
        command.extend(["--sqlite", str(sqlite_path)])
    result = subprocess.run(command, capture_output=True, text=True, env=runtime_env())
    if result.returncode == 2:
        raise SystemExit("error: archive-verify: %s" % (result.stderr.strip() or result.stdout.strip()))
    if not result.stdout.strip():
        raise SystemExit("error: archive-verify printed no summary")
    try:
        summary = json.loads(result.stdout)
    except json.JSONDecodeError as error:
        raise SystemExit("error: archive-verify output: %s" % error) from error
    if result.returncode not in (0, 1):
        raise SystemExit("error: archive-verify exited %d" % result.returncode)
    return summary


def run_zig(apk: Path) -> tuple[dict, int]:
    result = subprocess.run([str(zig_checker()), str(apk)], capture_output=True, text=True)
    if not result.stdout.strip():
        raise SystemExit("error: zipcheck: %s" % result.stderr.strip())
    try:
        summary = json.loads(result.stdout)
    except json.JSONDecodeError as error:
        raise SystemExit("error: zipcheck output: %s" % error) from error
    if result.returncode not in (0, 1):
        raise SystemExit("error: zipcheck exited %d" % result.returncode)
    return summary, result.returncode


def open_read_only(database: Path) -> sqlite3.Connection:
    if not database.is_file():
        raise SystemExit("error: %s is not a file" % database)
    return sqlite3.connect("file:%s?mode=ro" % database, uri=True)


def command_summary(database: Path) -> int:
    db = open_read_only(database)
    meta = dict(db.execute("SELECT key, value FROM meta"))
    app = db.execute(
        "SELECT package, version_name, version_code, min_sdk, target_sdk, compile_sdk,"
        " activities, services, receivers, providers, signature_scheme FROM app"
    ).fetchone()
    counts = {
        "members": db.execute("SELECT COUNT(*) FROM members").fetchone()[0],
        "native_libs": db.execute("SELECT COUNT(*) FROM native_libs").fetchone()[0],
        "dex": db.execute("SELECT COUNT(*) FROM dex").fetchone()[0],
        "asset_bundles": db.execute("SELECT COUNT(*) FROM asset_bundles").fetchone()[0],
        "findings": db.execute("SELECT COUNT(*) FROM findings").fetchone()[0],
    }
    bundles = db.execute(
        "SELECT path, entries, uncompressed_bytes FROM asset_bundles ORDER BY bytes DESC"
    ).fetchall()
    print(json.dumps({
        "meta": meta,
        "app": {
            "package": app[0], "version": app[1], "version_code": app[2],
            "min_sdk": app[3], "target_sdk": app[4], "compile_sdk": app[5],
            "activities": app[6], "services": app[7], "receivers": app[8],
            "providers": app[9], "signature": app[10],
        },
        "counts": counts,
        "asset_bundles": [{"path": row[0], "entries": row[1], "uncompressed_bytes": row[2]} for row in bundles],
    }, indent=2))
    return 0


def command_sql(database: Path, query: str) -> int:
    db = open_read_only(database)
    if not query.lstrip().lower().startswith(("select", "pragma", "with")):
        raise SystemExit("error: only SELECT, WITH and PRAGMA are allowed")
    cursor = db.execute(query)
    rows = cursor.fetchall()
    if not rows:
        return 0
    print("\t".join(str(name[0]) for name in cursor.description or []))
    for row in rows:
        print("\t".join("" if value is None else str(value) for value in row))
    return 0


def command_findings(database: Path, confidence: str | None) -> int:
    db = open_read_only(database)
    sql = "SELECT id, topic, confidence, statement FROM findings"
    params: tuple = ()
    if confidence:
        sql += " WHERE confidence = ?"
        params = (confidence,)
    sql += " ORDER BY id"
    for row in db.execute(sql, params):
        print("%s\t%s\t%s\t%s" % row)
    return 0


def command_audit(database: Path) -> int:
    """Fail when a findings statement names a path, count or hash that no row holds."""
    db = open_read_only(database)
    failures = analyze.audit_database(db)
    print(json.dumps({
        "database": str(database),
        "failures": failures,
        "ok": not failures,
    }, indent=2))
    return 1 if failures else 0


def command_manifest(apk: Path) -> int:
    archive = zipfile.ZipFile(apk)
    manifest = analyze.read_manifest(archive.read("AndroidManifest.xml"))
    manifest["signing_block"] = analyze.read_signing_block(apk)
    print(json.dumps(manifest, indent=2))
    return 0


def build_manifest(apk: Path) -> dict:
    """Hash every member once. One pass gives the identity of the whole container."""
    archive = zipfile.ZipFile(apk)
    infos = archive.infolist()
    manifest = analyze.read_manifest(archive.read("AndroidManifest.xml"))
    members = []
    for info in sorted(infos, key=lambda entry: entry.filename):
        if info.is_dir():
            continue
        data = archive.read(info.filename)
        members.append({
            "path": info.filename,
            "bytes": len(data),
            "sha256": hashlib.sha256(data).hexdigest(),
            "group": member_group(info.filename),
            "method": info.compress_type,
            "crc32": "%08x" % info.CRC,
        })
    return {
        "tool": "tools/clipstudio/toolkit.py",
        "manifest_version": MANIFEST_VERSION,
        "archive": {
            "name": apk.name,
            "bytes": apk.stat().st_size,
            "sha256": analyze.sha256_file(apk),
            "package": manifest["package"],
            "version": manifest["version_name"],
            "version_code": manifest["version_code"],
            "min_sdk": manifest["min_sdk"],
            "target_sdk": manifest["target_sdk"],
            "compile_sdk": manifest["compile_sdk"],
            "signature": ",".join(sorted({label for label, _size in analyze.read_signing_block(apk)})) or "none found",
        },
        "member_count": len(members),
        "member_bytes": sum(item["bytes"] for item in members),
        "groups": {
            group: {
                "members": sum(1 for item in members if item["group"] == group),
                "bytes": sum(item["bytes"] for item in members if item["group"] == group),
            }
            for group in GROUPS
            if any(item["group"] == group for item in members)
        },
        "members": members,
    }


def write_manifest(manifest: dict, path: Path) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(manifest, indent=2, sort_keys=True) + "\n", encoding="utf-8")


def command_fixtures(apk: Path, manifest_path: Path) -> int:
    manifest = build_manifest(apk)
    write_manifest(manifest, manifest_path)
    print(json.dumps({
        "manifest": str(manifest_path),
        "members": manifest["member_count"],
        "member_bytes": manifest["member_bytes"],
        "groups": manifest["groups"],
    }, indent=2))
    return 0


def command_extract(apk: Path, output: Path, manifest_path: Path | None, only: str) -> int:
    manifest = build_manifest(apk) if manifest_path is None else json.loads(
        manifest_path.read_text(encoding="utf-8")
    )
    archive = zipfile.ZipFile(apk)
    written = 0
    for item in manifest["members"]:
        if only != "all" and item["group"] != only:
            continue
        target = output / item["path"]
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(archive.read(item["path"]))
        written += 1
    if manifest_path is not None:
        write_manifest(manifest, manifest_path)
    print(json.dumps({
        "output": str(output),
        "written": written,
        "manifest": str(manifest_path) if manifest_path else None,
    }, indent=2))
    return 0


def check_apk_structure(apk: Path, manifest_doc: dict) -> list[str]:
    """Check the binary manifest, the DEX headers and the nested bundles.

    The Rust verifier proves the bytes. This check proves that the bytes still parse as
    the structures the analysis claims, which a byte hash of an unchanged copy does not show
    for a different APK.
    """
    failures: list[str] = []
    archive = zipfile.ZipFile(apk)
    names = set(archive.namelist())
    try:
        facts = analyze.read_manifest(archive.read("AndroidManifest.xml"))
    except (ValueError, KeyError) as error:
        return ["AndroidManifest.xml: %s" % error]
    if facts["package"] != manifest_doc.get("package"):
        failures.append("AndroidManifest.xml: package %r != %r" % (facts["package"], manifest_doc.get("package")))
    if facts["version_name"] != manifest_doc.get("version"):
        failures.append("AndroidManifest.xml: version %r != %r" % (facts["version_name"], manifest_doc.get("version")))
    if facts["min_sdk"] != manifest_doc.get("min_sdk"):
        failures.append("AndroidManifest.xml: minSdk %r != %r" % (facts["min_sdk"], manifest_doc.get("min_sdk")))
    for name in sorted(entry for entry in names if entry.startswith("classes") and entry.endswith(".dex")):
        try:
            dex = analyze.read_dex(archive.read(name))
        except ValueError as error:
            failures.append("%s: %s" % (name, error))
            continue
        if dex["bytes"] != archive.getinfo(name).file_size:
            failures.append("%s: header size %d != member size %d" % (name, dex["bytes"], archive.getinfo(name).file_size))
    for name in analyze.ASSET_BUNDLES:
        if name not in names:
            failures.append("%s: asset bundle is missing" % name)
            continue
        try:
            nested = zipfile.ZipFile(io.BytesIO(archive.read(name)))
            nested.infolist()
        except (zipfile.BadZipFile, OSError) as error:
            failures.append("%s: %s" % (name, error))
    if not any(name.startswith("lib/") and name.endswith(".so") for name in names):
        failures.append("lib/: no native library is present")
    return failures


def command_verify(apk: Path, manifest_path: Path, sqlite_path: Path | None, use_zig: bool) -> int:
    started = time.perf_counter()
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    if manifest.get("manifest_version") != MANIFEST_VERSION:
        raise SystemExit("error: manifest version %r is not supported" % manifest.get("manifest_version"))
    archive_doc = manifest.get("archive") or {}

    # One pass in Rust over the APK hash and every member byte.
    rust = run_rust(apk, manifest_path, sqlite_path)

    # The structure checks read the binary manifest, both DEX headers and the nested bundles.
    structure_failures = check_apk_structure(apk, archive_doc)

    # The Zig tool checks the ZIP directory and local headers, not file bytes.
    zip_summary = None
    zip_failures: list[str] = []
    if use_zig:
        zip_summary, _code = run_zig(apk)
        if not zip_summary.get("ok"):
            zip_failures.append(
                "ZIP structure: %d duplicate(s), %d bad record(s), %d bad local header(s), "
                "%d out-of-bounds range(s)"
                % (
                    zip_summary.get("duplicates", 0),
                    zip_summary.get("bad_records", 0),
                    zip_summary.get("bad_local_headers", 0),
                    zip_summary.get("out_of_bounds", 0),
                )
            )

    byte_failures = rust.get("failures", [])
    failures = byte_failures + structure_failures + zip_failures
    failure_count = rust.get("failure_count", 0) + len(structure_failures) + len(zip_failures)
    print(json.dumps({
        "manifest": str(manifest_path),
        "apk": archive_doc.get("name"),
        "package": archive_doc.get("package"),
        "version": archive_doc.get("version"),
        "members": manifest.get("member_count"),
        "groups": manifest.get("groups"),
        "byte_check": {
            "checked_bytes": rust.get("checked_bytes", 0),
            "failure_count": rust.get("failure_count", 0),
            "elapsed_ms": rust.get("elapsed_ms", 0),
        },
        "zip": zip_summary,
        "structure_failures": structure_failures[:20],
        "failures": failures[:20],
        "failure_count": failure_count,
        "sqlite": str(sqlite_path) if sqlite_path else None,
        "elapsed_ms": int((time.perf_counter() - started) * 1000),
    }, indent=2))
    return 1 if failure_count else 0


def command_zipcheck(apk: Path) -> int:
    summary, code = run_zig(apk)
    print(json.dumps(summary, indent=2))
    return code


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="command", required=True)

    analyze_parser = sub.add_parser("analyze", help="write the evidence database and note")
    analyze_parser.add_argument("--apk", required=True, type=Path)
    analyze_parser.add_argument("--sqlite", required=True, type=Path)
    analyze_parser.add_argument("--markdown", type=Path)

    summary_parser = sub.add_parser("summary", help="print database counts")
    summary_parser.add_argument("--sqlite", required=True, type=Path)

    sql_parser = sub.add_parser("sql", help="run one read-only query")
    sql_parser.add_argument("--sqlite", required=True, type=Path)
    sql_parser.add_argument("--query", required=True)

    findings_parser = sub.add_parser("findings", help="list recorded conclusions")
    findings_parser.add_argument("--sqlite", required=True, type=Path)
    findings_parser.add_argument("--confidence", choices=("observed", "inferred", "unknown"))

    audit_parser = sub.add_parser("audit", help="check findings against the database rows")
    audit_parser.add_argument("--sqlite", required=True, type=Path)

    manifest_parser = sub.add_parser("manifest", help="print the parsed binary manifest")
    manifest_parser.add_argument("--apk", required=True, type=Path)

    fixtures_parser = sub.add_parser("fixtures", help="write the member manifest")
    fixtures_parser.add_argument("--apk", required=True, type=Path)
    fixtures_parser.add_argument("--manifest", required=True, type=Path)

    extract_parser = sub.add_parser("extract", help="copy members out of the APK")
    extract_parser.add_argument("--apk", required=True, type=Path)
    extract_parser.add_argument("--output", required=True, type=Path)
    extract_parser.add_argument("--manifest", type=Path)
    extract_parser.add_argument("--only", choices=("all",) + GROUPS, default="all")

    verify_parser = sub.add_parser("verify", help="check an APK against a manifest")
    verify_parser.add_argument("--apk", required=True, type=Path)
    verify_parser.add_argument("--manifest", required=True, type=Path)
    verify_parser.add_argument("--sqlite", type=Path, help="write the Rust byte rows to this database")
    verify_parser.add_argument("--no-zig", action="store_true", help="skip the Zig ZIP structure check")

    schema_parser = sub.add_parser("schema", help="build a brush schema map from .sut files")
    schema_parser.add_argument("--sut", required=True, help="a .sut file, directory or glob")
    schema_parser.add_argument("--sqlite", required=True, type=Path)
    schema_parser.add_argument("--markdown", type=Path)
    schema_parser.add_argument("--limit", type=int, default=40)

    zipcheck_parser = sub.add_parser("zipcheck", help="check the APK ZIP structure with Zig")
    zipcheck_parser.add_argument("--apk", required=True, type=Path)

    args = parser.parse_args(argv)
    if args.command == "analyze":
        return analyze.analyse(args.apk, args.sqlite, args.markdown)
    if args.command == "summary":
        return command_summary(args.sqlite)
    if args.command == "sql":
        return command_sql(args.sqlite, args.query)
    if args.command == "findings":
        return command_findings(args.sqlite, args.confidence)
    if args.command == "audit":
        return command_audit(args.sqlite)
    if args.command == "manifest":
        return command_manifest(args.apk)
    if args.command == "fixtures":
        return command_fixtures(args.apk, args.manifest)
    if args.command == "extract":
        return command_extract(args.apk, args.output, args.manifest, args.only)
    if args.command == "verify":
        return command_verify(args.apk, args.manifest, args.sqlite, not args.no_zig)
    if args.command == "schema":
        files = sut_schema.find_sut_files(args.sut)
        if not files:
            raise SystemExit("error: no .sut files found for %s" % args.sut)
        rows = sut_schema.read_sut_schema(files)
        args.sqlite.parent.mkdir(parents=True, exist_ok=True)
        sut_schema.write_database(args.sqlite, rows, files)
        if args.markdown:
            sut_schema.write_note(args.markdown, rows, files)
        print("sut files: %d" % len(files))
        print("schema columns: %d" % len(rows))
        print("database: %s" % args.sqlite)
        return sut_schema.command_schema(args.sqlite, args.limit)
    if args.command == "zipcheck":
        return command_zipcheck(args.apk)
    return 2


if __name__ == "__main__":
    raise SystemExit(main())
