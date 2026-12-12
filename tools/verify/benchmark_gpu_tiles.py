#!/usr/bin/env python3
"""Run matched GPU tile benchmarks and retain reproducible JSON + SQLite evidence."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import re
import sqlite3
import statistics
import subprocess
import sys
import time
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BINARY = ROOT / "target" / "release" / "examples" / "gpu_tile_bench"
WORKLOAD = "gpu-tile-256x256-128tiles-600frames-v1"


def run(*args: str, capture: bool = True) -> str:
    result = subprocess.run(args, cwd=ROOT, text=True, capture_output=capture, check=True)
    return result.stdout if capture else ""


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def source_fingerprint() -> tuple[str, str, bool]:
    revision = run("git", "rev-parse", "HEAD").strip()
    dirty = bool(run("git", "status", "--porcelain"))
    digest = hashlib.sha256(run("git", "diff", "--binary", "HEAD").encode())
    untracked = run("git", "ls-files", "--others", "--exclude-standard").splitlines()
    for name in sorted(untracked):
        path = ROOT / name
        if path.is_file():
            digest.update(name.encode())
            digest.update(sha256_file(path).encode())
    return revision, digest.hexdigest(), dirty


def machine_sample() -> dict[str, object]:
    sample: dict[str, object] = {
        "system": platform.system(),
        "release": platform.release(),
        "machine": platform.machine(),
        "python": platform.python_version(),
    }
    try:
        sample["load_average"] = list(os.getloadavg())
    except (AttributeError, OSError):
        pass
    stat = Path("/proc/stat")
    if stat.is_file():
        def cpu_times() -> tuple[int, int]:
            fields = [int(value) for value in stat.read_text().splitlines()[0].split()[1:]]
            idle = fields[3] + (fields[4] if len(fields) > 4 else 0)
            return sum(fields), idle
        total_before, idle_before = cpu_times()
        time.sleep(0.1)
        total_after, idle_after = cpu_times()
        total_delta = total_after - total_before
        if total_delta > 0:
            sample["cpu_busy_percent"] = round(100.0 * (total_delta - (idle_after - idle_before)) / total_delta, 2)
    thermal_zones = []
    for type_path in Path("/sys/class/thermal").glob("thermal_zone*/type"):
        zone_type = type_path.read_text(errors="replace").strip()
        if not re.search(r"cpu|soc|ap", zone_type, re.IGNORECASE):
            continue
        temp_path = type_path.parent / "temp"
        try:
            temperature = int(temp_path.read_text().strip())
        except (OSError, ValueError):
            continue
        if abs(temperature) < 1000:
            temperature *= 1000
        thermal_zones.append({"type": zone_type, "temperature_millidegrees": temperature})
    if thermal_zones:
        sample["thermal_zones"] = thermal_zones
    meminfo = Path("/proc/meminfo")
    if meminfo.is_file():
        values: dict[str, int] = {}
        for line in meminfo.read_text().splitlines():
            key, _, rest = line.partition(":")
            if key in {"MemTotal", "MemAvailable"}:
                match = re.search(r"(\d+)", rest)
                if match:
                    values[key] = int(match.group(1)) * 1024
        sample["memory_bytes"] = values
    cpuinfo = Path("/proc/cpuinfo")
    if cpuinfo.is_file():
        lines = cpuinfo.read_text(errors="replace").splitlines()
        for preferred in ("model name", "hardware", "model", "processor"):
            match = next((line for line in lines if line.lower().startswith(preferred + "\t") or line.lower().startswith(preferred + " :")), None)
            if match:
                sample["cpu"] = match.split(":", 1)[-1].strip()
                break
    governor = Path("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor")
    if governor.is_file():
        sample["cpu_governor"] = governor.read_text().strip()
    return sample


def parse_metrics(output: str) -> dict[str, str]:
    values: dict[str, str] = {}
    for line in output.splitlines():
        for key, value in re.findall(r"([a-z][a-z0-9_]+)=([^ ]+)", line):
            values[key] = value
    return values


def init_database(path: Path) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with sqlite3.connect(path) as db:
        db.executescript(
            """
            PRAGMA journal_mode=WAL;
            PRAGMA foreign_keys=ON;
            CREATE TABLE IF NOT EXISTS benchmark_runs (
                id INTEGER PRIMARY KEY,
                created_at TEXT NOT NULL,
                workload TEXT NOT NULL,
                source_revision TEXT NOT NULL,
                source_sha256 TEXT NOT NULL,
                source_dirty INTEGER NOT NULL,
                binary_sha256 TEXT NOT NULL,
                device_json TEXT NOT NULL,
                trial_count INTEGER NOT NULL,
                status TEXT NOT NULL DEFAULT 'running',
                completed_at TEXT
            );
            CREATE TABLE IF NOT EXISTS benchmark_trials (
                run_id INTEGER NOT NULL REFERENCES benchmark_runs(id) ON DELETE CASCADE,
                trial_index INTEGER NOT NULL,
                started_at TEXT NOT NULL,
                duration_ns INTEGER NOT NULL,
                environment_json TEXT NOT NULL,
                metrics_json TEXT NOT NULL,
                raw_output TEXT NOT NULL,
                PRIMARY KEY (run_id, trial_index)
            );
            CREATE INDEX IF NOT EXISTS benchmark_runs_by_workload
                ON benchmark_runs(workload, created_at);
            """
        )


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--trials", type=int, default=5)
    parser.add_argument("--output", type=Path, default=ROOT / "target" / "benchmarks" / "gpu-tile-benchmark.json")
    parser.add_argument("--database", type=Path, default=ROOT / "target" / "benchmarks" / "gpu-tile-benchmark.sqlite3")
    args = parser.parse_args()
    if not 3 <= args.trials <= 25:
        parser.error("--trials must be between 3 and 25 for a meaningful matched comparison")

    run("cargo", "build", "--release", "-p", "hanacreate-renderer", "--example", "gpu_tile_bench", capture=False)
    binary_hash = sha256_file(BINARY)
    revision, source_hash, dirty = source_fingerprint()
    device = machine_sample()
    init_database(args.database)
    with sqlite3.connect(args.database) as db:
        cursor = db.execute(
            "INSERT INTO benchmark_runs(created_at, workload, source_revision, source_sha256, source_dirty, binary_sha256, device_json, trial_count, status) VALUES (?, ?, ?, ?, ?, ?, ?, 0, 'running')",
            (datetime.now(timezone.utc).isoformat(), WORKLOAD, revision, source_hash, int(dirty), binary_hash, json.dumps(device, sort_keys=True)),
        )
        run_id = cursor.lastrowid

    trials: list[dict[str, object]] = []
    for index in range(args.trials):
        if sha256_file(BINARY) != binary_hash:
            raise RuntimeError("benchmark binary changed during the trial series")
        started = datetime.now(timezone.utc).isoformat()
        environment = machine_sample()
        tick = time.monotonic_ns()
        output = run(str(BINARY))
        duration = time.monotonic_ns() - tick
        metrics = parse_metrics(output)
        trial = {
            "index": index + 1,
            "started_at": started,
            "duration_ns": duration,
            "binary_sha256": binary_hash,
            "source_revision": revision,
            "source_sha256": source_hash,
            "source_dirty": dirty,
            "environment": environment,
            "metrics": metrics,
            "raw_output": output,
        }
        trials.append(trial)
        with sqlite3.connect(args.database) as db:
            db.execute(
                "INSERT INTO benchmark_trials(run_id, trial_index, started_at, duration_ns, environment_json, metrics_json, raw_output) VALUES (?, ?, ?, ?, ?, ?, ?)",
                (run_id, index + 1, started, duration, json.dumps(environment, sort_keys=True), json.dumps(metrics, sort_keys=True), output),
            )
            db.execute("UPDATE benchmark_runs SET trial_count=? WHERE id=?", (index + 1, run_id))
        print(f"trial={index + 1}/{args.trials} duration_ms={duration / 1e6:.1f} cpu_busy={environment.get('cpu_busy_percent')} thermal={environment.get('thermal_zones')} {output.replace(chr(10), ' | ')}")

    metric_keys = sorted({key for trial in trials for key in trial["metrics"]})
    numeric_summary: dict[str, dict[str, float]] = {}
    for key in metric_keys:
        values = []
        for trial in trials:
            try:
                values.append(float(trial["metrics"][key]))
            except (ValueError, TypeError):
                continue
        if values and len(values) == len(trials):
            numeric_summary[key] = {
                "median": statistics.median(values),
                "min": min(values),
                "max": max(values),
            }

    created_at = datetime.now(timezone.utc).isoformat()
    artifact = {
        "schema_version": 2,
        "created_at": created_at,
        "workload": WORKLOAD,
        "device": device,
        "source_revision": revision,
        "source_sha256": source_hash,
        "source_dirty": dirty,
        "binary": str(BINARY.relative_to(ROOT)),
        "binary_sha256": binary_hash,
        "trials": trials,
        "summary": numeric_summary,
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(artifact, indent=2) + "\n")

    with sqlite3.connect(args.database) as db:
        db.execute("UPDATE benchmark_runs SET status='complete', completed_at=?, trial_count=? WHERE id=?", (created_at, len(trials), run_id))
    print(f"evidence={args.output.relative_to(ROOT)} database={args.database.relative_to(ROOT)} run_id={run_id}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
