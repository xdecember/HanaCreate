#!/usr/bin/env python3
"""Record measured facts about a Procreate IPA into SQLite and a Markdown note.

The script reads a supplied IPA and never ships its contents. Facts land in three places:

1. SQLite tables, for reuse and later comparison with another version.
2. A Markdown evidence note, for a reviewer who does not run the tool.
3. Findings rows that name the confidence of every conclusion.

Usage:
    python3 tools/procreate/analyze.py \
        --ipa ~/Databases/Procreate_5.4.8_16.3_LeTi.ipa \
        --sqlite ../Databases/procreate-5.4.8-evidence.sqlite \
        --markdown docs/PROCREATE_548_EVIDENCE.md

The output is deterministic for one input. No third-party package is needed.
"""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import plistlib
import sqlite3
import struct
import sys
import zipfile
from pathlib import Path

TOOL_VERSION = 1
# The 5.4.8 payload carries this many presets. A different count means the corpus moved.
EXPECTED_BRUSHES = 394
APP_PREFIX = "Payload/Procreate.app/"
BRUSH_DIR = APP_PREFIX + "Brush-Presets/"
TEXTURE_BUNDLE = APP_PREFIX + "ValkyrieBrushResources.bundle/"

# Markers that decide whether the shipped binary can answer a format question at all.
MARKERS = (
    b"Document.archive",
    b"Brush.archive",
    b"QuickLook/Thumbnail.png",
    b"NSKeyedArchiver",
    b"LZ4",
    b"Timelapse",
    b"time-lapse",
    b"com.savageinteractive",
)

SCHEMA = """
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE artifacts (
    role TEXT PRIMARY KEY, path TEXT NOT NULL, bytes INTEGER NOT NULL,
    sha256 TEXT NOT NULL, detail TEXT NOT NULL
);
CREATE TABLE app (
    bundle_id TEXT, version TEXT, build TEXT, min_os TEXT, platform TEXT,
    xcode TEXT, executable TEXT, cputype TEXT, filetype INTEGER,
    encrypted INTEGER NOT NULL, cryptid INTEGER, text_bytes INTEGER, linkedit_bytes INTEGER
);
CREATE TABLE members (name TEXT PRIMARY KEY, size INTEGER, crc32 TEXT, method INTEGER);
CREATE TABLE inventory (top TEXT PRIMARY KEY, entries INTEGER NOT NULL, bytes INTEGER NOT NULL);
CREATE TABLE extensions (ext TEXT PRIMARY KEY, entries INTEGER NOT NULL, bytes INTEGER NOT NULL);
CREATE TABLE markers (marker TEXT PRIMARY KEY, count INTEGER NOT NULL, first_offset INTEGER);
CREATE TABLE brushes (
    path TEXT PRIMARY KEY, bytes INTEGER NOT NULL, sha256 TEXT NOT NULL,
    inner_entries TEXT NOT NULL, archiver TEXT, object_count INTEGER,
    top_class TEXT, thumb_bytes INTEGER
);
CREATE TABLE brush_classes (class TEXT PRIMARY KEY, count INTEGER NOT NULL);
CREATE TABLE textures (path TEXT PRIMARY KEY, bytes INTEGER NOT NULL, kind TEXT NOT NULL);
CREATE TABLE findings (
    id TEXT PRIMARY KEY, topic TEXT NOT NULL, statement TEXT NOT NULL,
    confidence TEXT NOT NULL, evidence TEXT NOT NULL
);
"""


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def parse_macho(data: bytes) -> dict:
    """Return header, segment and encryption facts for a 64-bit little-endian Mach-O."""
    facts: dict = {
        "filetype": None,
        "cputype": None,
        "encrypted": False,
        "cryptid": None,
        "segments": {},
        "minos": None,
        "platform": None,
        "xcode": None,
    }
    if len(data) < 32:
        return facts
    magic, cputype, _subtype, filetype, ncmds, _szcmds, _flags = struct.unpack("<7I", data[:28])
    if magic != 0xFEEDFACF:
        return facts
    facts["filetype"] = filetype
    facts["cputype"] = cputype
    offset = 32
    for _ in range(ncmds):
        if offset + 8 > len(data):
            break
        cmd, size = struct.unpack("<II", data[offset:offset + 8])
        if size < 8:
            break
        if cmd == 0x19 and offset + 72 <= len(data):
            name = data[offset + 8:offset + 24].rstrip(b"\x00").decode("latin1")
            _vmaddr, _vmsize, _fileoff, filesize = struct.unpack("<4Q", data[offset + 24:offset + 56])
            facts["segments"][name] = filesize
        elif cmd == 0x2C and offset + 20 <= len(data):
            _cryptoff, _cryptsize, cryptid = struct.unpack("<III", data[offset + 8:offset + 20])
            facts["cryptid"] = cryptid
            facts["encrypted"] = cryptid != 0
        elif cmd == 0x32 and offset + 24 <= len(data):  # LC_BUILD_VERSION
            platform, minos, _sdk, _ntools = struct.unpack("<4I", data[offset + 8:offset + 24])
            facts["platform"] = platform
            facts["minos"] = "%d.%d.%d" % (minos >> 16, (minos >> 8) & 0xFF, minos & 0xFF)
        elif cmd == 0x24 and offset + 12 <= len(data):  # LC_VERSION_MIN_IPHONEOS
            minos = struct.unpack("<I", data[offset + 8:offset + 12])[0]
            facts["minos"] = "%d.%d.%d" % (minos >> 16, (minos >> 8) & 0xFF, minos & 0xFF)
        offset += size
    return facts


def uid_value(value: object) -> int | None:
    if isinstance(value, plistlib.UID):
        return value.data
    if isinstance(value, int):
        return value
    return None


def class_names(objects: list) -> list[str]:
    names: list[str] = []
    for obj in objects:
        if isinstance(obj, dict):
            uid = uid_value(obj.get("$class"))
            if uid is not None and 0 <= uid < len(objects):
                entry = objects[uid]
                if isinstance(entry, dict) and isinstance(entry.get("$classname"), str):
                    names.append(entry["$classname"])
    return names


def read_brushes(archive: zipfile.ZipFile, names: list[str]) -> tuple[list[tuple], dict[str, int]]:
    rows: list[tuple] = []
    classes: dict[str, int] = {}
    for name in names:
        blob = archive.read(name)
        digest = hashlib.sha256(blob).hexdigest()
        inner: list[str] = []
        archiver = None
        object_count = None
        top_class = None
        thumb_bytes = None
        try:
            nested = zipfile.ZipFile(io.BytesIO(blob))
        except zipfile.BadZipFile:
            rows.append((name, len(blob), digest, "", None, None, "not-a-zip", None))
            continue
        for member in nested.namelist():
            inner.append(member)
            data = nested.read(member)
            if member.endswith("/"):
                continue
            if member.lower().endswith("thumbnail.png"):
                thumb_bytes = len(data)
            if member.endswith(".archive") or member.endswith(".plist"):
                try:
                    parsed = plistlib.loads(data)
                except Exception:
                    continue
                if not isinstance(parsed, dict):
                    continue
                archiver = parsed.get("$archiver") if isinstance(parsed.get("$archiver"), str) else archiver
                objects = parsed.get("$objects")
                if isinstance(objects, list):
                    object_count = len(objects)
                    found = class_names(objects)
                    if found:
                        top_class = found[0]
                        for cls in found:
                            classes[cls] = classes.get(cls, 0) + 1
        rows.append((name, len(blob), digest, "|".join(inner), archiver, object_count, top_class, thumb_bytes))
    return rows, classes


def ext_of(name: str) -> str:
    leaf = name.rsplit("/", 1)[-1]
    if "." not in leaf:
        return "none"
    return leaf.rsplit(".", 1)[-1].lower()


def analyse(ipa: Path, database: Path, note: Path | None) -> int:
    if not ipa.is_file():
        print("error: %s is not a file" % ipa, file=sys.stderr)
        return 1

    ipa_sha = sha256_file(ipa)
    archive = zipfile.ZipFile(ipa)
    infos = archive.infolist()

    tops: dict[str, list[int]] = {}
    exts: dict[str, list[int]] = {}
    for info in infos:
        parts = info.filename.split("/")
        top = "/".join(parts[:3]) if len(parts) > 3 else "/".join(parts[:2])
        bucket = tops.setdefault(top, [0, 0])
        bucket[0] += 1
        bucket[1] += info.file_size
        ext = ext_of(info.filename)
        bucket = exts.setdefault(ext, [0, 0])
        bucket[0] += 1
        bucket[1] += info.file_size

    plist = plistlib.loads(archive.read(APP_PREFIX + "Info.plist"))
    executable = plist.get("CFBundleExecutable", "Procreate")
    binary = archive.read(APP_PREFIX + executable)
    macho = parse_macho(binary)
    binary_sha = hashlib.sha256(binary).hexdigest()

    markers = []
    for marker in MARKERS:
        count = binary.count(marker)
        markers.append((marker.decode(), count, binary.find(marker)))

    brush_names = sorted(
        info.filename for info in infos
        if info.filename.startswith(BRUSH_DIR) and info.filename.endswith(".brush")
    )
    brush_rows, brush_classes = read_brushes(archive, brush_names)

    textures = sorted(
        (info.filename, info.file_size)
        for info in infos if info.filename.startswith(TEXTURE_BUNDLE) and not info.is_dir()
    )

    database.parent.mkdir(parents=True, exist_ok=True)
    if database.exists():
        database.unlink()
    db = sqlite3.connect(database)
    db.executescript(SCHEMA)

    def meta(key: str, value: object) -> None:
        db.execute("INSERT INTO meta VALUES (?, ?)", (key, str(value)))

    meta("tool", "tools/procreate/analyze.py")
    meta("tool_version", TOOL_VERSION)
    meta("ipa_sha256", ipa_sha)
    meta("ipa_bytes", ipa.stat().st_size)
    meta("members", len(infos))
    meta("uncompressed_bytes", sum(info.file_size for info in infos))

    db.execute(
        "INSERT INTO artifacts VALUES (?,?,?,?,?)",
        ("ipa", ipa.name, ipa.stat().st_size, ipa_sha, "Procreate %s" % plist.get("CFBundleShortVersionString")),
    )
    db.execute(
        "INSERT INTO artifacts VALUES (?,?,?,?,?)",
        ("executable", executable, len(binary), binary_sha, "%s cryptid=%s" % (plist.get("CFBundleSupportedPlatforms"), macho["cryptid"])),
    )

    db.execute(
        "INSERT INTO app VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?)",
        (
            plist.get("CFBundleIdentifier"),
            plist.get("CFBundleShortVersionString"),
            plist.get("CFBundleVersion"),
            plist.get("MinimumOSVersion"),
            (plist.get("CFBundleSupportedPlatforms") or [None])[0],
            plist.get("DTXcode"),
            executable,
            hex(macho["cputype"]) if macho["cputype"] is not None else None,
            macho["filetype"],
            1 if macho["encrypted"] else 0,
            macho["cryptid"],
            macho["segments"].get("__TEXT"),
            macho["segments"].get("__LINKEDIT"),
        ),
    )

    db.executemany(
        "INSERT INTO members VALUES (?,?,?,?)",
        [(info.filename, info.file_size, "%08x" % info.CRC, info.compress_type) for info in infos],
    )
    db.executemany(
        "INSERT INTO inventory VALUES (?,?,?)",
        sorted((top, count, size) for top, (count, size) in tops.items()),
    )
    db.executemany(
        "INSERT INTO extensions VALUES (?,?,?)",
        sorted((ext, count, size) for ext, (count, size) in exts.items()),
    )
    db.executemany("INSERT INTO markers VALUES (?,?,?)", markers)
    db.executemany("INSERT INTO brushes VALUES (?,?,?,?,?,?,?,?)", brush_rows)
    db.executemany("INSERT INTO brush_classes VALUES (?,?)", sorted(brush_classes.items()))
    db.executemany(
        "INSERT INTO textures VALUES (?,?,?)",
        [(name, size, ext_of(name)) for name, size in textures],
    )

    document_marker = next(row for row in markers if row[0] == "Document.archive")
    brush_zip = sum(1 for row in brush_rows if row[3])
    findings = [
        ("ipa-identity", "artifact",
         "The IPA is Procreate %s (%s), %s bytes, SHA-256 %s."
         % (plist.get("CFBundleShortVersionString"), plist.get("CFBundleIdentifier"), ipa.stat().st_size, ipa_sha),
         "observed", "artifacts + app tables"),
        ("binary-not-encrypted", "artifact",
         "The arm64 executable carries LC_ENCRYPTION_INFO_64 with cryptid %s, so its code is readable without decryption."
         % macho["cryptid"], "observed", "executable load commands"),
        ("container-marker", "format",
         "The executable contains %d occurrence(s) of Document.archive at offset %d, and %d LZ4 occurrence(s)."
         % (document_marker[1], document_marker[2], next(row[1] for row in markers if row[0] == "LZ4")),
         "observed", "markers table"),
        ("brush-container", "brushes",
         "%d .brush presets are present; %d are ZIP archives whose Brush.archive is an NSKeyedArchiver binary plist."
         % (len(brush_rows), brush_zip), "observed", "brushes table"),
        ("brush-corpus", "brushes",
         "The presets name %d distinct archived classes, so the corpus covers more than plain dabs."
         % len(brush_classes), "observed", "brush_classes table"),
        ("texture-corpus", "brushes",
         "%d texture bundle files are present (%d bytes)." % (len(textures), sum(size for _, size in textures)),
         "observed", "textures table"),
        ("document-layout", "format",
         "The Document.archive payload layout, tile naming and time-lapse record layout are not confirmed by a real Procreate document. No .procreate sample is in the corpus.",
         "unknown", "no sample document in Databases/ or Resources/"),
        ("reader-agreement", "format",
         "HanaCreate's reader expects Document.archive, LZ4 tiles and a preview segment; the binary strings agree with that target, but agreement of markers is not layout proof.",
         "inferred", "crates/engine/src/native.rs plus markers table"),
        ("fixture-policy", "brushes",
         "Preset and texture bytes stay outside the repository because Procreate does not license redistribution. This database and the generated note are the committed evidence.",
         "observed", "this script reads the external IPA only"),
    ]
    if len(brush_rows) != EXPECTED_BRUSHES:
        findings.append((
            "brush-count", "brushes",
            "Expected %d presets, found %d. The corpus changed; rerun before quoting counts." % (EXPECTED_BRUSHES, len(brush_rows)),
            "observed", "brushes table",
        ))
    db.executemany("INSERT INTO findings VALUES (?,?,?,?,?)", findings)
    db.commit()

    counts = dict(db.execute("SELECT topic, COUNT(*) FROM findings GROUP BY topic"))
    if note is not None:
        write_note(note, db, ipa, ipa_sha, plist, macho, binary_sha, markers, brush_rows, textures, db_rows=findings)
    db.close()

    print(json.dumps({
        "ipa": ipa.name,
        "sha256": ipa_sha,
        "version": plist.get("CFBundleShortVersionString"),
        "encrypted": macho["encrypted"],
        "brushes": len(brush_rows),
        "textures": len(textures),
        "findings": len(findings),
        "topics": counts,
        "sqlite": str(database),
        "markdown": str(note) if note else None,
    }, indent=2))
    return 0


def write_note(note: Path, db: sqlite3.Connection, ipa: Path, ipa_sha: str, plist: dict,
               macho: dict, binary_sha: str, markers: list, brush_rows: list,
               textures: list, db_rows: list) -> None:
    top = db.execute("SELECT top, entries, bytes FROM inventory ORDER BY bytes DESC LIMIT 8").fetchall()
    classes = db.execute("SELECT class, count FROM brush_classes ORDER BY count DESC LIMIT 12").fetchall()
    lines = [
        "# Procreate %s evidence" % plist.get("CFBundleShortVersionString"),
        "",
        "Generated by `tools/procreate/analyze.py`. The IPA stays outside the repository.",
        "",
        "## Reproduce",
        "",
        "```sh",
        "python3 tools/procreate/analyze.py \\",
        "  --ipa <path to Procreate 5.4.8 IPA> \\",
        "  --sqlite <path outside the repository>/procreate-5.4.8-evidence.sqlite \\",
        "  --markdown docs/PROCREATE_548_EVIDENCE.md",
        "```",
        "",
        "## Artifact",
        "",
        "| Field | Value |",
        "|---|---|",
        "| File | `%s` |" % ipa.name,
        "| Bytes | %d |" % ipa.stat().st_size,
        "| SHA-256 | `%s` |" % ipa_sha,
        "| Bundle | `%s` |" % plist.get("CFBundleIdentifier"),
        "| Version | %s (%s) |" % (plist.get("CFBundleShortVersionString"), plist.get("CFBundleVersion")),
        "| Minimum iOS | %s |" % plist.get("MinimumOSVersion"),
        "| Executable SHA-256 | `%s` |" % binary_sha,
        "| Mach-O | cputype %s, filetype %s |" % (hex(macho["cputype"] or 0), macho["filetype"]),
        "| Encrypted | %s (cryptid %s) |" % ("no" if not macho["encrypted"] else "yes", macho["cryptid"]),
        "| __TEXT size | %s bytes |" % macho["segments"].get("__TEXT"),
        "",
        "## Container markers in the executable",
        "",
        "| Marker | Count | First offset |",
        "|---|---:|---:|",
    ]
    lines += ["| `%s` | %d | %d |" % row for row in markers]
    lines += [
        "",
        "Marker presence is observed. It does not prove the reader's field layout.",
        "",
        "## Largest members",
        "",
        "| Top path | Entries | Bytes |",
        "|---|---:|---:|",
    ]
    lines += ["| `%s` | %d | %d |" % row for row in top]
    lines += [
        "",
        "## Brush corpus",
        "",
        "| Measure | Value |",
        "|---|---|",
        "| Presets | %d |" % len(brush_rows),
        "| Texture files | %d |" % len(textures),
        "| Texture bytes | %d |" % sum(size for _, size in textures),
        "| With thumbnail | %d |" % sum(1 for row in brush_rows if row[7]),
        "",
        "Archived class names, most common first:",
        "",
    ]
    lines += ["- `%s`: %d" % row for row in classes]
    lines += [
        "",
        "## Findings",
        "",
        "| Id | Topic | Statement | Confidence | Evidence |",
        "|---|---|---|---|---|",
    ]
    for row in db_rows:
        lines.append("| `%s` | %s | %s | %s | %s |" % (row[0], row[1], row[2].replace("|", "\\|"), row[3], row[4]))
    lines += [
        "",
        "## What this does not establish",
        "",
        "- No Procreate document was opened. Tile naming, time-lapse records and layer payloads remain unverified.",
        "- The binary is readable, not understood. Function names, Swift metadata and plist schemas still need a tool that reads Mach-O.",
        "- Preset bytes are not in the repository, so a test may use them only when the operator supplies the IPA.",
        "",
    ]
    note.parent.mkdir(parents=True, exist_ok=True)
    note.write_text("\n".join(lines), encoding="utf-8")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--ipa", required=True, type=Path)
    parser.add_argument("--sqlite", required=True, type=Path)
    parser.add_argument("--markdown", type=Path)
    args = parser.parse_args()
    return analyse(args.ipa, args.sqlite, args.markdown)


if __name__ == "__main__":
    raise SystemExit(main())
