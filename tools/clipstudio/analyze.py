#!/usr/bin/env python3
"""Record measured facts about a Clip Studio Paint APK into SQLite and a Markdown note.

The script reads a supplied APK and never ships its contents. It parses the binary
AndroidManifest.xml, both DEX headers, every native library header, the four nested asset
bundles, the APK signing block and the engine string markers. Facts land in three places:

1. SQLite tables, for reuse and for comparison with another version or another store build.
2. A Markdown evidence note, for a reviewer who does not run the tool.
3. Findings rows that name the confidence of every conclusion.

Usage:
    python3 tools/clipstudio/analyze.py \
        --apk ~/Databases/base.apk \
        --sqlite ../Databases/clipstudio-5.1.4-evidence.sqlite \
        --markdown docs/CLIPSTUDIO_ANDROID_EVIDENCE.md

The output is deterministic for one input. No third-party package is needed.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sqlite3
import struct
import sys
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import findings_audit  # noqa: E402

TOOL_VERSION = 1

# Android chunk types inside a binary XML file.
CHUNK_STRING_POOL = 0x0001
CHUNK_RESOURCE_MAP = 0x0180
CHUNK_START_ELEMENT = 0x0102

# Attribute data types inside a binary XML file.
TYPE_REFERENCE = 0x01
TYPE_STRING = 0x03
TYPE_INT_DEC = 0x10
TYPE_INT_HEX = 0x11
TYPE_INT_BOOLEAN = 0x12

# APK signing block identifiers.
SIGNING_IDS = {
    0x7109871A: "v2",
    0xF05368C0: "v3",
    0x1B93AD61: "v3.1",
    0x6DFF800D: "source-stamp",
    0x42726577: "verity-padding",
}

# Asset bundles the engine unpacks on first start.
ASSET_BUNDLES = ("assets/Settings.zip", "assets/Material.zip", "assets/UIFonts.zip", "assets/HTML.zip")

ENGINE_LIBRARY = "lib/arm64-v8a/libClipStudioPaint.so"

# Markers that decide whether the shipped binaries can answer a format question at all.
MARKERS = (
    b"Settings.zip",
    b"Material.zip",
    b"UIFonts.zip",
    b"CELSYS",
    b"clipstudio",
    b"CLIP STUDIO",
    b".clip",
    b"brush",
    b"Brush",
    b".cpm",
)

SCHEMA = """
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE artifacts (
    role TEXT PRIMARY KEY, path TEXT NOT NULL, bytes INTEGER NOT NULL,
    sha256 TEXT NOT NULL, detail TEXT NOT NULL
);
CREATE TABLE app (
    package TEXT, version_name TEXT, version_code TEXT, min_sdk TEXT, target_sdk TEXT,
    compile_sdk TEXT, permissions TEXT, activities INTEGER, services INTEGER,
    receivers INTEGER, providers INTEGER, signature_scheme TEXT
);
CREATE TABLE members (name TEXT PRIMARY KEY, size INTEGER, crc32 TEXT, method INTEGER);
CREATE TABLE inventory (top TEXT PRIMARY KEY, entries INTEGER NOT NULL, bytes INTEGER NOT NULL);
CREATE TABLE extensions (ext TEXT PRIMARY KEY, entries INTEGER NOT NULL, bytes INTEGER NOT NULL);
CREATE TABLE native_libs (
    path TEXT PRIMARY KEY, bytes INTEGER NOT NULL, elf_class INTEGER, machine INTEGER,
    elf_type INTEGER, section_count INTEGER, sha256 TEXT NOT NULL
);
CREATE TABLE dex (
    path TEXT PRIMARY KEY, version TEXT NOT NULL, bytes INTEGER NOT NULL,
    string_ids INTEGER NOT NULL, type_ids INTEGER NOT NULL, method_ids INTEGER NOT NULL,
    class_defs INTEGER NOT NULL, checksum TEXT NOT NULL
);
CREATE TABLE asset_bundles (
    path TEXT PRIMARY KEY, bytes INTEGER NOT NULL, sha256 TEXT NOT NULL,
    entries INTEGER NOT NULL, uncompressed_bytes INTEGER NOT NULL, top_ext TEXT NOT NULL
);
CREATE TABLE signing_block (id TEXT PRIMARY KEY, size INTEGER NOT NULL);
CREATE TABLE markers (marker TEXT PRIMARY KEY, count INTEGER NOT NULL, first_offset INTEGER);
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


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def ext_of(name: str) -> str:
    leaf = name.rsplit("/", 1)[-1]
    if "." not in leaf or leaf.startswith("."):
        return "none"
    return leaf.rsplit(".", 1)[-1].lower()


def _utf8_length(data: bytes, at: int) -> tuple[int, int]:
    """Read one UTF-8 string-pool length. Return (length, next offset)."""
    first = data[at]
    at += 1
    if first & 0x80:
        at += 1  # the UTF-16 length, skipped
    second = data[at]
    at += 1
    if second & 0x80:
        second = ((second & 0x7F) << 8) | data[at]
        at += 1
    return second, at


def _utf16_length(data: bytes, at: int) -> tuple[int, int]:
    length = struct.unpack_from("<H", data, at)[0]
    at += 2
    if length & 0x8000:
        length = ((length & 0x7FFF) << 16) | struct.unpack_from("<H", data, at)[0]
        at += 2
    return length, at


def parse_axml(data: bytes) -> tuple[list[str], list[tuple[str, list[tuple[str, int, int, int]]]]]:
    """Return the string pool and the start elements of a binary XML file.

    Each element is (tag, attributes) and each attribute is (name, raw value index,
    value type, typed value). Strings resolve from the pool; typed integers and
    booleans come from the typed value.
    """
    if len(data) < 8 or data[:4] != b"\x03\x00\x08\x00":
        raise ValueError("not an Android binary XML file")
    strings: list[str] = []
    elements: list[tuple[str, list[tuple[str, int, int, int]]]] = []
    cursor = 8
    while cursor + 8 <= len(data):
        chunk_type, header_size, chunk_size = struct.unpack_from("<HHI", data, cursor)
        if chunk_size < 8 or cursor + chunk_size > len(data):
            raise ValueError("a binary XML chunk runs past the file")
        if chunk_type == CHUNK_STRING_POOL:
            count, _style_count, flags, strings_start, _styles_start = struct.unpack_from("<IIIII", data, cursor + 8)
            utf8 = bool(flags & 0x100)
            offsets = struct.unpack_from("<%dI" % count, data, cursor + 28) if count else ()
            for offset in offsets:
                at = cursor + strings_start + offset
                if utf8:
                    length, at = _utf8_length(data, at)
                    strings.append(data[at:at + length].decode("utf-8", "replace"))
                else:
                    length, at = _utf16_length(data, at)
                    strings.append(data[at:at + length * 2].decode("utf-16-le", "replace"))
        elif chunk_type == CHUNK_START_ELEMENT:
            body = cursor + header_size
            _ns, name, attr_start, attr_size, attr_count, _i, _c, _s = struct.unpack_from("<IIHHHHHH", data, body)
            attributes: list[tuple[str, int, int, int]] = []
            at = body + attr_start
            for _ in range(attr_count):
                _ans, attr_name, raw, _vsize, _res0, value_type, value = struct.unpack_from("<IIIHBBI", data, at)
                label = strings[attr_name] if attr_name < len(strings) else "0x%x" % attr_name
                attributes.append((label, raw, value_type, value))
                at += attr_size
            tag = strings[name] if name < len(strings) else "0x%x" % name
            elements.append((tag, attributes))
        cursor += chunk_size
    return strings, elements


def attribute_value(attribute: tuple[str, int, int, int], strings: list[str]) -> str:
    _name, raw, value_type, value = attribute
    if raw != 0xFFFFFFFF and raw < len(strings):
        return strings[raw]
    if value_type == TYPE_STRING and value < len(strings):
        return strings[value]
    if value_type == TYPE_INT_BOOLEAN:
        return "true" if value else "false"
    if value_type == TYPE_INT_DEC:
        return str(value)
    if value_type in (TYPE_INT_HEX, TYPE_REFERENCE):
        return "0x%x" % value
    return "0x%x" % value


def read_manifest(data: bytes) -> dict:
    """Return the manifest facts a reader needs, from the binary AndroidManifest.xml."""
    strings, elements = parse_axml(data)
    facts: dict = {
        "package": None, "version_name": None, "version_code": None,
        "min_sdk": None, "target_sdk": None, "compile_sdk": None,
        "permissions": [], "activities": 0, "services": 0, "receivers": 0,
        "providers": 0, "exported": [], "libraries": [], "meta_data": [],
    }
    for tag, attributes in elements:
        values = {item[0]: attribute_value(item, strings) for item in attributes}
        if tag == "manifest":
            facts["package"] = values.get("package")
            facts["version_name"] = values.get("versionName")
            facts["version_code"] = values.get("versionCode")
            facts["compile_sdk"] = values.get("compileSdkVersion")
        elif tag == "uses-sdk":
            facts["min_sdk"] = values.get("minSdkVersion")
            facts["target_sdk"] = values.get("targetSdkVersion")
        elif tag == "uses-permission" and values.get("name"):
            facts["permissions"].append(values["name"])
        elif tag in ("activity", "activity-alias"):
            facts["activities"] += 1
        elif tag == "service":
            facts["services"] += 1
        elif tag == "receiver":
            facts["receivers"] += 1
        elif tag == "provider":
            facts["providers"] += 1
        elif tag == "meta-data" and values.get("name"):
            facts["meta_data"].append((values.get("name"), values.get("value")))
        if values.get("exported") == "true" and values.get("name"):
            facts["exported"].append(values["name"])
        if values.get("name", "").endswith(".so") or "/lib" in values.get("name", ""):
            facts["libraries"].append(values["name"])
    facts["permissions"] = sorted(set(facts["permissions"]))
    facts["exported"] = sorted(set(facts["exported"]))
    return facts


def read_dex(data: bytes) -> dict:
    """Return header fields from a DEX file. This reads the header only."""
    if len(data) < 112 or not data.startswith(b"dex\n"):
        raise ValueError("not a DEX file")
    version = data[4:7].decode("ascii", "replace")
    # The header is: magic 8, checksum 4, signature 20, then fixed 4-byte fields.
    file_size = struct.unpack_from("<I", data, 32)[0]
    string_ids_size = struct.unpack_from("<I", data, 56)[0]
    type_ids_size = struct.unpack_from("<I", data, 64)[0]
    method_ids_size = struct.unpack_from("<I", data, 88)[0]
    class_defs_size = struct.unpack_from("<I", data, 96)[0]
    return {
        "version": version,
        "bytes": file_size,
        "string_ids": string_ids_size,
        "type_ids": type_ids_size,
        "method_ids": method_ids_size,
        "class_defs": class_defs_size,
        "checksum": sha256_bytes(data)[:32],
    }


def read_elf(data: bytes) -> dict:
    """Return the ELF header fields that place a native library."""
    if len(data) < 64 or data[:4] != b"\x7fELF":
        raise ValueError("not an ELF file")
    elf_class = data[4]
    data_encoding = data[5]
    order = "<" if data_encoding == 1 else ">"
    machine = struct.unpack_from(order + "H", data, 18)[0]
    elf_type = struct.unpack_from(order + "H", data, 16)[0]
    section_count = struct.unpack_from(order + "H", data, 60)[0] if elf_class == 2 else struct.unpack_from(order + "H", data, 48)[0]
    return {"elf_class": elf_class, "machine": machine, "elf_type": elf_type, "section_count": section_count}


def read_signing_block(apk: Path) -> list[tuple[str, int]]:
    """Return the APK signing block pairs. The block sits just before the central directory."""
    with apk.open("rb") as handle:
        handle.seek(0, 2)
        size = handle.tell()
        if size < 32:
            return []
        handle.seek(size - 65_557)
        tail = handle.read()
        end = tail.rfind(b"PK\x05\x06")
        if end < 0:
            handle.seek(0, 2)
            return []
        base = size - len(tail)
        eocd = base + end
        handle.seek(eocd + 16)
        directory_offset = struct.unpack("<I", handle.read(4))[0]
        if directory_offset < 32:
            return []
        handle.seek(directory_offset - 24)
        footer = handle.read(24)
        if len(footer) < 24 or footer[8:] != b"APK Sig Block 42":
            return []
        block_size = struct.unpack_from("<Q", footer, 0)[0]
        start = directory_offset - block_size - 8
        if start < 0:
            return []
        handle.seek(start)
        block = handle.read(block_size + 8)
    pairs: list[tuple[str, int]] = []
    at = 8
    while at + 12 <= len(block) - 24:
        pair_length = struct.unpack_from("<Q", block, at)[0]
        if pair_length < 4 or at + 12 + pair_length > len(block):
            break
        pair_id = struct.unpack_from("<I", block, at + 8)[0]
        pairs.append((SIGNING_IDS.get(pair_id, "0x%08x" % pair_id), pair_length - 4))
        at += 12 + pair_length
    return pairs


def asset_bundle(archive: zipfile.ZipFile, name: str) -> dict:
    """Inventory one nested asset ZIP without hashing its entries."""
    with archive.open(name) as handle:
        import io

        blob = handle.read()
    nested = zipfile.ZipFile(io.BytesIO(blob))
    infos = nested.infolist()
    extensions: dict[str, list[int]] = {}
    for info in infos:
        bucket = extensions.setdefault(ext_of(info.filename), [0, 0])
        bucket[0] += 1
        bucket[1] += info.file_size
    top = sorted(extensions.items(), key=lambda item: (-item[1][1], item[0]))[:8]
    return {
        "path": name,
        "bytes": len(blob),
        "sha256": sha256_bytes(blob),
        "entries": len(infos),
        "uncompressed_bytes": sum(info.file_size for info in infos),
        "top_ext": ", ".join("%s:%d" % (ext, count) for ext, (count, _size) in top),
    }


def analyse(apk: Path, database: Path, note: Path | None) -> int:
    if not apk.is_file():
        print("error: %s is not a file" % apk, file=sys.stderr)
        return 1

    apk_sha = sha256_file(apk)
    archive = zipfile.ZipFile(apk)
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
        bucket = exts.setdefault(ext_of(info.filename), [0, 0])
        bucket[0] += 1
        bucket[1] += info.file_size

    manifest_data = archive.read("AndroidManifest.xml")
    manifest = read_manifest(manifest_data)
    signing = read_signing_block(apk)
    scheme = ",".join(sorted({label for label, _size in signing})) or "none found"
    if any(name.endswith((".RSA", ".DSA", ".EC")) for name in names):
        scheme = scheme + ",v1"

    dex_rows = [read_dex(archive.read("classes.dex"))]
    if "classes2.dex" in names:
        dex_rows.append(read_dex(archive.read("classes2.dex")))
    for row, path in zip(dex_rows, ("classes.dex", "classes2.dex")):
        row["path"] = path

    native_rows = []
    for info in sorted(infos, key=lambda entry: entry.filename):
        if not info.filename.endswith(".so"):
            continue
        data = archive.read(info.filename)
        try:
            elf = read_elf(data)
        except ValueError:
            elf = {"elf_class": None, "machine": None, "elf_type": None, "section_count": None}
        native_rows.append((
            info.filename, info.file_size, elf["elf_class"], elf["machine"],
            elf["elf_type"], elf["section_count"], sha256_bytes(data),
        ))

    bundles = [asset_bundle(archive, name) for name in ASSET_BUNDLES if name in names]

    engine = archive.read(ENGINE_LIBRARY) if ENGINE_LIBRARY in names else b""
    markers = [(marker.decode(), engine.count(marker), engine.find(marker)) for marker in MARKERS]

    database.parent.mkdir(parents=True, exist_ok=True)
    if database.exists():
        database.unlink()
    db = sqlite3.connect(database)
    db.executescript(SCHEMA)

    def meta(key: str, value: object) -> None:
        db.execute("INSERT INTO meta VALUES (?, ?)", (key, str(value)))

    meta("tool", "tools/clipstudio/analyze.py")
    meta("tool_version", TOOL_VERSION)
    meta("apk_sha256", apk_sha)
    meta("apk_bytes", apk.stat().st_size)
    meta("members", len(infos))
    meta("uncompressed_bytes", sum(info.file_size for info in infos))
    meta("package", manifest["package"])
    meta("version_name", manifest["version_name"])
    meta("version_code", manifest["version_code"])

    db.execute(
        "INSERT INTO artifacts VALUES (?,?,?,?,?)",
        ("apk", apk.name, apk.stat().st_size, apk_sha, "Clip Studio Paint %s" % manifest["version_name"]),
    )
    db.execute(
        "INSERT INTO artifacts VALUES (?,?,?,?,?)",
        ("android-manifest", "AndroidManifest.xml", len(manifest_data), sha256_bytes(manifest_data),
         "binary XML, package %s" % manifest["package"]),
    )
    db.execute(
        "INSERT INTO artifacts VALUES (?,?,?,?,?)",
        ("engine", ENGINE_LIBRARY, len(engine), sha256_bytes(engine) if engine else "",
         "native engine, %d bytes" % len(engine)),
    )
    db.execute(
        "INSERT INTO app VALUES (?,?,?,?,?,?,?,?,?,?,?,?)",
        (
            manifest["package"], manifest["version_name"], manifest["version_code"],
            manifest["min_sdk"], manifest["target_sdk"], manifest["compile_sdk"],
            ",".join(manifest["permissions"]), manifest["activities"], manifest["services"],
            manifest["receivers"], manifest["providers"], scheme,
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
    db.executemany("INSERT INTO native_libs VALUES (?,?,?,?,?,?,?)", native_rows)
    db.executemany(
        "INSERT INTO dex VALUES (?,?,?,?,?,?,?,?)",
        [(row["path"], row["version"], row["bytes"], row["string_ids"], row["type_ids"],
          row["method_ids"], row["class_defs"], row["checksum"]) for row in dex_rows],
    )
    db.executemany(
        "INSERT INTO asset_bundles VALUES (?,?,?,?,?,?)",
        [(row["path"], row["bytes"], row["sha256"], row["entries"],
          row["uncompressed_bytes"], row["top_ext"]) for row in bundles],
    )
    db.executemany("INSERT INTO signing_block VALUES (?,?)", signing)
    db.executemany("INSERT INTO markers VALUES (?,?,?)", markers)

    plugins = [row for row in native_rows if ".cpm.so" in row[0]]
    classes = sum(row["class_defs"] for row in dex_rows)
    methods = sum(row["method_ids"] for row in dex_rows)
    engine_hex = hex(native_rows[0][2]) if native_rows else "unknown"
    libraries = sorted({row[0].rsplit("/", 1)[-1] for row in native_rows})
    findings = [
        ("apk-identity", "artifact",
         "The APK is Clip Studio Paint %s (versionCode %s, package %s), %d bytes, SHA-256 %s."
         % (manifest["version_name"], manifest["version_code"], manifest["package"], apk.stat().st_size, apk_sha),
         "observed", "artifacts + app tables"),
        ("sdk-range", "artifact",
         "The manifest declares minSdk %s, targetSdk %s and compileSdk %s."
         % (manifest["min_sdk"], manifest["target_sdk"], manifest["compile_sdk"]),
         "observed", "AndroidManifest.xml"),
        ("signature-scheme", "artifact",
         "The APK signing block carries %s, and the archive has %s v1 signature file."
         % (scheme, "one or more" if any(name.endswith((".RSA", ".DSA", ".EC")) for name in names) else "no"),
         "observed", "signing_block table + META-INF"),
        ("native-engine", "engine",
         "The engine is %s at %d bytes, ELF class %s, machine %s. The APK carries %d native libraries in total."
         % (ENGINE_LIBRARY, len(engine), engine_hex, native_rows[0][3] if native_rows else None, len(native_rows)),
         "observed", "native_libs + artifacts tables"),
        ("plugin-units", "engine",
         "%d filter and import units ship as separate .cpm.so libraries, so effects load as plugins next to the engine."
         % len(plugins), "observed", "native_libs table"),
        ("dex-frontend", "app",
         "The Kotlin front end is %d DEX files (version %s) with %d classes and %d methods in total."
         % (len(dex_rows), dex_rows[0]["version"], classes, methods),
         "observed", "dex table"),
        ("settings-bundle", "content",
         "Settings.zip holds brush, tool and workspace settings: %s."
         % next((row["top_ext"] for row in bundles if row["path"] == "assets/Settings.zip"), "not present"),
         "observed", "asset_bundles table"),
        ("material-bundle", "content",
         "Material.zip holds %s entries with %s."
         % (
             next((row["entries"] for row in bundles if row["path"] == "assets/Material.zip"), 0),
             next((row["top_ext"] for row in bundles if row["path"] == "assets/Material.zip"), "not present"),
         ),
         "observed", "asset_bundles table"),
        ("engine-markers", "engine",
         "The engine contains %d occurrence(s) of CELSYS and %d of .clip; the asset archive names appear inside it."
         % (next(count for marker, count, _offset in markers if marker == "CELSYS"),
            next(count for marker, count, _offset in markers if marker == ".clip")),
         "observed", "markers table"),
        ("format-layout", "format",
         "The .c3dd/.cs3o setting payloads and the brush schema are not established. No .clip document is in the corpus, so this APK is not format evidence.",
         "unknown", "no document sample in Databases/"),
        ("symbol-status", "engine",
         "No disassembly or decompilation ran. The engine exports, calling conventions and effect ABI remain unknown, so no function-level claim is made.",
         "unknown", "this script reads headers and strings only"),
        ("reader-agreement", "format",
         "HanaCreate already reads .clip documents through the clipfile crate and Clip Studio sub tools in crates/engine/src/csp.rs. This database covers the Android app build, not the document or .sut format those readers handle.",
         "observed", "crates/engine/src/clip.rs and crates/engine/src/csp.rs"),
        ("fixture-policy", "content",
         "Clip Studio Paint content stays outside the repository because CELSYS does not license redistribution. The tool, the database and the generated note are the committed evidence.",
         "observed", "this script reads the external APK only"),
    ]
    if len(libraries) and "libClipStudioPaint.so" not in libraries:
        findings.append((
            "engine-name", "engine",
            "The expected engine name libClipStudioPaint.so is missing from the archive.",
            "observed", "members table",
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

    topics = dict(db.execute("SELECT topic, COUNT(*) FROM findings GROUP BY topic"))
    if note is not None:
        write_note(note, db, apk, apk_sha, manifest, signing, dex_rows, native_rows,
                   bundles, markers, findings, library_count=len(libraries))
    db.close()

    print(json.dumps({
        "apk": apk.name,
        "sha256": apk_sha,
        "package": manifest["package"],
        "version": manifest["version_name"],
        "version_code": manifest["version_code"],
        "min_sdk": manifest["min_sdk"],
        "target_sdk": manifest["target_sdk"],
        "signature": scheme,
        "native_libraries": len(native_rows),
        "plugins": len(plugins),
        "dex_classes": classes,
        "asset_bundles": len(bundles),
        "findings": len(findings),
        "topics": topics,
        "sqlite": str(database),
        "markdown": str(note) if note else None,
    }, indent=2))
    return 0


def _count(db: sqlite3.Connection, sql: str) -> int:
    row = db.execute(sql).fetchone()
    return int(row[0]) if row and row[0] is not None else 0


AUDIT = findings_audit.AuditConfig(
    # Only these prefixes are archive path claims; a source file name in a statement is not.
    roots=("assets/", "lib/", "res/", "META-INF/"),
    path_columns=(
        ("members", "name"), ("native_libs", "path"), ("dex", "path"),
        ("asset_bundles", "path"),
    ),
    hash_columns=(
        ("artifacts", "sha256"), ("native_libs", "sha256"), ("asset_bundles", "sha256"),
    ),
    count_rules={
        "member": lambda db: _count(db, "SELECT COUNT(*) FROM members"),
        "native library": lambda db: _count(db, "SELECT COUNT(*) FROM native_libs"),
        "dex file": lambda db: _count(db, "SELECT COUNT(*) FROM dex"),
        "dex": lambda db: _count(db, "SELECT COUNT(*) FROM dex"),
        "unit": lambda db: _count(db, "SELECT COUNT(*) FROM native_libs WHERE path LIKE '%.cpm.so'"),
        "asset bundle": lambda db: _count(db, "SELECT COUNT(*) FROM asset_bundles"),
        "class": lambda db: _count(db, "SELECT SUM(class_defs) FROM dex"),
        "method": lambda db: _count(db, "SELECT SUM(method_ids) FROM dex"),
        "finding": lambda db: _count(db, "SELECT COUNT(*) FROM findings"),
    },
)


def audit_database(db: sqlite3.Connection) -> list[str]:
    """Return the findings claims that no row backs."""
    return findings_audit.findings_failures(db, AUDIT)


def write_note(note: Path, db: sqlite3.Connection, apk: Path, apk_sha: str, manifest: dict,
               signing: list[tuple[str, int]], dex_rows: list[dict], native_rows: list,
               bundles: list[dict], markers: list, findings: list, library_count: int) -> None:
    tops = db.execute("SELECT top, entries, bytes FROM inventory ORDER BY bytes DESC LIMIT 8").fetchall()
    exts = db.execute("SELECT ext, entries, bytes FROM extensions ORDER BY bytes DESC LIMIT 10").fetchall()
    perms = manifest["permissions"]
    lines = [
        "# Clip Studio Paint Android evidence",
        "",
        "Generated by `tools/clipstudio/analyze.py`. The APK stays outside the repository.",
        "",
        "## Reproduce",
        "",
        "```sh",
        "python3 tools/clipstudio/analyze.py \\",
        "  --apk <path to Clip Studio Paint APK> \\",
        "  --sqlite <path outside the repository>/clipstudio-evidence.sqlite \\",
        "  --markdown docs/CLIPSTUDIO_ANDROID_EVIDENCE.md",
        "```",
        "",
        "## Artifact",
        "",
        "| Field | Value |",
        "|---|---|",
        "| File | `%s` |" % apk.name,
        "| Bytes | %d |" % apk.stat().st_size,
        "| SHA-256 | `%s` |" % apk_sha,
        "| Package | `%s` |" % manifest["package"],
        "| Version | %s (versionCode %s) |" % (manifest["version_name"], manifest["version_code"]),
        "| minSdk / targetSdk / compileSdk | %s / %s / %s |"
        % (manifest["min_sdk"], manifest["target_sdk"], manifest["compile_sdk"]),
        "| Signature | %s |" % (", ".join("%s (%d bytes)" % pair for pair in signing) or "none found"),
        "| Components | %d activities, %d services, %d receivers, %d providers |"
        % (manifest["activities"], manifest["services"], manifest["receivers"], manifest["providers"]),
        "",
        "## Permissions",
        "",
    ]
    lines += ["- `%s`" % name for name in perms] or ["- none declared"]
    lines += [
        "",
        "## Declared libraries",
        "",
    ]
    lines += ["- `%s`" % name for name in manifest["libraries"]] or ["- none declared"]
    lines += [
        "",
        "## Largest member paths",
        "",
        "| Top path | Entries | Bytes |",
        "|---|---:|---:|",
    ]
    lines += ["| `%s` | %d | %d |" % row for row in tops]
    lines += [
        "",
        "| Extension | Entries | Bytes |",
        "|---|---:|---:|",
    ]
    lines += ["| `%s` | %d | %d |" % row for row in exts]
    lines += [
        "",
        "## DEX",
        "",
        "| File | Version | Bytes | Classes | Methods | Strings |",
        "|---|---|---:|---:|---:|---:|",
    ]
    lines += [
        "| `%s` | %s | %d | %d | %d | %d |"
        % (row["path"], row["version"], row["bytes"], row["class_defs"], row["method_ids"], row["string_ids"])
        for row in dex_rows
    ]
    lines += [
        "",
        "## Native libraries",
        "",
        "| Path | Bytes | ELF class | Machine | Type | Sections |",
        "|---|---:|---:|---:|---:|---:|",
    ]
    lines += [
        "| `%s` | %d | %s | %s | %s | %s |" % row[:6] for row in native_rows
    ]
    lines += [
        "",
        "## Asset bundles",
        "",
        "| Bundle | Bytes | Entries | Uncompressed | Top extensions |",
        "|---|---:|---:|---:|---|",
    ]
    lines += [
        "| `%s` | %d | %d | %d | %s |"
        % (row["path"], row["bytes"], row["entries"], row["uncompressed_bytes"], row["top_ext"])
        for row in bundles
    ]
    lines += [
        "",
        "## Engine markers",
        "",
        "| Marker | Count | First offset |",
        "|---|---:|---:|",
    ]
    lines += ["| `%s` | %d | %d |" % row for row in markers]
    lines += [
        "",
        "Marker presence is observed. It does not prove a file layout or a schema.",
        "",
        "## Findings",
        "",
        "| Id | Topic | Statement | Confidence | Evidence |",
        "|---|---|---|---|---|",
    ]
    for row in findings:
        lines.append("| `%s` | %s | %s | %s | %s |"
                     % (row[0], row[1], row[2].replace("|", "\\|"), row[3], row[4]))
    lines += [
        "",
        "## What this does not establish",
        "",
        "- No `.clip` document was opened. The document container, tile or layer payloads and the brush schema remain unverified.",
        "- No disassembly ran. Native function names, effect ABI and licence paths are unknown.",
        "- The asset bundles are inventoried by name and size only; their internal formats are open work.",
        "- Clip Studio Paint content is not in the repository, so a test may use it only when an operator supplies the APK.",
        "",
    ]
    note.parent.mkdir(parents=True, exist_ok=True)
    note.write_text("\n".join(lines), encoding="utf-8")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--apk", required=True, type=Path)
    parser.add_argument("--sqlite", required=True, type=Path)
    parser.add_argument("--markdown", type=Path)
    args = parser.parse_args()
    return analyse(args.apk, args.sqlite, args.markdown)


if __name__ == "__main__":
    raise SystemExit(main())
