#!/usr/bin/env python3
"""One entry point for Procreate 5.4.8 static analysis.

Commands:

    analyze   read an IPA and write the SQLite evidence database and note
    summary   print the shape of an evidence database
    sql       run one read-only SQL query and print the rows
    findings  list the recorded conclusions, optionally by confidence
    fixtures  write a JSON manifest of the brush and texture fixtures
    extract   copy those fixtures out of the IPA into a chosen directory
    verify    check an IPA against a manifest and inspect each brush archive

The IPA and its content stay outside the repository. Only the manifest, the
database and the generated note are committed. No third-party package is used.

Examples:

    python3 tools/procreate/toolkit.py analyze \
      --ipa ../Databases/Procreate_5.4.8_16.3_LeTi.ipa \
      --sqlite ../Databases/procreate-5.4.8-evidence.sqlite \
      --markdown docs/PROCREATE_548_EVIDENCE.md

    python3 tools/procreate/toolkit.py summary \
      --sqlite ../Databases/procreate-5.4.8-evidence.sqlite

    python3 tools/procreate/toolkit.py fixtures \
      --ipa ../Databases/Procreate_5.4.8_16.3_LeTi.ipa \
      --manifest tools/procreate/fixtures.json

    python3 tools/procreate/toolkit.py verify \
      --ipa ../Databases/Procreate_5.4.8_16.3_LeTi.ipa \
      --manifest tools/procreate/fixtures.json
"""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import plistlib
import sqlite3
import sys
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import analyze  # noqa: E402

MANIFEST_VERSION = 1
BRUSH_DIR = analyze.BRUSH_DIR
TEXTURE_BUNDLE = analyze.TEXTURE_BUNDLE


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


def build_manifest(ipa: Path) -> dict:
    archive = zipfile.ZipFile(ipa)
    infos = archive.infolist()
    plist = plistlib.loads(archive.read(analyze.APP_PREFIX + "Info.plist"))
    brush_names = sorted(
        info.filename for info in infos
        if info.filename.startswith(BRUSH_DIR) and info.filename.endswith(".brush")
    )
    brush_rows, _classes = analyze.read_brushes(archive, brush_names)
    brushes = [
        {
            "path": row[0],
            "bytes": row[1],
            "sha256": row[2],
            "object_count": row[5],
            "top_class": row[6],
            "thumb_bytes": row[7],
        }
        for row in brush_rows
    ]
    textures = [
        {
            "path": info.filename,
            "bytes": info.file_size,
            "kind": analyze.ext_of(info.filename),
        }
        for info in sorted(infos, key=lambda entry: entry.filename)
        if info.filename.startswith(TEXTURE_BUNDLE) and not info.is_dir()
    ]
    return {
        "tool": "tools/procreate/toolkit.py",
        "manifest_version": MANIFEST_VERSION,
        "ipa": {
            "name": ipa.name,
            "bytes": ipa.stat().st_size,
            "sha256": analyze.sha256_file(ipa),
            "bundle_id": plist.get("CFBundleIdentifier"),
            "version": plist.get("CFBundleShortVersionString"),
            "build": plist.get("CFBundleVersion"),
        },
        "brush_count": len(brushes),
        "texture_count": len(textures),
        "texture_bytes": sum(item["bytes"] for item in textures),
        "brushes": brushes,
        "textures": textures,
    }


def write_manifest(manifest: dict, path: Path) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(manifest, indent=2, sort_keys=True) + "\n", encoding="utf-8")


def command_fixtures(ipa: Path, manifest_path: Path) -> int:
    manifest = build_manifest(ipa)
    write_manifest(manifest, manifest_path)
    print(json.dumps({
        "manifest": str(manifest_path),
        "brushes": manifest["brush_count"],
        "textures": manifest["texture_count"],
        "texture_bytes": manifest["texture_bytes"],
    }, indent=2))
    return 0


def command_extract(ipa: Path, output: Path, manifest_path: Path | None, only: str) -> int:
    manifest = build_manifest(ipa)
    archive = zipfile.ZipFile(ipa)
    written = 0
    if only in ("all", "brushes"):
        for item in manifest["brushes"]:
            target = output / "brushes" / Path(item["path"]).name
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(archive.read(item["path"]))
            written += 1
    if only in ("all", "textures"):
        for item in manifest["textures"]:
            relative = item["path"][len(TEXTURE_BUNDLE):]
            target = output / "textures" / relative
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


def check_brush(archive: zipfile.ZipFile, item: dict) -> list[str]:
    failures: list[str] = []
    data = archive.read(item["path"])
    if len(data) != item["bytes"]:
        failures.append("%s: bytes %d != %d" % (item["path"], len(data), item["bytes"]))
    if hashlib.sha256(data).hexdigest() != item["sha256"]:
        failures.append("%s: sha256 mismatch" % item["path"])
    try:
        nested = zipfile.ZipFile(io.BytesIO(data))
    except zipfile.BadZipFile:
        return failures + ["%s: not a ZIP archive" % item["path"]]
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


def command_verify(ipa: Path, manifest_path: Path) -> int:
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    if manifest.get("manifest_version") != MANIFEST_VERSION:
        raise SystemExit("error: manifest version %r is not supported" % manifest.get("manifest_version"))
    actual_sha = analyze.sha256_file(ipa)
    failures: list[str] = []
    if actual_sha != manifest["ipa"]["sha256"]:
        failures.append("IPA sha256 %s != %s" % (actual_sha, manifest["ipa"]["sha256"]))
    archive = zipfile.ZipFile(ipa)
    names = set(archive.namelist())
    for item in manifest["brushes"]:
        if item["path"] not in names:
            failures.append("%s: member is missing" % item["path"])
            continue
        failures.extend(check_brush(archive, item))
    for item in manifest["textures"]:
        if item["path"] not in names:
            failures.append("%s: member is missing" % item["path"])
        elif archive.getinfo(item["path"]).file_size != item["bytes"]:
            failures.append("%s: bytes mismatch" % item["path"])
    print(json.dumps({
        "manifest": str(manifest_path),
        "ipa": manifest["ipa"]["name"],
        "brushes": len(manifest["brushes"]),
        "textures": len(manifest["textures"]),
        "failures": failures[:20],
        "failure_count": len(failures),
    }, indent=2))
    return 1 if failures else 0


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

    fixtures_parser = sub.add_parser("fixtures", help="write the fixture manifest")
    fixtures_parser.add_argument("--ipa", required=True, type=Path)
    fixtures_parser.add_argument("--manifest", required=True, type=Path)

    extract_parser = sub.add_parser("extract", help="copy fixtures out of the IPA")
    extract_parser.add_argument("--ipa", required=True, type=Path)
    extract_parser.add_argument("--output", required=True, type=Path)
    extract_parser.add_argument("--manifest", type=Path)
    extract_parser.add_argument("--only", choices=("all", "brushes", "textures"), default="all")

    verify_parser = sub.add_parser("verify", help="check an IPA against a manifest")
    verify_parser.add_argument("--ipa", required=True, type=Path)
    verify_parser.add_argument("--manifest", required=True, type=Path)

    args = parser.parse_args(argv)
    if args.command == "analyze":
        return analyze.analyse(args.ipa, args.sqlite, args.markdown)
    if args.command == "summary":
        return command_summary(args.sqlite)
    if args.command == "sql":
        return command_sql(args.sqlite, args.query)
    if args.command == "findings":
        return command_findings(args.sqlite, args.confidence)
    if args.command == "fixtures":
        return command_fixtures(args.ipa, args.manifest)
    if args.command == "extract":
        return command_extract(args.ipa, args.output, args.manifest, args.only)
    if args.command == "verify":
        return command_verify(args.ipa, args.manifest)
    return 2


if __name__ == "__main__":
    raise SystemExit(main())
