#!/usr/bin/env python3
"""Validate i18n catalogs and placeholders for HanaCreate."""

import argparse
from collections import Counter
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parent.parent
CATALOG_DIR = ROOT / "crates/core/src/i18n"
CATALOGS = {
    "th": CATALOG_DIR / "thai.rs",
    "zh-CN": CATALOG_DIR / "simplified_chinese.rs",
}
SCAN_DIRS = [
    ROOT / "crates/core/src",
    ROOT / "crates/engine/src",
    ROOT / "desktop/src",
]

STRING_LITERAL = r'"((?:\\.|[^"\\])*)"'
PAIR_RE = re.compile(rf"\(\s*{STRING_LITERAL}\s*,\s*{STRING_LITERAL}\s*\)")
CALL_RE = re.compile(rf"\b(?:tr|trf)\s*\(\s*{STRING_LITERAL}")
PLACEHOLDER_RE = re.compile(r"\{([1-9][0-9]*)\}")


def unescape_rust_string(raw: str) -> str:
    return (
        raw.replace(r"\\", "\x00")
        .replace(r'\"', '"')
        .replace(r"\n", "\n")
        .replace(r"\r", "\r")
        .replace(r"\t", "\t")
        .replace("\x00", "\\")
    )


def parse_catalog(path: Path) -> list[tuple[str, str]]:
    text = path.read_text(encoding="utf-8")
    return [(unescape_rust_string(k), unescape_rust_string(v)) for k, v in PAIR_RE.findall(text)]


def placeholder_counts(text: str) -> Counter[str]:
    return Counter(PLACEHOLDER_RE.findall(text))


def collect_source_keys() -> set[str]:
    keys: set[str] = set()
    for base in SCAN_DIRS:
        if not base.exists():
            continue
        for file in base.rglob("*.rs"):
            if file.parent == CATALOG_DIR or file == ROOT / "crates/core/src/i18n.rs":
                continue
            text = file.read_text(encoding="utf-8")
            for match in CALL_RE.finditer(text):
                keys.add(unescape_rust_string(match.group(1)))
    return keys


def main() -> int:
    parser = argparse.ArgumentParser(description="Check HanaCreate i18n catalogs and placeholders.")
    parser.add_argument("--catalog", action="store_true", help="List source keys and missing translations.")
    parser.add_argument("--complete", action="store_true", help="Fail if any source key is missing from a catalog.")
    args = parser.parse_args()

    errors: list[str] = []
    parsed: dict[str, dict[str, str]] = {}

    for locale, path in CATALOGS.items():
        if not path.exists():
            errors.append(f"{locale}: missing catalog file {path.relative_to(ROOT)}")
            continue
        entries = parse_catalog(path)
        seen: dict[str, str] = {}
        for key, value in entries:
            if key in seen:
                errors.append(f"{locale}: duplicate key {key!r}")
            seen[key] = value
            if not value.strip():
                errors.append(f"{locale}: empty translation for {key!r}")
            expected = placeholder_counts(key)
            actual = placeholder_counts(value)
            if expected != actual:
                errors.append(
                    f"{locale}: placeholder mismatch for {key!r}: expected {dict(expected)}, got {dict(actual)}"
                )
        parsed[locale] = seen

    if args.catalog or args.complete:
        source_keys = collect_source_keys()
        if args.catalog:
            print(f"Source keys found: {len(source_keys)}")
            for key in sorted(source_keys):
                print(f"  {key}")
        for locale, entries in parsed.items():
            missing = sorted(key for key in source_keys if key not in entries)
            if missing:
                print(f"{locale}: {len(missing)} missing source key(s):")
                for key in missing:
                    print(f"  {key}")
                if args.complete:
                    errors.append(f"{locale}: missing {len(missing)} source key(s)")

    if errors:
        for err in errors:
            print(f"ERROR: {err}", file=sys.stderr)
        return 1

    summary = ", ".join(f"{locale}={len(entries)}" for locale, entries in parsed.items())
    print(f"i18n OK ({summary})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
