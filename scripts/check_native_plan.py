"""Fail-closed structural validation for the native E2E work plan.

This validates *planning metadata*, not native-runtime correctness or remote CI.
It deliberately requires explicit independent evidence before a task is marked
verified, and checks that declared parallel tasks have no overlapping write scope.
"""
from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PLAN = ROOT / "planning/native_e2e_work_items.json"
STATUSES = {"planned", "in_progress", "implemented_local", "blocked", "verified"}
PHASES = {"G0", "G1", "G2", "G3", "G4", "G5"}
PRIORITIES = {"P0", "P1", "P2"}


class PlanError(ValueError):
    pass


def validate(document: dict, root: Path = ROOT) -> dict:
    if not isinstance(document, dict) or document.get("schema_version") != 1:
        raise PlanError("unsupported plan schema")
    items = document.get("work_items")
    if not isinstance(items, list) or not items:
        raise PlanError("work_items must be a nonempty array")
    index = {}
    required = ("id", "phase", "title", "lane", "priority", "depends_on", "write_scopes", "deliverables", "acceptance", "rollback", "status", "evidence")
    for item in items:
        if not isinstance(item, dict) or any(k not in item for k in required):
            raise PlanError("missing required work item fields")
        ident = item["id"]
        if not isinstance(ident, str) or not ident or ident in index:
            raise PlanError(f"duplicate/invalid work ID: {ident!r}")
        index[ident] = item
        if item["phase"] not in PHASES or item["priority"] not in PRIORITIES or item["status"] not in STATUSES:
            raise PlanError(f"invalid phase/priority/status for {ident}")
        if not all(isinstance(item[k], str) and item[k].strip() for k in ("title", "lane", "rollback")):
            raise PlanError(f"missing title/lane/rollback for {ident}")
        for field in ("depends_on", "write_scopes", "deliverables", "acceptance", "evidence"):
            value = item[field]
            if not isinstance(value, list) or any(not isinstance(x, str) or not x.strip() for x in value):
                raise PlanError(f"invalid {field} for {ident}")
            if len(set(value)) != len(value):
                raise PlanError(f"duplicate {field} for {ident}")
        if not item["write_scopes"] or not item["deliverables"] or not item["acceptance"]:
            raise PlanError(f"missing scope/deliverable/acceptance for {ident}")
        if item["status"] == "verified":
            if not item["evidence"]:
                raise PlanError(f"unproven task marked verified: {ident}")
            for evidence in item["evidence"]:
                # Evidence is a checked-in local receipt, not an arbitrary URL or
                # a missing reference to an earlier session's environment.
                path = (root / evidence).resolve()
                if not path.is_relative_to(root.resolve()) or not path.is_file():
                    raise PlanError(f"verified task has missing/outside evidence: {ident}: {evidence}")
        elif item["evidence"] and item["status"] == "planned":
            raise PlanError(f"planned task claims evidence: {ident}")
    for ident, item in index.items():
        for prerequisite in item["depends_on"]:
            if prerequisite not in index or prerequisite == ident:
                raise PlanError(f"unknown/self prerequisite: {ident} -> {prerequisite}")
    completed, visiting = set(), set()

    def walk(ident: str) -> None:
        if ident in visiting:
            raise PlanError(f"dependency cycle at {ident}")
        if ident in completed:
            return
        visiting.add(ident)
        for prerequisite in index[ident]["depends_on"]:
            walk(prerequisite)
        visiting.remove(ident)
        completed.add(ident)

    for ident in index:
        walk(ident)
    for ident, item in index.items():
        if item["status"] in ("in_progress", "verified"):
            for prerequisite in item["depends_on"]:
                if index[prerequisite]["status"] != "verified":
                    raise PlanError(f"task active/verified before prerequisite passed: {ident} -> {prerequisite}")
    pairs = document.get("parallel_pairs", [])
    if not isinstance(pairs, list):
        raise PlanError("parallel_pairs must be a list")
    seen_pairs = set()
    for pair in pairs:
        if not isinstance(pair, list) or len(pair) != 2 or not all(isinstance(x, str) for x in pair):
            raise PlanError("invalid parallel pair")
        a, b = pair
        if a not in index or b not in index or a == b:
            raise PlanError(f"unknown/self parallel pairing: {pair}")
        key = tuple(sorted(pair))
        if key in seen_pairs:
            raise PlanError(f"repeated parallel pair: {pair}")
        seen_pairs.add(key)
        if set(index[a]["write_scopes"]) & set(index[b]["write_scopes"]):
            raise PlanError(f"parallel write-scope conflict: {a} / {b}")
        # Dependence may also be transitive; concurrent tasks must be independent.
        def ancestors(ident: str) -> set[str]:
            found = set()
            stack = list(index[ident]["depends_on"])
            while stack:
                prev = stack.pop()
                if prev not in found:
                    found.add(prev)
                    stack.extend(index[prev]["depends_on"])
            return found
        if a in ancestors(b) or b in ancestors(a):
            raise PlanError(f"parallel tasks have dependency: {a} / {b}")
    return {"work_items": len(items), "phases": len({i['phase'] for i in items}),
            "verified": sum(i["status"] == "verified" for i in items),
            "implemented_local": sum(i["status"] == "implemented_local" for i in items),
            "parallel_pairs": len(pairs)}


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--plan", type=Path, default=PLAN)
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args(argv)
    try:
        summary = validate(json.loads(args.plan.read_text(encoding="utf-8")), root=args.root)
    except (PlanError, ValueError, OSError) as error:
        print(f"FAIL: native E2E work plan: {error}", file=sys.stderr)
        return 1
    print("PASS: native E2E work plan " + json.dumps(summary, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
