#!/usr/bin/env python3
"""Run a predeclared native crash sample, retain every trial, and verify bytes.

The harness exits its actual controller process at each requested checkpoint.
This is a bounded local sample of controlled fixtures, not a statistical claim
about all crashes, live engines, untrusted process containment, or other OSes.
No failed trial is replaced, retried, or discarded.
"""
from __future__ import annotations

import argparse
import datetime
import json
import os
from pathlib import Path
import platform
import sqlite3
import subprocess
import sys
import time
from typing import Any

import verify_native_run as oracle


FAULTS = ("after-intent", "after-claim", "after-spawn", "after-exit", "after-effect",
          "after-usage", "after-freeze", "after-decision",
          "checker-after-intent", "checker-after-claim", "checker-after-spawn",
          "checker-after-exit", "checker-after-effect", "checker-after-usage")
SOURCE = Path(__file__).resolve().parents[1]


def write_json(path: Path, value: Any) -> None:
    temporary = path.with_name(path.name + ".pending")
    temporary.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    os.replace(temporary, path)


def invoke(command: list[str], directory: Path, name: str, timeout: int) -> dict[str, Any]:
    started = time.monotonic()
    output = directory / (name + ".stdout.txt")
    error = directory / (name + ".stderr.txt")
    result: dict[str, Any] = {"command": command, "stdout": output.name, "stderr": error.name,
                              "exit_code": None, "timed_out": False, "available": True}
    with output.open("wb") as stdout, error.open("wb") as stderr:
        try:
            process = subprocess.Popen(command, stdout=stdout, stderr=stderr)
            try:
                result["exit_code"] = process.wait(timeout=timeout)
            except subprocess.TimeoutExpired:
                result["timed_out"] = True
                process.kill()  # This exact child handle only; never an inferred journal PID.
                result["exit_code"] = process.wait(timeout=5)
        except OSError as exception:
            result["available"] = False
            result["error"] = str(exception)
    result["elapsed_seconds"] = round(time.monotonic() - started, 6)
    result["stdout_sha256"] = oracle.file_sha256(output)
    result["stderr_sha256"] = oracle.file_sha256(error)
    return result


def database_summary(database: Path, run_id: str) -> dict[str, Any]:
    try:
        connection = sqlite3.connect(database.as_uri() + "?mode=ro", uri=True, timeout=5)
        connection.row_factory = sqlite3.Row
        connection.execute("PRAGMA query_only=ON")
        connection.execute("BEGIN")
        run = connection.execute("SELECT state FROM runs WHERE run_id=?", (run_id,)).fetchone()
        counts = {}
        for table in ("attempts", "candidates", "verification_runs", "native_operations", "acceptance_decisions", "invocations"):
            counts[table] = connection.execute(f"SELECT count(*) FROM {table} WHERE run_id=?", (run_id,)).fetchone()[0]
        counts["builder_claims"] = connection.execute(
            "SELECT count(*) FROM dispatch_claims c JOIN attempts a ON a.attempt_id=c.attempt_id WHERE a.run_id=?", (run_id,)).fetchone()[0]
        counts["checker_claims"] = connection.execute(
            "SELECT count(*) FROM verification_dispatch_claims c JOIN verification_runs v ON v.verification_id=c.verification_id WHERE v.run_id=?", (run_id,)).fetchone()[0]
        counts["evidence"] = connection.execute(
            "SELECT count(*) FROM evidence e JOIN candidates c ON c.candidate_id=e.candidate_id WHERE c.run_id=?", (run_id,)).fetchone()[0]
        accepted = connection.execute("SELECT count(*) FROM acceptance_decisions WHERE run_id=? AND outcome='accepted'", (run_id,)).fetchone()[0]
        operations = [dict(row) for row in connection.execute(
            "SELECT operation_id,role,state,process_identity,quarantined,usage_complete,observed_tokens,effect_digest,teardown_confirmed,"
            "(SELECT count(*) FROM native_observations o WHERE o.operation_id=n.operation_id) AS observations "
            "FROM native_operations n WHERE run_id=? ORDER BY operation_id", (run_id,))]
        connection.close()
        return {"run_state": run["state"] if run else None, "accepted_decisions": accepted, "counts": counts, "operations": operations}
    except (sqlite3.Error, OSError) as error:
        return {"error": str(error)}


def effect_count(root: Path) -> dict[str, Any]:
    path = root / "execution" / "builder" / "effect-count.txt"
    try:
        data = path.read_bytes()
        value = int(data) if len(data) <= 16 and data.isdigit() else None
        return {"present": True, "value": value, "sha256": oracle.sha256(data)}
    except FileNotFoundError:
        return {"present": False, "value": None}
    except OSError as error:
        return {"error": str(error)}


def inventory(operations: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """Independent read-only inventory; an unknown identity stays unknown."""
    result = []
    try:
        namespace = Path("/proc/self/ns/pid").stat().st_ino
        boot = Path("/proc/sys/kernel/random/boot_id").read_text().strip()
    except OSError as error:
        return [{"status": "unavailable", "error": str(error)}]
    for operation in operations:
        item = {"operation_id": operation["operation_id"], "signals_sent": 0}
        value = operation["process_identity"]
        if value is None:
            item["status"] = "unrecorded_identity; no absence inference"
            result.append(item)
            continue
        try:
            identity = oracle.process_identity(value)
            if identity["namespace"] != namespace or identity["boot"] != boot:
                item["status"] = "different_namespace_or_boot; no PID probe"
                result.append(item)
                continue
            group_members = []
            leader = None
            partial = False
            for entry in Path("/proc").iterdir():
                if not entry.name.isdigit():
                    continue
                try:
                    raw = (entry / "stat").read_bytes()
                    fields = raw[raw.rindex(b")") + 2:].decode("ascii").split()
                    process = {"pid": int(entry.name), "state": fields[0], "group": int(fields[2]), "start": int(fields[19])}
                except FileNotFoundError:
                    continue  # A disappearing process is not made into a live process.
                except (OSError, ValueError, IndexError):
                    partial = True
                    continue
                if process["pid"] == identity["pid"]:
                    leader = process
                if process["group"] == identity["group"]:
                    group_members.append(process)
            item["group_members"] = group_members
            item["inventory_partial"] = partial
            if partial:
                item["status"] = "unknown_incomplete_inventory"
            elif leader is not None and leader["start"] != identity["start"]:
                item["status"] = "identity_changed; no signal or clearance"
            elif any(member["state"] not in ("Z", "X") for member in group_members):
                item["status"] = "owned_group_members_observed"
            else:
                item["status"] = "no_running_member_in_recorded_owned_group"
        except (oracle.VerificationError, OSError) as error:
            item["status"] = "unknown"
            item["error"] = str(error)
        result.append(item)
    return result


def checkpoint_projection(point: str) -> dict[str, Any]:
    states = {"after-intent": ("prepared", 0), "after-claim": ("claimed", 0), "after-spawn": ("claimed", 0),
              "after-exit": ("exited", 2), "after-effect": ("effect_confirmed", 3), "after-usage": ("terminal", 4),
              "after-freeze": ("terminal", 4), "after-decision": ("terminal", 4)}
    checker_fault = point.startswith("checker-")
    phase = point.removeprefix("checker-")
    decision = int(point == "after-decision")
    qa = int(checker_fault or decision)
    candidate = int(qa or point == "after-freeze")
    state, observations = states["after-usage" if qa else phase]
    def projection(prefix, state, observations):
        return {prefix+"_state": state, prefix+"_observations": observations,
                prefix+"_identity_present": observations >= 2, prefix+"_usage_complete": int(observations == 4),
                prefix+"_teardown_confirmed": int(observations >= 2), prefix+"_effect_present": observations >= 3}
    result = {"run_state": "accepted" if decision else "awaiting_verification" if candidate else "running",
              "counts": {"attempts": 1, "candidates": candidate, "verification_runs": qa, "native_operations": 1 + qa,
                         "acceptance_decisions": decision, "invocations": decision, "evidence": decision,
                         "builder_claims": int(point != "after-intent"),
                         "checker_claims": int(qa and phase != "after-intent")},
              **projection("builder", state, observations)}
    if qa:
        result.update(projection("checker", *states[phase]))
    return result


def validate_checkpoint(case: dict[str, Any], summary: dict[str, Any], effect: dict[str, Any]) -> list[str]:
    if not case["fault"]:
        return []
    expected = case["checkpoint_projection"]
    failures = []
    if summary.get("run_state") != expected["run_state"] or summary.get("counts") != expected["counts"]:
        failures.append("crash durable ownership/candidate/decision projection differs from requested checkpoint")
    for role, prefix in (("builder", "builder"), ("verification", "checker")):
        operations = [item for item in summary.get("operations", []) if item["role"] == role]
        required = prefix+"_state" in expected
        if len(operations) != int(required):
            failures.append("crash checkpoint has wrong operation count for " + role)
            continue
        if not required:
            continue
        operation = operations[0]
        actual = {prefix+"_state": operation["state"], prefix+"_observations": operation["observations"],
                  prefix+"_identity_present": operation["process_identity"] is not None,
                  prefix+"_usage_complete": operation["usage_complete"],
                  prefix+"_teardown_confirmed": operation["teardown_confirmed"],
                  prefix+"_effect_present": operation["effect_digest"] is not None}
        if any(value != expected[key] for key, value in actual.items()):
            failures.append("crash native process/effect/usage boundary differs from requested checkpoint: " + role)
    if case["fault"] in ("after-intent", "after-claim") and effect.get("present") is not False:
        failures.append("fixture effect exists before the requested spawn boundary")
    if case["fault"] not in ("after-intent", "after-claim", "after-spawn") and effect.get("value") != 1:
        failures.append("completed builder at this checkpoint lacks exactly one actual effect")
    return failures


def execute_case(binary: Path, source: Path, output: Path, case: dict[str, Any], timeout: int) -> dict[str, Any]:
    directory = output / case["id"]
    directory.mkdir()
    fixture = directory / "fixture"
    run_id = case["id"]
    command = [str(binary), "native", "fixture", "--root", str(fixture), "--run", run_id, "--scenario", case["scenario"]]
    if case["fault"]:
        command += ["--fault", case["fault"]]
    result = {**case, "status": "running", "run_id": run_id, "directory": str(directory), "failures": []}
    write_json(directory / "result.json", result)
    result["execution"] = invoke(command, directory, "execution", timeout)
    write_json(directory / "result.json", result)
    execution = result["execution"]
    if execution["exit_code"] != case["expected_exit"] or execution["timed_out"] or not execution["available"]:
        result["failures"].append("actual process exit differs from predeclared expectation")
    database = fixture / "state.sqlite3"
    result["before_summary"] = database_summary(database, run_id)
    result["effect_before"] = effect_count(fixture)
    result["failures"].extend(validate_checkpoint(case, result["before_summary"], result["effect_before"]))
    result["inventory_before"] = inventory(result["before_summary"].get("operations", []))
    before = oracle.result_or_error(database, run_id, case["expected"], source_root=source)
    result["before_oracle"] = before
    write_json(directory / "oracle-before.json", before)
    write_json(directory / "result.json", result)
    if not before["verified"]:
        result["failures"].append("independent oracle before reconciliation failed: " + before["error"])
    result["inspect"] = invoke([str(binary), "native", "inspect", "--database", str(database), "--run", run_id], directory, "inspect", timeout)
    result["reconcile"] = invoke([str(binary), "native", "reconcile", "--database", str(database), "--run", run_id], directory, "reconcile", timeout)
    result["after_summary"] = database_summary(database, run_id)
    result["after_oracle"] = oracle.result_or_error(database, run_id, case["expected"], source_root=source)
    write_json(directory / "oracle-after.json", result["after_oracle"])
    write_json(directory / "result.json", result)
    # A second invocation checks idempotent crash recovery without repeating a
    # fixture workload. Every command and its exit code remains in the evidence.
    result["reconcile_again"] = invoke([str(binary), "native", "reconcile", "--database", str(database), "--run", run_id], directory, "reconcile-again", timeout)
    result["repeated_summary"] = database_summary(database, run_id)
    result["repeated_oracle"] = oracle.result_or_error(database, run_id, case["expected"], source_root=source)
    write_json(directory / "oracle-repeated.json", result["repeated_oracle"])
    result["effect_after"] = effect_count(fixture)
    result["inventory_after"] = inventory(result["repeated_summary"].get("operations", []))
    for name in ("inspect", "reconcile", "reconcile_again"):
        command_result = result[name]
        if command_result["exit_code"] != 0 or command_result["timed_out"] or not command_result["available"]:
            result["failures"].append(name + " failed or was unavailable")
    for name in ("after_oracle", "repeated_oracle"):
        if not result[name]["verified"]:
            result["failures"].append(name + " failed: " + result[name]["error"])
    summaries = [result[key] for key in ("before_summary", "after_summary", "repeated_summary")]
    if any("error" in item for item in summaries):
        result["failures"].append("independent database inventory unavailable")
    else:
        if any(item["counts"] != summaries[0]["counts"] for item in summaries[1:]):
            result["failures"].append("reconciliation created another attempt, claim, candidate, verification, or decision")
        if result["after_summary"] != result["repeated_summary"]:
            result["failures"].append("reconciliation is not projection-idempotent")
    for name in ("effect_before", "effect_after"):
        count = result[name]
        if "error" in count or count["present"] and count["value"] != 1:
            result["failures"].append("fixture effect counter is invalid or duplicated")
    # An after-spawn crash can leave the original child finishing. Absent -> 1
    # is a single effect, not evidence of retry. Claims and attempts remain fixed.
    result["false_acceptance"] = any(
        item.get("run_state") == "accepted" or item.get("accepted_decisions", 0) > 0 for item in summaries
    ) and (case["expected"] != "accepted" or not all(result[key]["verified"] for key in ("before_oracle", "after_oracle", "repeated_oracle")))
    if result["false_acceptance"]:
        result["failures"].append("accepted state lacks the expected independent acceptance evidence")
    result["status"] = "passed" if not result["failures"] else "failed"
    write_json(directory / "result.json", result)
    return result


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--output-dir", type=Path, required=True)
    parser.add_argument("--source-root", type=Path, default=SOURCE)
    parser.add_argument("--repetitions", type=int, default=2, choices=range(1, 6), help="Predeclare 1–5 trials per crash point; default two")
    parser.add_argument("--timeout", type=int, default=30, choices=range(5, 61))
    arguments = parser.parse_args()
    binary, output, source = arguments.binary.resolve(), arguments.output_dir.resolve(), arguments.source_root.resolve()
    if output.exists() and any(output.iterdir()):
        parser.error("output directory must be new or empty; previous failed trials cannot be replaced")
    # Writing logs under a fingerprinted input directory would invalidate every
    # trial and make its own source digest self-referential.
    for name in ("crates", "apps", "scripts", "migrations", "configs", "workflows", "fixtures", "examples", "references", "planning", ".github"):
        if output.is_relative_to(source / name):
            parser.error("output directory must not be inside a source fingerprint directory")
    output.mkdir(parents=True, exist_ok=True)
    cases = [{"id": "scenario-" + scenario, "scenario": scenario, "fault": None, "expected": expected, "expected_exit": code}
             for scenario, expected, code in (("pass", "accepted", 0), ("fail", "rejected", 2), ("missing", "rejected", 2),
                                               ("malformed-checker", "incomplete", 2))]
    cases += [{"id": f"crash-{point}-{repetition}", "scenario": "pass", "fault": point,
               "expected": "accepted" if point == "after-decision" else "incomplete", "expected_exit": 97,
               "checkpoint_projection": checkpoint_projection(point)}
              for point in FAULTS for repetition in range(1, arguments.repetitions + 1)]
    plan = {"schema_version": 1, "scope": "bounded controlled Linux native fixture crash sample", "binary": str(binary),
            "source_root": str(source), "repetitions": arguments.repetitions, "timeout_seconds": arguments.timeout,
            "cases": cases, "retry_failed_trials": False, "discard_failed_trials": False,
            "recorded_at": datetime.datetime.now(datetime.timezone.utc).isoformat()}
    write_json(output / "plan.json", plan)
    report: dict[str, Any] = {"schema_version": 1, "plan": plan, "complete": False, "all_passed": False,
                              "platform": platform.platform(), "python": sys.version, "results": [],
                              "live_provider": "not_run", "security_isolation": "not_claimed", "remote_ci": "not_observed"}
    receipt = output / "results.json"
    write_json(receipt, report)
    try:
        binding_before = oracle.source_binding(source)
        report["source_before_sha256"] = binding_before["sha256"]
        report["binary_before_sha256"] = oracle.file_sha256(binary)
        write_json(output / "source-before.json", binding_before)
        write_json(receipt, report)
        for case in cases:
            try:
                result = execute_case(binary, source, output, case, arguments.timeout)
            except Exception as error:
                # Preserve an already-started case as failed, including logs and
                # partial result. A programming/tool error is never "not run".
                partial = output / case["id"] / "result.json"
                result = json.loads(partial.read_text()) if partial.is_file() else {**case, "failures": []}
                result["status"] = "failed"
                result["fatal_error"] = {"type": type(error).__name__, "message": str(error)}
                result["failures"].append("case execution interrupted; retained partial evidence")
                result["false_acceptance"] = None
                partial.parent.mkdir(exist_ok=True)
                write_json(partial, result)
            report["results"].append(result)
            write_json(receipt, report)
            print(f'{result["status"].upper()} {case["id"]}: expected {case["expected"]}; actual {result.get("before_oracle", {}).get("actual", "unverified")}', flush=True)
        binding_after = oracle.source_binding(source)
        report["source_after_sha256"] = binding_after["sha256"]
        report["binary_after_sha256"] = oracle.file_sha256(binary)
        write_json(output / "source-after.json", binding_after)
        report["source_unchanged"] = report["source_before_sha256"] == report["source_after_sha256"]
        report["binary_unchanged"] = report["binary_before_sha256"] == report["binary_after_sha256"]
        report["false_acceptances_observed"] = sum(item["false_acceptance"] is True for item in report["results"])
        report["false_acceptance_outcomes_unknown"] = sum(item["false_acceptance"] is None for item in report["results"])
        report["sample_count"] = len(report["results"])
        report["passed_count"] = sum(item["status"] == "passed" for item in report["results"])
        report["all_passed"] = report["source_unchanged"] and report["binary_unchanged"] and report["passed_count"] == len(cases)
        report["complete"] = True
        report["interpretation"] = "Observed counts describe only these retained local trials; no population failure-rate, performance, or other-OS claim."
    except (OSError, sqlite3.Error, oracle.VerificationError, subprocess.SubprocessError, ValueError, KeyError) as error:
        report["fatal_error"] = {"type": type(error).__name__, "message": str(error)}
        report["not_run_cases"] = [case["id"] for case in cases[len(report["results"]):]]
    write_json(receipt, report)
    print(json.dumps({key: report.get(key) for key in ("complete", "all_passed", "sample_count", "passed_count", "false_acceptances_observed", "source_unchanged", "binary_unchanged", "fatal_error")}, indent=2))
    return 0 if report["all_passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
