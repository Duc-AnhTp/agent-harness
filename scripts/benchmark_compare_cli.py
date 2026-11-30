"""Compare compiled CLI auth/persistence workloads with paired, interleaved trials.

Every operation runs synthetic demo(pass), then reopens status in another Rust
process. Both versions use the same oracle and a fresh shared SQLite database
per trial. This measures the compiled synthetic path, not live agents, native
supervision, allocator behavior, or a production end-to-end workload.
"""
import argparse
import concurrent.futures
import contextlib
import datetime
import hashlib
import json
import math
import os
import platform
import sqlite3
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import ci


THRESHOLD_PERCENT = 3.0
METRICS = ("ops_sec", "p50_ms", "p95_ms", "p99_ms")
REOPEN_FIELDS = (
    "schema_version", "synthetic", "persistence", "database", "run_id", "status",
    "accepted", "revision", "events", "evidence", "decisions", "charged_tokens",
    "token_limit", "monetary_cost",
)


class BenchmarkError(RuntimeError):
    """A failed operation or unverifiable input invalidates the comparison."""


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def invoke(binary, args, phase):
    try:
        result = subprocess.run(
            [str(binary), *args], capture_output=True, text=True,
            encoding="utf-8", timeout=60, check=False,
        )
    except (OSError, subprocess.SubprocessError, UnicodeError) as error:
        raise BenchmarkError(f"{phase} could not complete: {type(error).__name__}") from error
    if result.returncode:
        # Native output is not copied into receipts; it can contain credentials.
        digest = hashlib.sha256(result.stderr.encode("utf-8")).hexdigest()
        raise BenchmarkError(f"{phase} exited {result.returncode}; stderr_sha256={digest}")
    try:
        value = json.loads(result.stdout)
    except (ValueError, TypeError) as error:
        raise BenchmarkError(f"{phase} returned invalid JSON") from error
    if not isinstance(value, dict):
        raise BenchmarkError(f"{phase} did not return an object")
    return value


def validate_accepted(value, database):
    if any(field not in value for field in REOPEN_FIELDS):
        raise BenchmarkError("CLI result is missing required fields")
    if (value["accepted"] is not True or value["status"] != "accepted"
            or value["synthetic"] is not True or value["persistence"] != "sqlite_wal"
            or value["database"] != str(database) or value["charged_tokens"] != 120
            or not isinstance(value["run_id"], str) or not value["run_id"]):
        raise BenchmarkError("acceptance, scope, or accounting mismatch")
    for field in ("schema_version", "revision", "events", "evidence", "decisions", "charged_tokens", "token_limit"):
        if type(value[field]) is not int or value[field] <= 0:
            raise BenchmarkError(f"invalid positive counter: {field}")
    if value["token_limit"] < value["charged_tokens"] or value["monetary_cost"] is not None:
        raise BenchmarkError("unexpected budget or monetary observation")


def accepted(binary, database):
    started = time.perf_counter_ns()
    result = invoke(binary, ["demo", "--scenario", "pass", "--database", str(database)], "demo")
    validate_accepted(result, database)
    demo_finished = time.perf_counter_ns()
    restored = invoke(binary, ["status", "--database", str(database), "--run", result["run_id"]], "status")
    validate_accepted(restored, database)
    if any(result[field] != restored[field] for field in REOPEN_FIELDS):
        raise BenchmarkError("reopen mismatch")
    finished = time.perf_counter_ns()
    return {
        "run_id": result["run_id"],
        "latency_ms": (finished - started) / 1e6,
        "demo_ms": (demo_finished - started) / 1e6,
        "reopen_ms": (finished - demo_finished) / 1e6,
    }


def percentile(values, fraction):
    if not values:
        raise BenchmarkError("empty latency sample")
    return sorted(values)[max(0, math.ceil(fraction * len(values)) - 1)]


def child_resources():
    try:
        import resource
    except ImportError:
        return None
    value = resource.getrusage(resource.RUSAGE_CHILDREN)
    return {
        "user_seconds": value.ru_utime,
        "system_seconds": value.ru_stime,
        "peak_child_rss_bytes": int(value.ru_maxrss if sys.platform == "darwin" else value.ru_maxrss * 1024),
    }


def run_trial(binary, workers, operations):
    with tempfile.TemporaryDirectory(prefix="harness-cli-benchmark-") as directory:
        database = Path(directory) / "bench.sqlite3"
        warmup = accepted(binary, database)
        before = child_resources()
        started = time.perf_counter()
        pool = concurrent.futures.ThreadPoolExecutor(max_workers=workers)
        try:
            futures = [pool.submit(accepted, binary, database) for _ in range(operations)]
            samples = [future.result() for future in concurrent.futures.as_completed(futures)]
        finally:
            # A failed subprocess must not cause every queued operation to run.
            # In-flight subprocesses retain their individual timeout and are reaped.
            pool.shutdown(wait=True, cancel_futures=True)
        elapsed = time.perf_counter() - started
        resources = child_resources()
        if resources is not None:
            for field in ("user_seconds", "system_seconds"):
                resources[field] -= before[field]
        if len({row["run_id"] for row in [warmup, *samples]}) != operations + 1:
            raise BenchmarkError("duplicate run identity")
        with contextlib.closing(sqlite3.connect(database.as_uri() + "?mode=ro", uri=True)) as connection:
            count = connection.execute("SELECT COUNT(*) FROM runs WHERE state='accepted'").fetchone()[0]
            charged = connection.execute("SELECT SUM(charged) FROM run_charged_tokens").fetchone()[0]
            integrity = connection.execute("PRAGMA integrity_check").fetchall()
            foreign_keys = connection.execute("PRAGMA foreign_key_check").fetchall()
            if (count != operations + 1 or charged != 120 * (operations + 1)
                    or integrity != [("ok",)] or foreign_keys):
                raise BenchmarkError("durable database postcondition failed")
        latencies = [row["latency_ms"] for row in samples]
        return {
            "workers": workers, "operations": operations, "seconds": elapsed,
            "ops_sec": operations / elapsed,
            **{f"p{int(fraction * 100)}_ms": percentile(latencies, fraction) for fraction in (.5, .95, .99)},
            "samples": samples, "resources": resources,
            "postconditions": "accepted/accounting/reopen/identity/integrity/foreign_keys passed",
        }


def execute_trial(binary, workers, operations):
    # A fresh measurement worker prevents a previous trial's maximum RSS from
    # leaking into this trial. Only its Rust child resources are reported.
    result = subprocess.run(
        [sys.executable, str(Path(__file__).resolve()), "_trial", str(binary), str(workers), str(operations)],
        capture_output=True, text=True, encoding="utf-8", timeout=max(120, operations * 125),
    )
    if result.returncode:
        raise BenchmarkError(f"trial failed (exit {result.returncode}): {result.stderr.strip()[:1000]}")
    try:
        row = json.loads(result.stdout)
    except ValueError as error:
        raise BenchmarkError("trial returned invalid JSON") from error
    if len(row["samples"]) != operations:
        raise BenchmarkError("trial omitted operations")
    return row


def source_identity(root):
    root = root.resolve()
    if not (root / "Cargo.toml").is_file() or not (root / "Cargo.lock").is_file():
        raise BenchmarkError("source root requires Cargo.toml and Cargo.lock")
    files = {p for p in root.glob("Cargo.*") if p.is_file()}
    # Embedded build inputs are not necessarily Rust/TOML/SQL (guardian.py,
    # include_bytes fixtures). Bind the whole reviewed build-input directories.
    for name in ("crates", "apps", "migrations", ".cargo", "fixtures"):
        files.update(p for p in (root / name).rglob("*")
                     if p.is_file() and "__pycache__" not in p.parts
                     and "target" not in p.relative_to(root).parts and p.suffix != ".pyc")
    files.update(p for p in root.glob("rust-toolchain*") if p.is_file())
    if (root / "build.rs").is_file():
        files.add(root / "build.rs")
    records = {p.relative_to(root).as_posix(): sha(p) for p in sorted(files)}
    digest = hashlib.sha256(json.dumps(records, sort_keys=True, separators=(",", ":")).encode()).hexdigest()
    return {"root": str(root), "build_inputs_sha256": digest, "files": records,
            "verification_source_sha256": ci.source_binding(root)["sha256"]}



def identity(binary, root):
    binary = binary.resolve()
    if not binary.is_file() or not os.access(binary, os.X_OK):
        raise BenchmarkError(f"compiled executable unavailable: {binary}")
    return {"binary": str(binary), "binary_sha256": sha(binary), "source": source_identity(root)}


def summarize(rows):
    samples = [sample["latency_ms"] for row in rows for sample in row["samples"]]
    summary = {
        "ops_sec": statistics.median(row["ops_sec"] for row in rows),
        **{f"p{int(fraction * 100)}_ms": percentile(samples, fraction) for fraction in (.5, .95, .99)},
        "sample_count": len(samples),
        "trial_p99_min_ms": min(row["p99_ms"] for row in rows),
        "trial_p99_max_ms": max(row["p99_ms"] for row in rows),
    }
    peaks = []
    for row in rows:
        resources = row["resources"]
        if resources is None:
            continue  # Explicitly unavailable; the critical gate will block.
        if not isinstance(resources, dict):
            raise BenchmarkError("invalid trial resource observation")
        peak = resources.get("peak_child_rss_bytes")
        if type(peak) is not int or peak <= 0:
            raise BenchmarkError("invalid trial RSS observation")
        peaks.append(peak)
    summary["median_peak_child_rss_bytes"] = statistics.median(peaks) if len(peaks) == len(rows) else None
    return summary


def positive(value):
    return type(value) in (int, float) and math.isfinite(value) and value > 0


def compare(before, after):
    metrics = list(METRICS)
    if not all(positive(item.get(name)) for item in (before, after) for name in metrics):
        raise BenchmarkError("critical latency/throughput metric missing or invalid")
    rss = "median_peak_child_rss_bytes"
    missing = []
    if all(positive(item.get(rss)) for item in (before, after)):
        metrics.append(rss)
    else:
        missing.append(rss)
    deltas = {name: 100 * (after[name] / before[name] - 1) for name in metrics}
    failures = [name for name, value in deltas.items()
                if (value < -THRESHOLD_PERCENT - 1e-9 if name == "ops_sec" else value > THRESHOLD_PERCENT + 1e-9)]
    return {"delta_percent": deltas, "over_threshold": failures, "missing_metrics": missing,
            "measured_metrics_passed": not failures, "critical_metrics_passed": not failures and not missing}


def verify_report(report, root):
    """Recompute the scoped compiled-path gate from retained trials, not its PASS flag.

    This binds current build inputs and benchmark harness; matching binary build
    provenance, comparator selection and statistical adequacy remain review tasks.
    """
    def require(condition, message):
        if not condition:
            raise BenchmarkError(message)

    try:
        require(report.get("schema_version") == 1 and report.get("complete") is True,
                "benchmark incomplete")
        require(report.get("build_profile_declared") == "release" and
                report.get("threshold_percent") == THRESHOLD_PERCENT, "benchmark policy differs")
        require(report.get("harness_sha256") == sha(Path(__file__)), "benchmark harness differs")
        require(isinstance(report.get("baseline_note"), str) and report["baseline_note"].strip(),
                "baseline provenance absent")
        current = source_identity(root)
        inputs = report["inputs"]
        for label in ("baseline", "candidate"):
            identity = inputs[label]
            binary_sha = identity["binary_sha256"]
            require(isinstance(binary_sha, str) and len(binary_sha) == 64 and
                    all(c in "0123456789abcdef" for c in binary_sha), "invalid benchmark binary identity")
            source = identity["source"]
            records = source["files"]
            require(isinstance(records, dict) and records, "benchmark source inventory absent")
            require(hashlib.sha256(json.dumps(records, sort_keys=True, separators=(",", ":")).encode()).hexdigest()
                    == source["build_inputs_sha256"], "benchmark source inventory differs")
        require(inputs["candidate"]["source"]["files"] == current["files"] and
                inputs["candidate"]["source"]["verification_source_sha256"] == current["verification_source_sha256"],
                "benchmark candidate source is stale")
        count, operations = report["trials_per_version_per_worker"], report["operations_per_trial"]
        require(type(count) is int and count >= 6 and count % 2 == 0 and type(operations) is int and operations >= 200,
                "benchmark workload below required sample count or unbalanced")
        expected_order = [{"workers": workers, "pair": index + 1, "label": label}
                          for workers in (1, 4) for index in range(count)
                          for label in (("baseline", "candidate") if index % 2 == 0 else ("candidate", "baseline"))]
        require(report["order"] == expected_order, "benchmark AB/BA order differs")
        comparisons = {}
        for workers in (1, 4):
            rows = report["trials"][str(workers)]
            require(set(rows) == {"baseline", "candidate"}, "benchmark trial roles differ")
            for trials in rows.values():
                require(len(trials) == count, "benchmark trial count differs")
                for trial in trials:
                    samples = trial["samples"]
                    require(trial["workers"] == workers and trial["operations"] == operations and len(samples) == operations,
                            "benchmark trial workload differs")
                    require(trial["postconditions"] == "accepted/accounting/reopen/identity/integrity/foreign_keys passed",
                            "benchmark trial lacks correctness oracle")
                    require(positive(trial["seconds"]) and positive(trial["ops_sec"]) and
                            math.isclose(trial["ops_sec"], operations / trial["seconds"], rel_tol=1e-9),
                            "benchmark trial throughput differs")
                    require(all(isinstance(sample["run_id"], str) and sample["run_id"] and
                                all(positive(sample[field]) for field in ("latency_ms", "demo_ms", "reopen_ms")) and
                                math.isclose(sample["latency_ms"], sample["demo_ms"] + sample["reopen_ms"], rel_tol=1e-9, abs_tol=1e-9)
                                for sample in samples), "benchmark sample missing or invalid")
                    require(len({sample["run_id"] for sample in samples}) == operations, "benchmark duplicate run identity")
                    latencies = [sample["latency_ms"] for sample in samples]
                    require(all(trial[f"p{int(fraction * 100)}_ms"] == percentile(latencies, fraction)
                                for fraction in (.5, .95, .99)), "benchmark percentile differs")
            summaries = {label: summarize(trials) for label, trials in rows.items()}
            comparisons[str(workers)] = compare(summaries["baseline"], summaries["candidate"])
            require(report["summaries"][str(workers)] == summaries and
                    report["comparisons"][str(workers)] == comparisons[str(workers)], "benchmark summary differs from raw trials")
        passed = all(item["critical_metrics_passed"] for item in comparisons.values())
        require(report["measured_zero_regression_passed"] is passed, "benchmark pass flag contradicts trials")
        return {"status": "passed" if passed else "failed", "comparisons": comparisons,
                "scope": "compiled synthetic CLI only; build provenance and full native gate remain external"}
    except (BenchmarkError, OSError, ValueError, TypeError, KeyError, AttributeError, OverflowError) as error:
        return {"status": "unverified", "reason": str(error)}


def write_report(path, report):
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_name(path.name + ".pending")
    temporary.write_text(json.dumps(report, indent=2, allow_nan=False) + "\n", encoding="utf-8")
    temporary.replace(path)


def options(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for label in ("baseline", "candidate"):
        parser.add_argument(f"--{label}-binary", type=Path, required=True)
        parser.add_argument(f"--{label}-root", type=Path, required=True)
    parser.add_argument("--baseline-note", required=True, help="Exact provenance; disclose build-only or behavioral repairs")
    parser.add_argument("--build-profile", choices=("release", "debug"), default="release")
    parser.add_argument("--operations", type=int, default=200)
    parser.add_argument("--trials", type=int, default=6)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args(argv)
    if args.operations < 200 or args.trials < 6 or args.trials % 2:
        parser.error("at least 200 operations and an even number of trials >=6 required for balanced AB/BA ordering")
    if not args.baseline_note.strip():
        parser.error("baseline-note must explain the comparator provenance")
    if args.output.resolve() in (args.baseline_binary.resolve(), args.candidate_binary.resolve()):
        parser.error("output must not overwrite a binary")
    return args


def main(argv=None):
    args = options(argv)
    binaries = {label: getattr(args, f"{label}_binary").resolve() for label in ("baseline", "candidate")}
    roots = {label: getattr(args, f"{label}_root") for label in binaries}
    report = {
        "schema_version": 1, "complete": False,
        "recorded_at": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "scope": "compiled Rust CLI auth/persistence + synthetic execution/checker + separate reopen; no live/native production workload",
        "baseline_note": args.baseline_note, "build_profile_declared": args.build_profile,
        "build_attestation": "source and binary identified; matching compiler invocation must be verified against build receipt separately",
        "environment": {"platform": platform.platform(), "python": platform.python_version(), "python_sqlite": sqlite3.sqlite_version,
                        "cpu_count": os.cpu_count(), "temp_parent": tempfile.gettempdir()},
        "operations_per_trial": args.operations, "trials_per_version_per_worker": args.trials,
        "threshold_percent": THRESHOLD_PERCENT, "order": [], "trials": {"1": {"baseline": [], "candidate": []}, "4": {"baseline": [], "candidate": []}},
        "summaries": {}, "comparisons": {}, "measured_zero_regression_passed": False,
        "production_full_path_gate": "not_run", "rust_allocator_footprint": "not_measured",
        "resource_scope": "fresh Python worker per trial; child CPU excludes warmup; RSS is max individual child high-water mark including warmup, not concurrent aggregate or allocator bytes",
        "statistics": "median trial throughput; nearest-rank percentiles pooled over all latency samples; raw samples retained; no confidence or causal optimization claim",
    }
    try:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        with args.output.open("x", encoding="utf-8") as initial:
            initial.write(json.dumps(report, indent=2, allow_nan=False) + "\n")
    except OSError as error:
        print(f"Benchmark output must be new: {error}", file=sys.stderr)
        return 2
    try:
        report["inputs"] = {label: identity(binaries[label], roots[label]) for label in binaries}
        report["harness_sha256"] = sha(Path(__file__).resolve())
        for workers in (1, 4):
            rows = report["trials"][str(workers)]
            for number in range(args.trials):
                order = ("baseline", "candidate") if number % 2 == 0 else ("candidate", "baseline")
                for label in order:
                    row = execute_trial(binaries[label], workers, args.operations)
                    rows[label].append(row)
                    report["order"].append({"workers": workers, "pair": number + 1, "label": label})
                    write_report(args.output, report)
                    print(f"{workers}W pair {number + 1} {label}: {row['ops_sec']:.2f} ops/s", flush=True)
            summaries = {label: summarize(rows[label]) for label in rows}
            report["summaries"][str(workers)] = summaries
            report["comparisons"][str(workers)] = compare(summaries["baseline"], summaries["candidate"])
        if any(identity(binaries[label], roots[label]) != report["inputs"][label] for label in binaries):
            raise BenchmarkError("binary/source changed during measurement")
        if sha(Path(__file__).resolve()) != report["harness_sha256"]:
            raise BenchmarkError("benchmark harness changed during measurement")
        report["complete"] = True
        report["measured_zero_regression_passed"] = all(value["critical_metrics_passed"] for value in report["comparisons"].values())
    except (BenchmarkError, OSError, subprocess.SubprocessError, ValueError, KeyError, TypeError) as error:
        report["failure"] = str(error)
        write_report(args.output, report)
        print(f"Benchmark invalid: {error}", file=sys.stderr)
        return 2
    report["completed_at"] = datetime.datetime.now(datetime.timezone.utc).isoformat()
    write_report(args.output, report)
    print(json.dumps({"summaries": report["summaries"], "comparisons": report["comparisons"],
                      "measured_zero_regression_passed": report["measured_zero_regression_passed"]}, indent=2))
    return 0 if report["measured_zero_regression_passed"] else 1


if __name__ == "__main__":
    if len(sys.argv) == 5 and sys.argv[1] == "_trial":
        try:
            print(json.dumps(run_trial(Path(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4])), allow_nan=False))
        except (BenchmarkError, OSError, ValueError, sqlite3.Error) as failure:
            print(str(failure), file=sys.stderr)
            raise SystemExit(2) from failure
    else:
        raise SystemExit(main())
