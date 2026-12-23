#!/usr/bin/env python3
"""List English-only line comments across a repository."""

from __future__ import annotations

import argparse
import json
import re
import sys
import unicodedata
from dataclasses import asdict, dataclass
from pathlib import Path

SKIP_DIRS = {
    ".git",
    "target",
    "build",
    ".gradle",
    "node_modules",
    "__pycache__",
    ".venv",
    "venv",
}

EXT_COMMENT_PREFIXES: dict[str, tuple[str, ...]] = {
    ".rs": ("//",),
    ".kt": ("//",),
    ".kts": ("//",),
    ".java": ("//",),
    ".c": ("//",),
    ".cc": ("//",),
    ".cpp": ("//",),
    ".h": ("//",),
    ".hpp": ("//",),
    ".swift": ("//",),
    ".ts": ("//",),
    ".tsx": ("//",),
    ".js": ("//",),
    ".jsx": ("//",),
    ".go": ("//",),
    ".py": ("#",),
    ".sh": ("#",),
    ".bash": ("#",),
    ".zsh": ("#",),
    ".toml": ("#",),
    ".yaml": ("#",),
    ".yml": ("#",),
}

THAI_RE = re.compile(r"[\u0E00-\u0E7F]")
CJK_RE = re.compile(r"[\u3400-\u4DBF\u4E00-\u9FFF\uF900-\uFAFF]")
ASCII_LETTER_RE = re.compile(r"[A-Za-z]")


@dataclass(frozen=True)
class CommentEntry:
    file: str
    line: int
    comment: str


def is_english_only(text: str) -> bool:
    if not ASCII_LETTER_RE.search(text):
        return False
    if THAI_RE.search(text) or CJK_RE.search(text):
        return False
    for character in text:
        if unicodedata.category(character).startswith("L") and ord(character) > 0x7F:
            if "LATIN" not in unicodedata.name(character, ""):
                return False
    return True


def extract_line_comment(line: str, prefixes: tuple[str, ...]) -> str | None:
    stripped = line.lstrip()
    for prefix in prefixes:
        if stripped.startswith(prefix):
            return stripped[len(prefix) :].strip()
    return None


def scan_repo(root: Path, extensions: set[str]) -> list[CommentEntry]:
    entries: list[CommentEntry] = []
    for path in sorted(root.rglob("*")):
        if any(part in SKIP_DIRS for part in path.relative_to(root).parts):
            continue
        if not path.is_file():
            continue
        ext = path.suffix.lower()
        if ext not in extensions:
            continue
        prefixes = EXT_COMMENT_PREFIXES.get(ext)
        if not prefixes:
            continue
        try:
            lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
        except OSError:
            continue
        rel = path.relative_to(root).as_posix()
        for idx, line in enumerate(lines, start=1):
            if idx == 1 and ext in {".py", ".sh", ".bash", ".zsh"} and line.lstrip().startswith("#!"):
                continue
            comment = extract_line_comment(line, prefixes)
            if comment is not None and is_english_only(comment):
                entries.append(CommentEntry(file=rel, line=idx, comment=comment))
    return entries


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--root",
        type=Path,
        default=Path(__file__).resolve().parent.parent,
        help="Repository root directory",
    )
    parser.add_argument(
        "--ext",
        action="append",
        dest="exts",
        help="File extension to include (e.g. .rs, .kt). Defaults to all supported code extensions.",
    )
    parser.add_argument(
        "--format",
        choices=("text", "json"),
        default="text",
        help="Output format",
    )
    parser.add_argument(
        "--limit",
        type=int,
        default=0,
        help="Max entries to print (0 = unlimited)",
    )
    args = parser.parse_args(argv)

    root = args.root.resolve()
    if not root.is_dir():
        print(f"Root directory not found: {root}", file=sys.stderr)
        return 2

    extensions = (
        {e.lower() if e.startswith(".") else f".{e.lower()}" for e in args.exts}
        if args.exts
        else set(EXT_COMMENT_PREFIXES.keys())
    )

    entries = scan_repo(root, extensions)
    total = len(entries)
    if args.limit > 0:
        entries = entries[: args.limit]

    if args.format == "json":
        print(json.dumps([asdict(e) for e in entries], ensure_ascii=False, indent=2))
    else:
        for e in entries:
            print(f"{e.file}:{e.line}: {e.comment}")
        print(f"English-only comments: {total} (showing {len(entries)})", file=sys.stderr)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
