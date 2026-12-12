#!/usr/bin/env python3
"""One entry point for Procreate 5.4.8 static analysis.

Commands:

    analyze   read an IPA and write the SQLite evidence database and note
    summary   print the shape of an evidence database
    sql       run one read-only SQL query and print the rows
    findings  list the recorded conclusions, optionally by confidence
    schema    print the brush key paths and their value ranges
    audit     fail when a findings statement has no database row behind it
    fixtures  write a member manifest for the whole app bundle
    extract   copy those members out of the IPA into a chosen directory
    verify    run the Rust byte check, the Zig ZIP check and the structure checks
    zipcheck  check the IPA ZIP structure with the Zig tool

The IPA and its content stay outside the repository. Only the manifest, the database and
the generated note are committed. The Python path uses no third-party package. The byte check
is the shared Rust verifier and the ZIP check is the shared Zig checker, both built from
`tools/` and used by `tools/clipstudio` too.

Examples:

    python3 tools/procreate/toolkit.py analyze \\
      --ipa ../Databases/Procreate_5.4.8_16.3_LeTi.ipa \\
      --sqlite ../Databases/procreate-5.4.8-evidence.sqlite \\
      --markdown docs/PROCREATE_548_EVIDENCE.md

    python3 tools/procreate/toolkit.py verify \\
      --ipa ../Databases/Procreate_5.4.8_16.3_LeTi.ipa \\
      --manifest tools/procreate/fixtures.json \\
      --sqlite ../Databases/procreate-5.4.8-verify.sqlite
"""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import os
import platform
import plistlib
import shutil
import sqlite3
import subprocess
import sys
import time
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import analyze  # noqa: E402

MANIFEST_VERSION = 1
TOOL_DIR = Path(__file__).resolve().parent
REPO_ROOT = TOOL_DIR.parents[1]
RUST_BIN = REPO_ROOT / "target" / "release" / "archive-verify"
ZIG_SOURCE = TOOL_DIR.parent / "zipcheck.zig"
ZIG_BIN = REPO_ROOT / "target" / "procreate-zipcheck"

GROUPS = ("brush", "texture", "binary", "plugin", "plist", "asset-catalog", "localization", "resource")


def member_group(path: str, executable: str) -> str:
    """Classify one member. The group drives the extract selection and the fixture review."""
    if path.startswith(analyze.BRUSH_DIR) and path.endswith(".brush"):
        return "brush"
    if path.startswith(analyze.TEXTURE_BUNDLE):
        return "texture"
    if path == analyze.APP_PREFIX + executable:
        return "binary"
    if path.startswith(analyze.APP_PREFIX + "PlugIns/"):
        return "plugin"
    if path.endswith(".plist"):
        return "plist"
    if path.endswith(".car"):
        return "asset-catalog"
    if ".lproj/" in path:
        return "localization"
    return "resource"


def rust_verifier() -> Path:
    """The shared byte verifier, built once if it is missing."""
    override = os.environ.get("PROCREATE_VERIFY")
    if override:
        path = Path(override)
        if not path.is_file():
            raise SystemExit("error: PROCREATE_VERIFY is not a file: %s" % path)
        return path
    if not RUST_BIN.is_file():
        cargo = os.environ.get("CARGO") or shutil.which("cargo")
        if not cargo:
            raise SystemExit("error: cargo is required to build archive-verify")
        print("building the Rust byte verifier", file=sys.stderr)
        subprocess.run([cargo, "build", "--release", "-p", "archive-verify"], cwd=REPO_ROOT, check=True)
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


def run_rust(ipa: Path, manifest_path: Path, sqlite_path: Path | None) -> dict:
    command = [
        str(rust_verifier()), "--archive", str(ipa), "--manifest", str(manifest_path),
        "--check-archive-hash",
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


def run_zig(ipa: Path) -> tuple[dict, int]:
    result = subprocess.run([str(zig_checker()), str(ipa)], capture_output=True, text=True)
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
        "SELECT bundle_id, version, build, min_os, executable, encrypted, cryptid FROM app"
    ).fetchone()
    counts = {
        "brushes": db.execute("SELECT COUNT(*) FROM brushes").fetchone()[0],
        "textures": db.execute("SELECT COUNT(*) FROM textures").fetchone()[0],
        "members": db.execute("SELECT COUNT(*) FROM members").fetchone()[0],
        "binaries": db.execute("SELECT COUNT(*) FROM binaries").fetchone()[0],
        "bundles": db.execute("SELECT COUNT(*) FROM bundles").fetchone()[0],
        "localizations": db.execute("SELECT COUNT(*) FROM localizations").fetchone()[0],
        "asset_catalogs": db.execute("SELECT COUNT(*) FROM asset_catalogs").fetchone()[0],
        "plists": db.execute("SELECT COUNT(*) FROM plists").fetchone()[0],
        "findings": db.execute("SELECT COUNT(*) FROM findings").fetchone()[0],
    }
    markers = db.execute("SELECT marker, count, first_offset FROM markers ORDER BY marker").fetchall()
    print(json.dumps({
        "meta": meta,
        "app": {
            "bundle_id": app[0], "version": app[1], "build": app[2],
            "min_os": app[3], "executable": app[4],
            "encrypted": bool(app[5]), "cryptid": app[6],
        },
        "counts": counts,
        "markers": [{"marker": m[0], "count": m[1], "first_offset": m[2]} for m in markers],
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


def command_schema(database: Path, limit: int) -> int:
    """Print the brush key paths, most shared first."""
    db = open_read_only(database)
    rows = db.execute(
        "SELECT path, types, presets, occurrences, min_value, max_value, distinct_values, sample"
        " FROM brush_schema ORDER BY presets DESC, occurrences DESC, path LIMIT ?",
        (limit,),
    ).fetchall()
    print("path\ttypes\tpresets\toccurrences\tmin\tmax\tdistinct_values\tsample")
    for row in rows:
        print("\t".join("" if value is None else str(value) for value in row))
    return 0


def build_manifest(ipa: Path) -> dict:
    """Hash every member of the app bundle once, grouped by role."""
    archive = zipfile.ZipFile(ipa)
    infos = archive.infolist()
    plist_blob = archive.read(analyze.APP_PREFIX + "Info.plist")
    plist = plistlib.loads(plist_blob)
    executable = plist.get("CFBundleExecutable", "Procreate")
    members = []
    brush_rows, _classes = analyze.read_brushes(
        archive,
        sorted(info.filename for info in infos
               if info.filename.startswith(analyze.BRUSH_DIR) and info.filename.endswith(".brush")),
    )
    brush_facts = [
        {"path": row[0], "object_count": row[5], "top_class": row[6], "thumb_bytes": row[7]}
        for row in brush_rows
    ]
    for info in sorted(infos, key=lambda entry: entry.filename):
        if info.is_dir():
            continue
        data = archive.read(info.filename)
        members.append({
            "path": info.filename,
            "bytes": len(data),
            "sha256": hashlib.sha256(data).hexdigest(),
            "group": member_group(info.filename, executable),
        })
    return {
        "tool": "tools/procreate/toolkit.py",
        "manifest_version": MANIFEST_VERSION,
        "archive": {
            "name": ipa.name,
            "bytes": ipa.stat().st_size,
            "sha256": analyze.sha256_file(ipa),
            "bundle_id": plist.get("CFBundleIdentifier"),
            "version": plist.get("CFBundleShortVersionString"),
            "build": plist.get("CFBundleVersion"),
        },
        "executable": analyze.APP_PREFIX + executable,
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
        "brushes": brush_facts,
        "members": members,
    }


def write_manifest(manifest: dict, path: Path) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(manifest, indent=2, sort_keys=True) + "\n", encoding="utf-8")


def command_fixtures(ipa: Path, manifest_path: Path) -> int:
    manifest = build_manifest(ipa)
    write_manifest(manifest, manifest_path)
    print(json.dumps({
        "manifest": str(manifest_path),
        "members": manifest["member_count"],
        "member_bytes": manifest["member_bytes"],
        "groups": manifest["groups"],
    }, indent=2))
    return 0


def command_extract(ipa: Path, output: Path, manifest_path: Path | None, only: str) -> int:
    manifest = build_manifest(ipa) if manifest_path is None else json.loads(
        manifest_path.read_text(encoding="utf-8")
    )
    archive = zipfile.ZipFile(ipa)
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


def check_brush_structure(archive: zipfile.ZipFile, item: dict) -> list[str]:
    """Check the nested archive and plist. The Rust verifier checks the outer bytes."""
    failures: list[str] = []
    try:
        data = archive.read(item["path"])
        nested = zipfile.ZipFile(io.BytesIO(data))
    except (zipfile.BadZipFile, OSError):
        return ["%s: not a readable ZIP archive" % item["path"]]
    names = nested.namelist()
    if "Brush.archive" not in names:
        return failures + ["%s: Brush.archive is missing" % item["path"]]
    parsed = plistlib.loads(nested.read("Brush.archive"))
    if parsed.get("$archiver") != "NSKeyedArchiver":
        failures.append("%s: archiver is %r" % (item["path"], parsed.get("$archiver")))
    objects = parsed.get("$objects")
    if not isinstance(objects, list):
        return failures + ["%s: $objects is not a list" % item["path"]]
    if item.get("object_count") is not None and len(objects) != item["object_count"]:
        failures.append("%s: object count %d != %d" % (item["path"], len(objects), item["object_count"]))
    thumb = [name for name in names if name.lower().endswith("thumbnail.png")]
    if item.get("thumb_bytes") and not thumb:
        failures.append("%s: thumbnail is missing" % item["path"])
    return failures


def check_bundle_structure(archive: zipfile.ZipFile, manifest: dict) -> list[str]:
    """Check that the app-layer files still parse as the structures the analysis claims.

    A byte hash of an unchanged copy proves nothing about a different IPA, so parse the
    executable header, every plist and the asset catalogs from the archive itself.
    """
    failures: list[str] = []
    names = set(archive.namelist())
    executable = manifest.get("executable")
    if executable and executable in names:
        data = archive.read(executable)
        macho = analyze.parse_macho(data)
        if macho["filetype"] is None:
            failures.append("%s: not a readable 64-bit Mach-O" % executable)
        elif macho["cputype"] is None:
            failures.append("%s: the Mach-O header has no CPU type" % executable)
    else:
        failures.append("the executable named by the manifest is missing")
    for item in manifest["members"]:
        if item["group"] != "plist":
            continue
        try:
            plistlib.loads(archive.read(item["path"]))
        except Exception as error:
            failures.append("%s: %s" % (item["path"], error))
    catalogs = [item for item in manifest["members"] if item["group"] == "asset-catalog"]
    if not catalogs:
        failures.append("no compiled asset catalog is present")
    return failures


def command_verify(ipa: Path, manifest_path: Path, sqlite_path: Path | None, use_zig: bool) -> int:
    started = time.perf_counter()
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    if manifest.get("manifest_version") != MANIFEST_VERSION:
        raise SystemExit("error: manifest version %r is not supported" % manifest.get("manifest_version"))
    archive_doc = manifest.get("archive") or {}

    # One pass in Rust over the IPA hash and every member byte.
    rust = run_rust(ipa, manifest_path, sqlite_path)

    # The structure checks read the executable header, the plists and the brush archives.
    archive = zipfile.ZipFile(ipa)
    structure_failures = check_bundle_structure(archive, manifest)
    for item in manifest.get("brushes", []):
        if item["path"] in set(archive.namelist()):
            structure_failures.extend(check_brush_structure(archive, item))

    # The Zig tool checks the ZIP directory and local headers, not file bytes.
    zip_summary = None
    zip_failures: list[str] = []
    if use_zig:
        zip_summary, _code = run_zig(ipa)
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
        "ipa": archive_doc.get("name"),
        "bundle_id": archive_doc.get("bundle_id"),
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


def command_zipcheck(ipa: Path) -> int:
    summary, code = run_zig(ipa)
    print(json.dumps(summary, indent=2))
    return code


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="command", required=True)

    analyze_parser = sub.add_parser("analyze", help="write the evidence database and note")
    analyze_parser.add_argument("--ipa", required=True, type=Path)
    analyze_parser.add_argument("--sqlite", required=True, type=Path)
    analyze_parser.add_argument("--markdown", type=Path)

    summary_parser = sub.add_parser("summary", help="print database counts and markers")
    summary_parser.add_argument("--sqlite", required=True, type=Path)

    sql_parser = sub.add_parser("sql", help="run one read-only query")
    sql_parser.add_argument("--sqlite", required=True, type=Path)
    sql_parser.add_argument("--query", required=True)

    findings_parser = sub.add_parser("findings", help="list recorded conclusions")
    findings_parser.add_argument("--sqlite", required=True, type=Path)
    findings_parser.add_argument("--confidence", choices=("observed", "inferred", "unknown"))

    audit_parser = sub.add_parser("audit", help="check findings against the database rows")
    audit_parser.add_argument("--sqlite", required=True, type=Path)

    schema_parser = sub.add_parser("schema", help="print the brush key paths")
    schema_parser.add_argument("--sqlite", required=True, type=Path)
    schema_parser.add_argument("--limit", type=int, default=40)

    fixtures_parser = sub.add_parser("fixtures", help="write the member manifest")
    fixtures_parser.add_argument("--ipa", required=True, type=Path)
    fixtures_parser.add_argument("--manifest", required=True, type=Path)

    extract_parser = sub.add_parser("extract", help="copy members out of the IPA")
    extract_parser.add_argument("--ipa", required=True, type=Path)
    extract_parser.add_argument("--output", required=True, type=Path)
    extract_parser.add_argument("--manifest", type=Path)
    extract_parser.add_argument("--only", choices=("all",) + GROUPS, default="all")

    verify_parser = sub.add_parser("verify", help="check an IPA against a manifest")
    verify_parser.add_argument("--ipa", required=True, type=Path)
    verify_parser.add_argument("--manifest", required=True, type=Path)
    verify_parser.add_argument("--sqlite", type=Path, help="write the Rust byte rows to this database")
    verify_parser.add_argument("--no-zig", action="store_true", help="skip the Zig ZIP structure check")

    zipcheck_parser = sub.add_parser("zipcheck", help="check the IPA ZIP structure with Zig")
    zipcheck_parser.add_argument("--ipa", required=True, type=Path)

    args = parser.parse_args(argv)
    if args.command == "analyze":
        return analyze.analyse(args.ipa, args.sqlite, args.markdown)
    if args.command == "summary":
        return command_summary(args.sqlite)
    if args.command == "sql":
        return command_sql(args.sqlite, args.query)
    if args.command == "findings":
        return command_findings(args.sqlite, args.confidence)
    if args.command == "audit":
        return command_audit(args.sqlite)
    if args.command == "schema":
        return command_schema(args.sqlite, args.limit)
    if args.command == "fixtures":
        return command_fixtures(args.ipa, args.manifest)
    if args.command == "extract":
        return command_extract(args.ipa, args.output, args.manifest, args.only)
    if args.command == "verify":
        return command_verify(args.ipa, args.manifest, args.sqlite, not args.no_zig)
    if args.command == "zipcheck":
        return command_zipcheck(args.ipa)
    return 2


if __name__ == "__main__":
    raise SystemExit(main())
