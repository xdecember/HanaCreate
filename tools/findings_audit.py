#!/usr/bin/env python3
"""Check that every concrete path, count and hash in a findings statement is in the database.

A findings row is prose written by hand next to generated tables. That makes it the one place
where a wrong path can survive: the row still inserts, the note still renders, and nothing
compares the sentence with the rows. This module reads the statements back and fails when a
claim has no row behind it.

Three claim kinds are checked:

- path: a token under a known archive root, such as `Payload/Procreate.app/Info.plist` or
  `assets/Settings.zip`. It must match a member path, a suffix of one or a glob over them.
  A token outside those roots, such as a source file name, is not a claim about the archive.
- count: `N <noun>` where the noun names a table or a column. It must equal that value.
- hash: a 64-character hex string. It must appear in a hash column.

Each toolkit supplies its own roots, columns and count rules, because the schemas differ.

Usage:
    failures = audit.findings_failures(db, config)
"""

from __future__ import annotations

import re
import sqlite3
from typing import Callable

HEX64 = re.compile(r"\b[0-9a-f]{64}\b")
NUMBER = re.compile(r"\b\d[\d,]*\b")
WORD = re.compile(r"[A-Za-z][A-Za-z\-]*")
TOKEN = re.compile(r"[A-Za-z0-9_./*@+\-~]+")


class AuditConfig:
    """What one toolkit lets a statement claim.

    `roots` are the archive path prefixes a statement may name. `path_columns` are the
    (table, column) pairs that hold member or library paths. `hash_columns` hold SHA-256
    values. `count_rules` maps a lower-case noun to a function of the connection, and the
    value it returns is the only accepted number for that noun.
    """

    def __init__(
        self,
        roots: tuple[str, ...],
        path_columns: tuple[tuple[str, str], ...],
        hash_columns: tuple[tuple[str, str], ...],
        count_rules: dict[str, Callable[[sqlite3.Connection], int]],
    ) -> None:
        self.roots = roots
        self.path_columns = path_columns
        self.hash_columns = hash_columns
        self.count_rules = count_rules


def _scalar(db: sqlite3.Connection, sql: str, params: tuple = ()) -> int:
    row = db.execute(sql, params).fetchone()
    if row is None or row[0] is None:
        return 0
    return int(row[0])


def _column_values(db: sqlite3.Connection, table: str, column: str) -> list[str]:
    """Read one text column; a missing table or column means no values, not an error."""
    try:
        rows = db.execute("SELECT %s FROM %s" % (column, table)).fetchall()
    except sqlite3.Error:
        return []
    return [row[0] for row in rows if isinstance(row[0], str)]


def _path_exists(token: str, paths: list[str]) -> bool:
    """Accept an exact member path, a suffix of one, or a glob over them."""
    if "*" in token or "?" in token:
        pattern = re.compile(
            "^" + re.escape(token).replace(r"\*", "[^/]*").replace(r"\?", ".") + "$"
        )
        for path in paths:
            for at, character in enumerate(path):
                if character == "/" and pattern.match(path[at + 1:]):
                    return True
            if pattern.match(path):
                return True
        return False
    for path in paths:
        if path == token or path.endswith("/" + token):
            return True
    return False


def _count_claim(statement: str) -> list[tuple[int, list[str]]]:
    """Return (number, candidate nouns) pairs an audit can test.

    A claim may put an adjective or a model name between the number and the noun, as in
    `394 .brush presets` or `4 Mach-O binaries`, so up to four words after the number are
    offered as single nouns and as two-word nouns. The first one with a rule wins.
    """
    claims: list[tuple[int, list[str]]] = []
    numbers = list(NUMBER.finditer(statement))
    for match in numbers:
        try:
            value = int(match.group(0).replace(",", ""))
        except ValueError:
            continue
        # The noun must sit in the same clause: stop at punctuation or at the next number,
        # so `machine 183. The APK carries 59 native libraries` cannot claim 183 libraries.
        later = [other.start() for other in numbers if other.start() > match.end()]
        stop = min(later) if later else len(statement)
        segment = statement[match.end():stop]
        terminator = re.search(r"[.,;:()\[\]]", segment)
        if terminator:
            segment = segment[:terminator.start()]
        after = WORD.findall(segment.lower())[:4]
        if not after:
            continue
        candidates: list[str] = []
        for index in range(min(4, len(after))):
            candidates.append(after[index])
            if index + 1 < len(after):
                candidates.append(after[index] + " " + after[index + 1])
        claims.append((value, candidates))
    return claims


def _normalise(noun: str) -> list[str]:
    """Singular and plural spellings of one noun."""
    forms = [noun]
    if noun.endswith("ies"):
        forms.append(noun[:-3] + "y")
    if noun.endswith("es"):
        forms.append(noun[:-2])
    if noun.endswith("s"):
        forms.append(noun[:-1])
    return forms


def findings_failures(db: sqlite3.Connection, config: AuditConfig) -> list[str]:
    """Return one message per unbacked claim. An empty list means every claim has a row."""
    paths: list[str] = []
    for table, column in config.path_columns:
        paths.extend(_column_values(db, table, column))
    hashes = {
        value.lower()
        for table, column in config.hash_columns
        for value in _column_values(db, table, column)
    }

    rows = db.execute("SELECT id, statement FROM findings").fetchall()
    failures: list[str] = []
    for finding_id, statement in rows:
        text = statement or ""

        for token in TOKEN.findall(text):
            if not token.startswith(config.roots):
                continue
            if token.endswith((".", ",", ";")):
                token = token.rstrip(".,;")
            if not _path_exists(token, paths):
                failures.append(
                    "%s: path %s is not a member path in this database" % (finding_id, token)
                )

        for token in HEX64.findall(text.lower()):
            if token not in hashes:
                failures.append(
                    "%s: hash %.12s... is not a stored sha256 or apk/ipa hash"
                    % (finding_id, token)
                )

        for value, candidates in _count_claim(text):
            for noun in candidates:
                # A single adjective such as "binary" is not a count noun; a plural is.
                if " " not in noun and not noun.endswith("s"):
                    continue
                rule = next(
                    (config.count_rules[form] for form in _normalise(noun) if form in config.count_rules),
                    None,
                )
                if rule is None:
                    continue
                expected = rule(db)
                if value != expected:
                    failures.append(
                        "%s: count %d %s, but the rows hold %d" % (finding_id, value, noun, expected)
                    )
                break
    return failures
