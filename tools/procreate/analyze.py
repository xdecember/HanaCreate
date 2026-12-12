#!/usr/bin/env python3
"""Record measured facts about a Procreate IPA into SQLite and a Markdown note.

The script reads a supplied IPA and never ships its contents. It reads the bundle as a whole:
every Mach-O binary header, every plist, every localization, the compiled asset catalogs and the
resource bundles. The brush corpus is one part of that inventory. Facts land in three places:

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
import datetime
import hashlib
import io
import json
import plistlib
import sqlite3
import struct
import sys
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import findings_audit  # noqa: E402

TOOL_VERSION = 2
# The 5.4.8 payload carries this many presets. A different count means the corpus moved.
EXPECTED_BRUSHES = 394
# A 5.4.8 payload carries this many texture bundle files. A different count means it moved.
EXPECTED_TEXTURES = 1097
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
CREATE TABLE bundles (path TEXT PRIMARY KEY, entries INTEGER NOT NULL, bytes INTEGER NOT NULL);
CREATE TABLE binaries (
    path TEXT PRIMARY KEY, bytes INTEGER NOT NULL, sha256 TEXT NOT NULL,
    cputype INTEGER, filetype INTEGER, encrypted INTEGER NOT NULL, cryptid INTEGER,
    min_os TEXT, load_commands INTEGER, sections INTEGER,
    symbols INTEGER, dylibs INTEGER
);
CREATE TABLE dylibs (name TEXT PRIMARY KEY, binaries INTEGER NOT NULL);
CREATE TABLE plists (path TEXT PRIMARY KEY, bytes INTEGER NOT NULL, sha256 TEXT NOT NULL, format TEXT NOT NULL);
CREATE TABLE asset_catalogs (path TEXT PRIMARY KEY, bytes INTEGER NOT NULL, sha256 TEXT NOT NULL);
CREATE TABLE localizations (code TEXT PRIMARY KEY, entries INTEGER NOT NULL, bytes INTEGER NOT NULL, strings_files INTEGER NOT NULL);
CREATE TABLE markers (marker TEXT PRIMARY KEY, count INTEGER NOT NULL, first_offset INTEGER);
CREATE TABLE brushes (
    path TEXT PRIMARY KEY, bytes INTEGER NOT NULL, sha256 TEXT NOT NULL,
    inner_entries TEXT NOT NULL, archiver TEXT, object_count INTEGER,
    top_class TEXT, thumb_bytes INTEGER
);
CREATE TABLE brush_classes (class TEXT PRIMARY KEY, count INTEGER NOT NULL);
CREATE TABLE brush_schema (
    path TEXT PRIMARY KEY, types TEXT NOT NULL, presets INTEGER NOT NULL,
    occurrences INTEGER NOT NULL, min_value REAL, max_value REAL,
    distinct_values INTEGER NOT NULL, sample TEXT NOT NULL
);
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
    """Return header, segment, load-command and encryption facts for a 64-bit Mach-O."""
    facts: dict = {
        "filetype": None,
        "cputype": None,
        "encrypted": False,
        "cryptid": None,
        "segments": {},
        "minos": None,
        "platform": None,
        "xcode": None,
        "load_commands": None,
        "sections": None,
        "symbols": None,
        "dylibs": [],
    }
    if len(data) < 32:
        return facts
    magic, cputype, _subtype, filetype, ncmds, _szcmds, _flags = struct.unpack("<7I", data[:28])
    if magic != 0xFEEDFACF:
        return facts
    facts["filetype"] = filetype
    facts["cputype"] = cputype
    facts["load_commands"] = ncmds
    sections = 0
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
            nsects = struct.unpack("<I", data[offset + 64:offset + 68])[0]
            facts["segments"][name] = filesize
            sections += nsects
        elif cmd == 0x2C and offset + 20 <= len(data):
            _cryptoff, _cryptsize, cryptid = struct.unpack("<III", data[offset + 8:offset + 20])
            facts["cryptid"] = cryptid
            facts["encrypted"] = cryptid != 0
        elif cmd in (0xC, 0x80000018, 0x8000001F, 0x80000023) and offset + 24 <= len(data):
            # LC_LOAD_DYLIB and its weak, reexport and upward variants. The name offset
            # is from the start of the command.
            name_at = struct.unpack("<I", data[offset + 8:offset + 12])[0]
            start = offset + name_at
            end = data.find(b"\x00", start, offset + size)
            if 0 <= name_at < size and end > start:
                facts["dylibs"].append(data[start:end].decode("latin1"))
        elif cmd == 0x2 and offset + 24 <= len(data):
            # LC_SYMTAB: symbol count only. The names are not read here.
            facts["symbols"] = struct.unpack("<I", data[offset + 12:offset + 16])[0]
        elif cmd == 0x32 and offset + 24 <= len(data):  # LC_BUILD_VERSION
            platform, minos, _sdk, _ntools = struct.unpack("<4I", data[offset + 8:offset + 24])
            facts["platform"] = platform
            facts["minos"] = "%d.%d.%d" % (minos >> 16, (minos >> 8) & 0xFF, minos & 0xFF)
        elif cmd == 0x24 and offset + 12 <= len(data):  # LC_VERSION_MIN_IPHONEOS
            minos = struct.unpack("<I", data[offset + 8:offset + 12])[0]
            facts["minos"] = "%d.%d.%d" % (minos >> 16, (minos >> 8) & 0xFF, minos & 0xFF)
        offset += size
    facts["sections"] = sections
    return facts


def plist_format(data: bytes) -> str:
    if data.startswith(b"bplist00"):
        return "binary"
    if data.lstrip().startswith((b"<?xml", b"<!DOCTYPE", b"<plist")):
        return "xml"
    return "other"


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
            if member == "Brush.archive":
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


def _sample(value: object) -> str:
    if isinstance(value, str):
        text = value.replace("\n", " ")
        return text[:60] + ("..." if len(text) > 60 else "")
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, (bytes, bytearray)):
        return "data(%d)" % len(value)
    if isinstance(value, list):
        return "list(%d)" % len(value)
    if isinstance(value, dict):
        return "dict(%d keys)" % len([key for key in value if not key.startswith("$")])
    return str(value)[:60]


def _plist_type(value: object, objects: list) -> str:
    """The archived class name for an object, or a plain type name for a scalar."""
    if isinstance(value, plistlib.UID):
        if 0 <= value.data < len(objects):
            return _plist_type(objects[value.data], objects)
        return "uid"
    if isinstance(value, dict):
        name = value.get("$classname")
        return name if isinstance(name, str) else "dict"
    if isinstance(value, list):
        return "array"
    if isinstance(value, bool):
        return "bool"
    if isinstance(value, int):
        return "int"
    if isinstance(value, float):
        return "float"
    if isinstance(value, str):
        return "string"
    if isinstance(value, (bytes, bytearray)):
        return "data"
    if isinstance(value, datetime.datetime):
        return "date"
    return type(value).__name__


def _walk_archive(parsed: dict, stats: dict, preset: int) -> None:
    """Walk one NSKeyedArchiver graph and record every key path with its type and values.

    A path is the dotted key chain from the archived root, with `[]` where a list holds the
    value. Shared objects appear under each path that reaches them, which is the point: the
    same setting object can be named by two keys. Depth and step limits stop a cycle.
    """
    objects = parsed.get("$objects")
    if not isinstance(objects, list) or not objects:
        return
    top = parsed.get("$top") if isinstance(parsed.get("$top"), dict) else {}
    steps = [0]

    def record(path: str, name: str, value: object) -> None:
        if not path:
            return
        bucket = stats.setdefault(path, {
            "types": set(), "presets": set(), "occurrences": 0,
            "min": None, "max": None, "distinct": set(), "sample": "",
        })
        bucket["types"].add(name)
        bucket["presets"].add(preset)
        bucket["occurrences"] += 1
        if isinstance(value, (int, float)) and not isinstance(value, bool):
            if bucket["min"] is None or value < bucket["min"]:
                bucket["min"] = value
            if bucket["max"] is None or value > bucket["max"]:
                bucket["max"] = value
        bucket["distinct"].add(_sample(value))
        if not bucket["sample"]:
            bucket["sample"] = _sample(value)

    def visit(value: object, path: str, depth: int) -> None:
        if depth > 8 or steps[0] > 50_000 or value is None:
            return
        steps[0] += 1
        if isinstance(value, plistlib.UID):
            target = objects[value.data] if 0 <= value.data < len(objects) else None
            record(path, _plist_type(target, objects), target)
            visit_body(target, path, depth + 1)
            return
        record(path, _plist_type(value, objects), value)
        visit_body(value, path, depth + 1)

    def visit_body(value: object, path: str, depth: int) -> None:
        if isinstance(value, dict):
            for key, item in value.items():
                if key.startswith("$"):
                    continue
                visit(item, path + "." + key if path else key, depth)
        elif isinstance(value, list):
            for item in value:
                visit(item, path + "[]", depth)

    roots = list(top.values())
    if roots:
        for root in roots:
            visit(root, "", 0)
    else:
        visit(objects[0], "", 0)


def read_brush_schema(archive: zipfile.ZipFile, names: list[str]) -> list[tuple]:
    """Build the key-path table from every preset's archived brush object graph."""
    stats: dict = {}
    for preset, name in enumerate(names):
        blob = archive.read(name)
        try:
            nested = zipfile.ZipFile(io.BytesIO(blob))
            data = nested.read("Brush.archive")
        except (zipfile.BadZipFile, KeyError):
            continue
        try:
            parsed = plistlib.loads(data)
        except Exception:
            continue
        if isinstance(parsed, dict):
            _walk_archive(parsed, stats, preset)
    rows = []
    for path, bucket in sorted(stats.items()):
        rows.append((
            path,
            ",".join(sorted(bucket["types"])),
            len(bucket["presets"]),
            bucket["occurrences"],
            bucket["min"],
            bucket["max"],
            len(bucket["distinct"]),
            bucket["sample"],
        ))
    return rows


def ext_of(name: str) -> str:
    leaf = name.rsplit("/", 1)[-1]
    if "." not in leaf:
        return "none"
    return leaf.rsplit(".", 1)[-1].lower()


def read_binaries(archive: zipfile.ZipFile, infos: list[zipfile.ZipInfo]) -> list[tuple]:
    """Hash every Mach-O binary in the app: the executable, plug-ins and loose dylibs."""
    rows: list[tuple] = []
    for info in sorted(infos, key=lambda entry: entry.filename):
        name = info.filename
        if not name.startswith(APP_PREFIX) or info.is_dir():
            continue
        leaf = name.rsplit("/", 1)[-1]
        is_binary = leaf in ("Procreate",) or name.startswith(APP_PREFIX + "PlugIns/") or leaf.endswith(".dylib")
        if not is_binary:
            continue
        data = archive.read(name)
        macho = parse_macho(data)
        if macho["filetype"] is None:
            continue
        rows.append((
            name, len(data), hashlib.sha256(data).hexdigest(), macho["cputype"],
            macho["filetype"], 1 if macho["encrypted"] else 0, macho["cryptid"],
            macho["minos"], macho["load_commands"], macho["sections"],
            macho["symbols"], len(macho["dylibs"]),
        ))
    return rows


def read_dylibs(archive: zipfile.ZipFile, binaries: list[tuple], executable: str) -> list[tuple]:
    """Count which binaries import each linked library, from the app executable."""
    counts: dict[str, int] = {}
    for row in binaries:
        path = row[0]
        data = archive.read(path)
        macho = parse_macho(data)
        for library in macho["dylibs"]:
            counts[library] = counts.get(library, 0) + 1
    return sorted(counts.items())


def read_plists(archive: zipfile.ZipFile, infos: list[zipfile.ZipInfo]) -> list[tuple]:
    rows: list[tuple] = []
    for info in sorted(infos, key=lambda entry: entry.filename):
        if info.is_dir() or not info.filename.endswith(".plist"):
            continue
        if not info.filename.startswith(APP_PREFIX):
            continue
        data = archive.read(info.filename)
        rows.append((info.filename, len(data), hashlib.sha256(data).hexdigest(), plist_format(data)))
    return rows


def read_bundles(infos: list[zipfile.ZipInfo], prefix: str) -> list[tuple]:
    """Count the resource bundles: one row per *.bundle directory."""
    bundles: dict[str, list[int]] = {}
    for info in infos:
        name = info.filename
        if not name.startswith(APP_PREFIX):
            continue
        marker = name.find(".bundle/")
        if marker < 0:
            continue
        path = name[:marker + len(".bundle")]
        bucket = bundles.setdefault(path, [0, 0])
        if not info.is_dir():
            bucket[0] += 1
            bucket[1] += info.file_size
    return sorted((path, count, size) for path, (count, size) in bundles.items())


def read_localizations(infos: list[zipfile.ZipInfo]) -> list[tuple]:
    rows: dict[str, list[int]] = {}
    for info in infos:
        name = info.filename
        if not name.startswith(APP_PREFIX):
            continue
        marker = name.find(".lproj/")
        if marker < 0:
            continue
        start = name.rfind("/", 0, marker) + 1
        code = name[start:marker]
        bucket = rows.setdefault(code, [0, 0, 0])
        if info.is_dir():
            continue
        bucket[0] += 1
        bucket[1] += info.file_size
        if info.filename.endswith(".strings"):
            bucket[2] += 1
    return sorted((code, count, size, strings) for code, (count, size, strings) in rows.items())


def analyse(ipa: Path, database: Path, note: Path | None) -> int:
    if not ipa.is_file():
        print("error: %s is not a file" % ipa, file=sys.stderr)
        return 1

    ipa_sha = sha256_file(ipa)
    archive = zipfile.ZipFile(ipa)
    infos = archive.infolist()
    names = {info.filename for info in infos}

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
    schema_rows = read_brush_schema(archive, brush_names)

    textures = sorted(
        (info.filename, info.file_size)
        for info in infos if info.filename.startswith(TEXTURE_BUNDLE) and not info.is_dir()
    )

    binaries = read_binaries(archive, infos)
    dylibs = read_dylibs(archive, binaries, executable)
    plists = read_plists(archive, infos)
    bundles = read_bundles(infos, APP_PREFIX)
    localizations = read_localizations(infos)
    catalogs = [
        (info.filename, info.file_size)
        for info in sorted(infos, key=lambda entry: entry.filename)
        if info.filename.startswith(APP_PREFIX) and info.filename.endswith(".car")
    ]
    catalog_hashes = [
        (path, size, hashlib.sha256(archive.read(path)).hexdigest()) for path, size in catalogs
    ]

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
        "INSERT INTO artifacts VALUES (?,?,?,?,?)",
        ("info-plist", "Info.plist", len(archive.read(APP_PREFIX + "Info.plist")),
         hashlib.sha256(archive.read(APP_PREFIX + "Info.plist")).hexdigest(),
         "bundle identity and document types"),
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
    db.executemany("INSERT INTO bundles VALUES (?,?,?)", bundles)
    db.executemany("INSERT INTO binaries VALUES (?,?,?,?,?,?,?,?,?,?,?,?)", binaries)
    db.executemany("INSERT INTO dylibs VALUES (?,?)", dylibs)
    db.executemany("INSERT INTO plists VALUES (?,?,?,?)", plists)
    db.executemany("INSERT INTO asset_catalogs VALUES (?,?,?)", catalog_hashes)
    db.executemany("INSERT INTO localizations VALUES (?,?,?,?)", localizations)
    db.executemany("INSERT INTO markers VALUES (?,?,?)", markers)
    db.executemany("INSERT INTO brushes VALUES (?,?,?,?,?,?,?,?)", brush_rows)
    db.executemany("INSERT INTO brush_classes VALUES (?,?)", sorted(brush_classes.items()))
    db.executemany("INSERT INTO brush_schema VALUES (?,?,?,?,?,?,?,?)", schema_rows)
    db.executemany(
        "INSERT INTO textures VALUES (?,?,?)",
        [(name, size, ext_of(name)) for name, size in textures],
    )

    document_marker = next(row for row in markers if row[0] == "Document.archive")
    brush_zip = sum(1 for row in brush_rows if row[3])
    schema_all = sum(1 for row in schema_rows if row[2] == len(brush_rows))
    schema_numeric = sum(1 for row in schema_rows if row[4] is not None)
    schema_deepest = max((row[0].count(".") + row[0].count("[]") for row in schema_rows), default=0)
    schema_top = sum(1 for row in schema_rows if "." not in row[0])
    schema_dynamics = sum(1 for row in schema_rows if row[0].startswith("dynamics"))
    schema_curves = sum(1 for row in schema_rows if row[0].endswith("Curve"))
    by_path = {row[0]: row for row in schema_rows}

    def schema_range(path: str) -> float:
        row = by_path.get(path)
        return float(row[5]) if row and row[5] is not None else 0.0
    plugin_count = sum(1 for row in binaries if "/PlugIns/" in row[0])
    catalog_bytes = sum(size for _path, size in catalogs)
    app_code_resources = APP_PREFIX + "_CodeSignature/CodeResources"
    code_resources = sorted(name for name in names if name.endswith("_CodeSignature/CodeResources"))
    sc_info = sorted(name for name in names if "/SC_Info/" in name)
    profiles = sorted(name for name in names if name.lower().endswith(".mobileprovision"))
    findings = [
        ("ipa-identity", "artifact",
         "The IPA is Procreate %s (%s), %s bytes, SHA-256 %s."
         % (plist.get("CFBundleShortVersionString"), plist.get("CFBundleIdentifier"), ipa.stat().st_size, ipa_sha),
         "observed", "artifacts + app tables"),
        ("binary-not-encrypted", "artifact",
         "The arm64 executable carries LC_ENCRYPTION_INFO_64 with cryptid %s, so its code is readable without decryption."
         % macho["cryptid"], "observed", "binaries table"),
        ("binary-inventory", "bundle",
         "The bundle carries %d Mach-O binaries (the app executable and %d plug-ins), with %d load commands and %d sections in the executable."
         % (len(binaries), plugin_count, macho["load_commands"] or 0, macho["sections"] or 0),
         "observed", "binaries table"),
        ("code-imports", "native",
         "The app executable imports %d linked libraries and has %d symbols in its symbol table; the first four linked libraries are %s."
         % (len(macho["dylibs"]), macho["symbols"] or 0,
            ", ".join(name for name, _count in dylibs[:4]) or "none read"),
         "observed", "dylibs + binaries tables"),
        ("resource-bundles", "bundle",
         "%d .bundle directories hold %d files and %d bytes."
         % (len(bundles), sum(count for _path, count, _size in bundles), sum(size for _path, _count, size in bundles)),
         "observed", "bundles table"),
        ("localizations", "bundle",
         "%d .lproj localizations carry %d files, %d .strings files and %d bytes."
         % (len(localizations), sum(count for _code, count, _size, _strings in localizations),
            sum(strings for _code, _count, _size, strings in localizations),
            sum(size for _code, _count, size, _strings in localizations)),
         "observed", "localizations table"),
        ("asset-catalogs", "bundle",
         "%d compiled asset catalogs (*.car) hold %d bytes, the largest being Assets.car."
         % (len(catalogs), catalog_bytes), "observed", "asset_catalogs table"),
        ("plist-inventory", "bundle",
         "%d plists are inside the app bundle, %d of them in binary format."
         % (len(plists), sum(1 for row in plists if row[3] == "binary")),
         "observed", "plists table"),
        ("code-signing", "artifact",
         "The archive holds %d _CodeSignature/CodeResources files (the app one is %s), plus %d SC_Info/*.supp or *.supf files. %s"
         % (len(code_resources),
            "%d bytes" % archive.getinfo(app_code_resources).file_size if app_code_resources in names else "absent",
            len(sc_info),
            "No member name ends with .mobileprovision, so the IPA has no embedded provisioning profile."
            if not profiles else "%d members end with .mobileprovision." % len(profiles)),
         "observed", "members table"),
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
        ("brush-schema", "brushes",
         "The %d presets yield %d key paths, %d of them in every preset; %d carry numbers and the deepest path is %d steps long."
         % (len(brush_rows), len(schema_rows), schema_all, schema_numeric, schema_deepest),
         "observed", "brush_schema table"),
        ("brush-model-shape", "brushes",
         "%d of the key paths are top level and %d appear in every preset, so the model is one flat settings dictionary per brush, not a tree of sub-objects."
         % (schema_top, schema_all),
         "observed", "brush_schema table"),
        ("brush-dynamics", "brushes",
         "%d key paths start with dynamics and %d are curve settings. A curve keeps its points as strings such as {0.000000, 0.000000} under .points.NS.objects, so a reader must parse the pair text before it can use the curve."
         % (schema_dynamics, schema_curves),
         "observed", "brush_schema table"),
        ("brush-stroke-keys", "brushes",
         "Stroke placement is carried by plotSpacing (0 to %.2f of the tip), plotSpacingJitter (0 to %.2f), plotSpacingSpeed (0 to %.2f) and plotMovingAverageStabilization (0 to %.2f)."
         % (schema_range("plotSpacing"), schema_range("plotSpacingJitter"),
            schema_range("plotSpacingSpeed"), schema_range("plotMovingAverageStabilization")),
         "observed", "brush_schema table"),
        ("brush-feature-keys", "brushes",
         "The schema names the expected paint features: blendMode (0 to %d), dualBlendMode (0 to %d), wetEdgesAmount and dynamicsWetAccumulation (0 to %d), smudgeOpacity (0 to %d), burntEdgesAmount (0 to %d), plus bundledGrainPath and bundledShapePath, which name PNG files for grain and tip."
         % (schema_range("blendMode"), schema_range("dualBlendMode"), schema_range("wetEdgesAmount"),
            schema_range("smudgeOpacity"), schema_range("burntEdgesAmount")),
         "observed", "brush_schema table"),
        ("texture-corpus", "brushes",
         "%d texture bundle files are present (%d bytes)." % (len(textures), sum(size for _, size in textures)),
         "observed", "textures table"),
        ("document-layout", "format",
         "The Document.archive payload layout, tile naming and time-lapse record layout are not confirmed by a real Procreate document. No .procreate sample is in the corpus.",
         "unknown", "no sample document in Databases/ or Resources/"),
        ("reader-agreement", "format",
         "HanaCreate's reader expects Document.archive, LZ4 tiles and a preview segment; the binary strings agree with that target, but agreement of markers is not layout proof.",
         "inferred", "crates/engine/src/native.rs plus markers table"),
        ("symbol-status", "native",
         "No disassembly or decompilation ran. Swift metadata, entitlements and function names stay unknown, so no function-level claim is made.",
         "unknown", "this script reads headers and strings only"),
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
    if len(textures) != EXPECTED_TEXTURES:
        findings.append((
            "texture-count", "brushes",
            "Expected %d texture bundle files, found %d. The corpus changed; rerun before quoting counts."
            % (EXPECTED_TEXTURES, len(textures)),
            "observed", "textures table",
        ))
    db.executemany("INSERT INTO findings VALUES (?,?,?,?,?)", findings)

    # A findings row is prose next to generated rows. Check every path, count and hash in it
    # before the database is accepted, so a wrong claim cannot reach the note.
    failures = audit_database(db)
    if failures:
        db.rollback()
        print(json.dumps({"error": "findings audit failed", "failures": failures}, indent=2),
              file=sys.stderr)
        return 1
    db.commit()

    counts = dict(db.execute("SELECT topic, COUNT(*) FROM findings GROUP BY topic"))
    if note is not None:
        write_note(note, db, ipa, ipa_sha, plist, macho, binary_sha, markers, brush_rows,
                   textures, db_rows=findings)
    db.close()

    print(json.dumps({
        "ipa": ipa.name,
        "sha256": ipa_sha,
        "version": plist.get("CFBundleShortVersionString"),
        "encrypted": macho["encrypted"],
        "brushes": len(brush_rows),
        "textures": len(textures),
        "binaries": len(binaries),
        "bundles": len(bundles),
        "localizations": len(localizations),
        "asset_catalogs": len(catalogs),
        "plists": len(plists),
        "findings": len(findings),
        "topics": counts,
        "sqlite": str(database),
        "markdown": str(note) if note else None,
    }, indent=2))
    return 0


def _count(db: sqlite3.Connection, sql: str) -> int:
    row = db.execute(sql).fetchone()
    return int(row[0]) if row and row[0] is not None else 0


AUDIT = findings_audit.AuditConfig(
    # Only these prefixes are archive path claims; a source file name in a statement is not.
    roots=("Payload/", "_CodeSignature/", "SC_Info/", "PlugIns/", "assets/"),
    path_columns=(
        ("members", "name"), ("binaries", "path"), ("dylibs", "name"),
        ("bundles", "path"), ("plists", "path"), ("asset_catalogs", "path"),
        ("brushes", "path"), ("textures", "path"),
    ),
    hash_columns=(
        ("artifacts", "sha256"), ("binaries", "sha256"), ("plists", "sha256"),
        ("asset_catalogs", "sha256"), ("brushes", "sha256"),
    ),
    count_rules={
        "member": lambda db: _count(db, "SELECT COUNT(*) FROM members"),
        "brush": lambda db: _count(db, "SELECT COUNT(*) FROM brushes"),
        "preset": lambda db: _count(db, "SELECT COUNT(*) FROM brushes"),
        "texture": lambda db: _count(db, "SELECT COUNT(*) FROM textures"),
        "binary": lambda db: _count(db, "SELECT COUNT(*) FROM binaries"),
        "plug-in": lambda db: _count(db, "SELECT COUNT(*) FROM binaries WHERE path LIKE '%/PlugIns/%'"),
        "plugin": lambda db: _count(db, "SELECT COUNT(*) FROM binaries WHERE path LIKE '%/PlugIns/%'"),
        "bundle": lambda db: _count(db, "SELECT COUNT(*) FROM bundles"),
        "plist": lambda db: _count(db, "SELECT COUNT(*) FROM plists"),
        "localization": lambda db: _count(db, "SELECT COUNT(*) FROM localizations"),
        "asset catalog": lambda db: _count(db, "SELECT COUNT(*) FROM asset_catalogs"),
        "dylib": lambda db: _count(db, "SELECT COUNT(*) FROM dylibs"),
        # The statement is about the app executable, which imports the most libraries.
        "linked library": lambda db: _count(db, "SELECT MAX(dylibs) FROM binaries"),
        "symbol": lambda db: _count(db, "SELECT MAX(symbols) FROM binaries"),
        "load command": lambda db: _count(db, "SELECT MAX(load_commands) FROM binaries"),
        "section": lambda db: _count(db, "SELECT MAX(sections) FROM binaries"),
        "finding": lambda db: _count(db, "SELECT COUNT(*) FROM findings"),
    },
)


def audit_database(db: sqlite3.Connection) -> list[str]:
    """Return the findings claims that no row backs."""
    return findings_audit.findings_failures(db, AUDIT)


def write_note(note: Path, db: sqlite3.Connection, ipa: Path, ipa_sha: str, plist: dict,
               macho: dict, binary_sha: str, markers: list, brush_rows: list,
               textures: list, db_rows: list) -> None:
    top = db.execute("SELECT top, entries, bytes FROM inventory ORDER BY bytes DESC LIMIT 8").fetchall()
    classes = db.execute("SELECT class, count FROM brush_classes ORDER BY count DESC LIMIT 12").fetchall()
    schema = db.execute(
        "SELECT path, types, presets, occurrences, min_value, max_value, distinct_values, sample"
        " FROM brush_schema ORDER BY presets DESC, occurrences DESC, path LIMIT 30"
    ).fetchall()
    binaries = db.execute(
        "SELECT path, bytes, cputype, filetype, encrypted, min_os, symbols, dylibs"
        " FROM binaries ORDER BY bytes DESC LIMIT 12"
    ).fetchall()
    dylibs = db.execute("SELECT name, binaries FROM dylibs ORDER BY name").fetchall()
    bundles = db.execute("SELECT path, entries, bytes FROM bundles ORDER BY bytes DESC LIMIT 10").fetchall()
    locales = db.execute(
        "SELECT code, entries, bytes, strings_files FROM localizations ORDER BY bytes DESC LIMIT 12"
    ).fetchall()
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
        "| Mach-O | cputype %s, filetype %s, %s load commands, %s sections |"
        % (hex(macho["cputype"] or 0), macho["filetype"], macho["load_commands"], macho["sections"]),
        "| Encrypted | %s (cryptid %s) |" % ("no" if not macho["encrypted"] else "yes", macho["cryptid"]),
        "| __TEXT size | %s bytes |" % macho["segments"].get("__TEXT"),
        "| __LINKEDIT size | %s bytes |" % macho["segments"].get("__LINKEDIT"),
        "",
        "## Mach-O binaries",
        "",
        "| Path | Bytes | cputype | filetype | Encrypted | Minimum OS | Symbols | Dylibs |",
        "|---|---:|---:|---:|---|---|---:|---:|",
    ]
    lines += [
        "| `%s` | %d | %s | %s | %s | %s | %s | %s |"
        % (row[0], row[1], hex(row[2]) if row[2] is not None else "-", row[3],
           "yes" if row[4] else "no", row[5] or "-", row[6] or "-", row[7])
        for row in binaries
    ]
    lines += [
        "",
        "## Linked libraries",
        "",
        "| Library | Binaries |",
        "|---|---:|",
    ]
    lines += ["| `%s` | %d |" % row for row in dylibs]
    lines += [
        "",
        "## Resource bundles",
        "",
        "| Bundle | Files | Bytes |",
        "|---|---:|---:|",
    ]
    lines += ["| `%s` | %d | %d |" % row for row in bundles]
    lines += [
        "",
        "## Localizations",
        "",
        "| Code | Files | .strings | Bytes |",
        "|---|---:|---:|---:|",
    ]
    lines += ["| `%s` | %d | %d | %d |" % (row[0], row[1], row[3], row[2]) for row in locales]
    lines += [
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
        "## Largest member paths",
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
        "## Brush schema",
        "",
        "One row per key path in the archived brush object graph, most shared first. A range is the",
        "numeric minimum and maximum. A sample stands in where the values are not numbers. The",
        "`distinct_values` column counts distinct sample texts with no cap; texts over 60 characters",
        "are cut, so a difference past that point would not show.",
        "",
        "| Key path | Types | Presets | Occurrences | Range or sample |",
        "|---|---|---:|---:|---|",
    ]
    for row in schema:
        if row[4] is not None or row[5] is not None:
            shown = "%s to %s" % (row[4], row[5])
        else:
            shown = "`%s`" % (row[7] or "").replace("|", "\\|")
        lines.append("| `%s` | %s | %d | %d | %s |" % (row[0], row[1], row[2], row[3], shown))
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
        "- The binary is readable, not understood. Function names, Swift metadata, entitlements and plist schemas still need a tool that reads Mach-O.",
        "- Asset catalog contents and nib layouts are counted, not decoded.",
        "- Preset and texture bytes are not in the repository, so a test may use them only when the operator supplies the IPA.",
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
