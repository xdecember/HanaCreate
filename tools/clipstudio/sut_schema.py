#!/usr/bin/env python3
"""Build a brush schema map from Clip Studio Paint .sut files.

A .sut file is a SQLite database. Its `Variant` table holds one row per brush
variant, with one column per setting. This module records one row per column:
its observed types, how many variants and files carry a value, the numeric
range, the distinct value count and a sample. The result lands in a SQLite
database under the table `brush_schema`, so it can be queried like the
Procreate one.
"""

from __future__ import annotations

import argparse
import glob
import hashlib
import sqlite3
import sys
from pathlib import Path

SCHEMA = """
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE brush_schema (
    path TEXT PRIMARY KEY, types TEXT NOT NULL, presets INTEGER NOT NULL,
    occurrences INTEGER NOT NULL, min_value REAL, max_value REAL,
    distinct_values INTEGER NOT NULL, sample TEXT NOT NULL
);
"""


def find_sut_files(source) -> list[Path]:
    """Return the .sut files named by a file, directory or glob pattern."""
    text = str(source)
    if any(char in text for char in "*?[]"):
        return sorted(Path().glob(text))
    path = Path(text)
    if path.is_file():
        return [path]
    if path.is_dir():
        return sorted(path.rglob("*.sut"))
    return []


def _type_name(value) -> str:
    if isinstance(value, bool):
        return "bool"
    if isinstance(value, int):
        return "int"
    if isinstance(value, float):
        return "float"
    if isinstance(value, str):
        return "text"
    if isinstance(value, (bytes, bytearray)):
        return "blob"
    if value is None:
        return "null"
    return type(value).__name__


def _sample(value) -> str:
    if isinstance(value, (bytes, bytearray)):
        return "blob(%d)" % len(value)
    text = str(value)
    if len(text) > 60:
        text = text[:60]
    return text


def read_sut_schema(files: list[Path]) -> list[tuple]:
    """Build brush_schema rows from the Variant table of every .sut file."""
    stats: dict = {}

    def bucket(column: str) -> dict:
        return stats.setdefault(column, {
            "types": set(), "presets": 0, "occurrences": 0,
            "min": None, "max": None, "distinct": set(), "sample": "",
            "files": set(),
        })

    for file_index, path in enumerate(files):
        try:
            connection = sqlite3.connect(str(path))
            cursor = connection.execute("SELECT * FROM Variant")
            columns = [description[0] for description in cursor.description]
            rows = cursor.fetchall()
            connection.close()
        except sqlite3.Error:
            continue

        for column in columns:
            bucket(column)

        for row in rows:
            for index, column in enumerate(columns):
                value = row[index]
                if value is None:
                    continue
                item = bucket(column)
                item["types"].add(_type_name(value))
                item["presets"] += 1
                item["occurrences"] += 1
                item["files"].add(str(path))
                if isinstance(value, (int, float)) and not isinstance(value, bool):
                    if item["min"] is None or value < item["min"]:
                        item["min"] = value
                    if item["max"] is None or value > item["max"]:
                        item["max"] = value
                if isinstance(value, (bytes, bytearray)):
                    key = hashlib.sha256(value).hexdigest()
                else:
                    key = _sample(value)
                item["distinct"].add(key)
                if not item["sample"]:
                    item["sample"] = _sample(value)

    rows_out = []
    for column in sorted(stats):
        item = stats[column]
        types = ",".join(sorted(item["types"])) if item["types"] else "null"
        sample = item["sample"] if item["sample"] else "null"
        rows_out.append((
            column,
            types,
            item["presets"],
            item["occurrences"],
            item["min"],
            item["max"],
            len(item["distinct"]),
            sample,
        ))
    return rows_out


def write_database(database: Path, rows: list[tuple], files: list[Path]) -> None:
    """Write the schema rows to a fresh SQLite database."""
    if database.exists():
        database.unlink()
    connection = sqlite3.connect(str(database))
    connection.executescript(SCHEMA)
    connection.executemany(
        "INSERT INTO brush_schema VALUES (?,?,?,?,?,?,?,?)", rows
    )
    connection.execute(
        "INSERT INTO meta VALUES (?,?)", ("sut_files", str(len(files)))
    )
    connection.execute(
        "INSERT INTO meta VALUES (?,?)", ("schema_columns", str(len(rows)))
    )
    connection.commit()
    connection.close()


def write_note(note: Path, rows: list[tuple], files: list[Path]) -> None:
    """Write a short Markdown summary of the schema."""
    lines = [
        "# Clip Studio Paint .sut brush schema",
        "",
        "Generated by `tools/clipstudio/sut_schema.py`. The .sut files stay outside the repository.",
        "",
        "## Corpus",
        "",
        "| Measure | Value |",
        "|---|---:|",
        "| .sut files | %d |" % len(files),
        "| Variant columns | %d |" % len(rows),
        "| Columns with values | %d |" % sum(1 for row in rows if row[2] > 0),
        "",
        "## Schema",
        "",
        "One row per `Variant` column, most shared first. A range is the numeric minimum and "
        "maximum. A sample stands in where the values are not numbers. `distinct_values` counts "
        "distinct sample texts with no cap; texts over 60 characters are cut. Blob columns are "
        "counted by distinct byte content.",
        "",
        "| Column | Types | Presets | Occurrences | Range or sample | Distinct |",
        "|---|---|---:|---:|---|---:|",
    ]
    ordered = sorted(rows, key=lambda row: (-row[2], -row[3], row[0]))
    for row in ordered[:60]:
        if row[4] is not None or row[5] is not None:
            shown = "%s to %s" % (row[4], row[5])
        else:
            shown = "`%s`" % (row[7] or "").replace("|", "\\|")
        lines.append(
            "| `%s` | %s | %d | %d | %s | %d |"
            % (row[0], row[1], row[2], row[3], shown, row[6])
        )
    note.parent.mkdir(parents=True, exist_ok=True)
    note.write_text("\n".join(lines) + "\n", encoding="utf-8")


def command_schema(database: Path, limit: int) -> int:
    """Print the brush columns, most shared first."""
    connection = sqlite3.connect("file:%s?mode=ro" % database, uri=True)
    rows = connection.execute(
        "SELECT path, types, presets, occurrences, min_value, max_value, "
        "distinct_values, sample FROM brush_schema ORDER BY presets DESC, "
        "occurrences DESC, path LIMIT ?",
        (limit,),
    ).fetchall()
    connection.close()
    print("path\ttypes\tpresets\toccurrences\tmin\tmax\tdistinct_values\tsample")
    for row in rows:
        print("\t".join("" if value is None else str(value) for value in row))
    return 0


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sut", required=True, help="a .sut file, directory or glob")
    parser.add_argument("--sqlite", required=True, help="output SQLite database")
    parser.add_argument("--markdown", help="optional Markdown note")
    parser.add_argument("--limit", type=int, default=40, help="rows to print")
    args = parser.parse_args(argv)

    files = find_sut_files(args.sut)
    if not files:
        raise SystemExit("error: no .sut files found for %s" % args.sut)

    rows = read_sut_schema(files)
    database = Path(args.sqlite)
    database.parent.mkdir(parents=True, exist_ok=True)
    write_database(database, rows, files)
    if args.markdown:
        write_note(Path(args.markdown), rows, files)

    print("sut files: %d" % len(files))
    print("schema columns: %d" % len(rows))
    print("database: %s" % database)
    return command_schema(database, args.limit)


if __name__ == "__main__":
    raise SystemExit(main())
