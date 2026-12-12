#!/usr/bin/env python3
"""Benchmark decoded CPU tile cache and persist matched-trial provenance."""

from __future__ import annotations

import argparse
import json
import re
import sqlite3
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path

from benchmark_gpu_tiles import ROOT, init_database, machine_sample, run, sha256_file, source_fingerprint

BINARY = ROOT / "target" / "release" / "examples" / "tile_cache_bench"
WORKLOAD = "cpu-decoded-tile-cache-256x256-256tiles-v1"


def metrics(line: str) -> dict[str, str]:
    return dict(re.findall(r"([a-z][a-z0-9_]+)=([^ ]+)", line))


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / "target" / "benchmarks" / "session-tile-benchmark.json")
    parser.add_argument("--database", type=Path, default=ROOT / "target" / "benchmarks" / "gpu-tile-benchmark.sqlite3")
    args = parser.parse_args()

    run("cargo", "build", "--release", "-p", "hanacreate-session", "--example", "tile_cache_bench", capture=False)
    binary_hash = sha256_file(BINARY)
    revision, source_hash, dirty = source_fingerprint()
    device = machine_sample()
    started = datetime.now(timezone.utc).isoformat()
    output = run(str(BINARY))
    if sha256_file(BINARY) != binary_hash:
        raise RuntimeError("benchmark binary changed while the trial series was running")

    trial_lines = [line for line in output.splitlines() if line.startswith("trial=")]
    if len(trial_lines) != 5:
        raise RuntimeError(f"expected five matched trials, received {len(trial_lines)}")
    summary_line = next((line for line in output.splitlines() if line.startswith("median ")), "")
    summary = metrics(summary_line)
    trials = []
    for index, line in enumerate(trial_lines, 1):
        values = metrics(line)
        duration_ns = int((float(values["cold_ms"]) + float(values["warm_ms"])) * 1_000_000)
        trials.append({
            "index": index,
            "started_at": started,
            "duration_ns": duration_ns,
            "environment": device,
            "metrics": values,
            "raw_output": line,
        })

    artifact = {
        "schema_version": 1,
        "created_at": datetime.now(timezone.utc).isoformat(),
        "workload": WORKLOAD,
        "device": device,
        "source_revision": revision,
        "source_sha256": source_hash,
        "source_dirty": dirty,
        "binary": str(BINARY.relative_to(ROOT)),
        "binary_sha256": binary_hash,
        "trials": trials,
        "summary": summary,
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(artifact, indent=2) + "\n")

    init_database(args.database)
    with sqlite3.connect(args.database) as db:
        cursor = db.execute(
            "INSERT INTO benchmark_runs(created_at, workload, source_revision, source_sha256, source_dirty, binary_sha256, device_json, trial_count, status) VALUES (?, ?, ?, ?, ?, ?, ?, 0, 'running')",
            (started, WORKLOAD, revision, source_hash, int(dirty), binary_hash, json.dumps(device, sort_keys=True)),
        )
        run_id = cursor.lastrowid
        for trial in trials:
            db.execute(
                "INSERT INTO benchmark_trials(run_id, trial_index, started_at, duration_ns, environment_json, metrics_json, raw_output) VALUES (?, ?, ?, ?, ?, ?, ?)",
                (run_id, trial["index"], trial["started_at"], trial["duration_ns"], json.dumps(trial["environment"], sort_keys=True), json.dumps(trial["metrics"], sort_keys=True), trial["raw_output"]),
            )
        db.execute("UPDATE benchmark_runs SET status='complete', completed_at=?, trial_count=? WHERE id=?", (datetime.now(timezone.utc).isoformat(), len(trials), run_id))
    print(output, end="")
    print(f"evidence={args.output.relative_to(ROOT)} database={args.database.relative_to(ROOT)} run_id={run_id}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
