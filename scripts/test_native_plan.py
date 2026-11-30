"""Fail-closed regression tests for native E2E planning metadata."""
import copy
import json
import tempfile
import unittest
from pathlib import Path

from check_native_plan import PLAN, PlanError, validate


class NativePlanTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.document = json.loads(PLAN.read_text(encoding="utf-8"))

    def mutate(self):
        return copy.deepcopy(self.document)

    def test_valid_candidate(self):
        result = validate(self.mutate())
        self.assertGreaterEqual(result["work_items"], 20)
        self.assertEqual(result["phases"], 6)

    def test_unknown_prerequisite_rejected(self):
        data = self.mutate()
        data["work_items"][-1]["depends_on"].append("G-ABSENT")
        with self.assertRaisesRegex(PlanError, "unknown/self prerequisite"):
            validate(data)

    def test_cycle_rejected(self):
        data = self.mutate()
        # G0-01 depends on Q-02; create a cycle back through Q-02.
        data["work_items"][1]["depends_on"].append("G0-01")
        with self.assertRaisesRegex(PlanError, "cycle"):
            validate(data)

    def test_parallel_write_conflict_rejected(self):
        data = self.mutate()
        data["work_items"][1]["write_scopes"].append("infra.ci")
        with self.assertRaisesRegex(PlanError, "parallel write-scope conflict"):
            validate(data)

    def test_parallel_transitive_dependency_rejected(self):
        data = self.mutate()
        data["parallel_pairs"].append(["G0-02", "G5-04"])
        with self.assertRaisesRegex(PlanError, "parallel tasks have dependency"):
            validate(data)

    def test_verified_without_receipt_rejected(self):
        data = self.mutate()
        data["work_items"][1]["status"] = "verified"
        data["work_items"][1]["evidence"] = []
        with self.assertRaisesRegex(PlanError, "unproven task marked verified"):
            validate(data)

    def test_verified_with_missing_or_outside_receipt_rejected(self):
        for reference in ("missing-proof.txt", "../outside-evidence.txt"):
            data = self.mutate()
            data["work_items"][1]["status"] = "verified"
            data["work_items"][1]["evidence"] = [reference]
            with self.assertRaisesRegex(PlanError, "missing/outside evidence"):
                validate(data)

    def test_active_without_verified_dependencies_rejected(self):
        data = self.mutate()
        next(item for item in data["work_items"] if item["id"] == "G0-02")["status"] = "in_progress"
        with self.assertRaisesRegex(PlanError, "before prerequisite passed"):
            validate(data)

    def test_duplicate_id_rejected(self):
        data = self.mutate()
        data["work_items"].append(copy.deepcopy(data["work_items"][0]))
        with self.assertRaisesRegex(PlanError, "duplicate/invalid work ID"):
            validate(data)

    def test_existing_local_receipt_accepted(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "receipt.txt").write_text("local gate observed\n", encoding="utf-8")
            data = self.mutate()
            data["work_items"][1]["status"] = "verified"
            data["work_items"][1]["evidence"] = ["receipt.txt"]
            # A verified prerequisite is not the same as certifying all native gates.
            self.assertEqual(validate(data, root)["verified"], 1)


if __name__ == "__main__":
    unittest.main(verbosity=2)
