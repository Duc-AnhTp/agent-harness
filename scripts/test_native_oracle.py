#!/usr/bin/env python3
"""Corrupt actual native runs and require the independent oracle to reject them.

Uses a supplied, already-built harness binary. No cargo invocation, substituted
mock, synthetic SQL success fixture, or silent skip is used when it is absent.
All database mutations target isolated backup copies, with triggers deliberately
removed: the oracle must establish the invariant itself.
"""
from __future__ import annotations

import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import unittest

import verify_native_run as oracle
import run_native_fault_matrix as fault_matrix


BINARY: Path | None = None
OUTPUT: Path | None = None
SOURCE = Path(__file__).resolve().parents[1]


class NativeOracleTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if BINARY is None or not BINARY.is_file():
            raise RuntimeError("Native binary unavailable; build harness and pass --binary. This is not a passing gate.")
        cls.temporary = tempfile.TemporaryDirectory(prefix="harness-native-oracle-") if OUTPUT is None else None
        cls.root = Path(cls.temporary.name) if cls.temporary else OUTPUT
        cls.root.mkdir(parents=True, exist_ok=True)
        cls.binary_before = oracle.file_sha256(BINARY)
        cls.fixtures = {}
        for scenario, expectation, expected_code in [("pass", "accepted", 0), ("fail", "rejected", 2),
                                                      ("missing", "rejected", 2), ("malformed-checker", "incomplete", 2)]:
            run_id = "oracle-" + scenario
            root = cls.root / ("original-" + scenario)
            command = [str(BINARY), "native", "fixture", "--root", str(root), "--run", run_id, "--scenario", scenario]
            completed = subprocess.run(command, capture_output=True, timeout=30, check=False)
            (cls.root / (scenario + ".stdout.txt")).write_bytes(completed.stdout)
            (cls.root / (scenario + ".stderr.txt")).write_bytes(completed.stderr)
            if completed.returncode != expected_code:
                raise RuntimeError(f"native {scenario} exit {completed.returncode}, expected {expected_code}; logs in {cls.root}")
            cls.fixtures[scenario] = (root, run_id, expectation)
        if oracle.file_sha256(BINARY) != cls.binary_before:
            raise RuntimeError("Native binary changed during oracle fixture creation")

    @classmethod
    def tearDownClass(cls):
        if cls.temporary:
            cls.temporary.cleanup()

    def copied_pass(self, scenario="pass"):
        original, run_id, _ = self.fixtures[scenario]
        root = self.root / self._testMethodName
        root.mkdir()
        source = sqlite3.connect((original / "state.sqlite3").as_uri() + "?mode=ro", uri=True)
        destination = sqlite3.connect(root / "state.sqlite3")
        source.backup(destination)
        source.close()
        # Disabling guards here is intentional fault injection on our own copy;
        # read-only verification must still reject a self-inconsistent journal.
        destination.execute("PRAGMA foreign_keys=OFF")
        names = destination.execute("SELECT name FROM sqlite_master WHERE type='trigger'").fetchall()
        for (name,) in names:
            destination.execute('DROP TRIGGER "' + name.replace('"', '""') + '"')
        destination.commit()
        candidate = root / "candidate"
        shutil.copytree(original / "execution" / "candidate", candidate)
        return root, run_id, candidate, destination

    def reject(self, root, run_id, candidate, connection, contains, expected="accepted"):
        connection.commit()
        connection.close()
        report = oracle.result_or_error(root / "state.sqlite3", run_id, expected, candidate)
        (root / "oracle.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        self.assertFalse(report["verified"], report)
        self.assertIn(contains, report["error"], report)

    def test_real_pass_fail_missing_and_malformed_classified_independently(self):
        for scenario, (root, run_id, expected) in self.fixtures.items():
            with self.subTest(scenario=scenario):
                result = oracle.verify(root / "state.sqlite3", run_id, expected, source_root=SOURCE)
                self.assertEqual(result["actual"], expected)
                if expected != "incomplete":
                    self.assertEqual(len(result["operations"]), 2)
                    self.assertEqual(result["accounting"]["charged_tokens"], 0)

    def test_relocated_unchanged_backup_remains_verifiable(self):
        root, run_id, candidate, connection = self.copied_pass()
        connection.close()
        self.assertTrue(oracle.verify(root / "state.sqlite3", run_id, "accepted", candidate)["verified"])

    def test_changed_candidate_bytes_rejected(self):
        root, run_id, candidate, connection = self.copied_pass()
        value = candidate / "value.txt"
        value.chmod(0o600)
        value.write_bytes(b"41\n")
        self.reject(root, run_id, candidate, connection, "actual candidate bytes")

    def test_candidate_symlink_rejected(self):
        root, run_id, candidate, connection = self.copied_pass()
        candidate.chmod(0o700)
        value = candidate / "value.txt"
        value.unlink()
        value.symlink_to(self.fixtures["pass"][0] / "execution" / "candidate" / "value.txt")
        self.reject(root, run_id, candidate, connection, "symlink, hardlink, or special file")

    def test_checker_artifact_corruption_rejected(self):
        root, run_id, candidate, connection = self.copied_pass()
        connection.execute("UPDATE artifacts SET content=?,byte_count=2 WHERE artifact_digest=(SELECT artifact_digest FROM evidence)", (b"{}",))
        self.reject(root, run_id, candidate, connection, "checker artifact byte count or digest")

    def test_process_receipt_preimage_corruption_rejected(self):
        root, run_id, candidate, connection = self.copied_pass()
        receipt = connection.execute("SELECT json_extract(payload_json,'$.receipt_digest') FROM native_observations WHERE kind='exited' LIMIT 1").fetchone()[0]
        connection.execute("UPDATE artifacts SET content=?,byte_count=2 WHERE artifact_digest=?", (b"{}", receipt))
        self.reject(root, run_id, candidate, connection, "native process receipt artifact hash or length")

    def test_missing_terminal_checker_rejected(self):
        root, run_id, candidate, connection = self.copied_pass()
        connection.execute("UPDATE native_operations SET state='exited' WHERE role='verification'")
        self.reject(root, run_id, candidate, connection, "native state or quarantine projection differs")

    def test_observation_event_state_corruption_rejected(self):
        root, run_id, candidate, connection = self.copied_pass()
        connection.execute("UPDATE events SET payload_json=json_set(payload_json,'$.state','exited') WHERE event_type='native_observed' AND json_extract(payload_json,'$.kind')='running'")
        self.reject(root, run_id, candidate, connection, "native observation event state differs")

    def test_non_object_event_returns_structured_rejection(self):
        root, run_id, candidate, connection = self.copied_pass()
        connection.execute("UPDATE events SET payload_json='[]' WHERE event_type='native_observed' AND json_extract(payload_json,'$.kind')='running'")
        self.reject(root, run_id, candidate, connection, "durable event payload must be an object")

    def test_missing_independent_checker_claim_rejected(self):
        root, run_id, candidate, connection = self.copied_pass()
        connection.execute("DELETE FROM verification_dispatch_claims")
        self.reject(root, run_id, candidate, connection, "one-time claim projection")

    def test_unknown_usage_cannot_remain_settled_zero(self):
        root, run_id, candidate, connection = self.copied_pass()
        connection.execute("UPDATE native_operations SET usage_complete=0 WHERE role='verification'")
        self.reject(root, run_id, candidate, connection, "unknown usage was converted to zero or lost")

    def test_invented_coverage_rejected(self):
        root, run_id, candidate, connection = self.copied_pass()
        forged = '["value.txt","never-observed.txt"]'
        connection.execute("UPDATE invocations SET coverage_json=?", (forged,))
        connection.execute("UPDATE verification_observations SET coverage_json=?", (forged,))
        self.reject(root, run_id, candidate, connection, "exact coverage differs")

    def test_native_effect_digest_tampering_rejected(self):
        root, run_id, candidate, connection = self.copied_pass()
        operation = connection.execute("SELECT operation_id FROM native_operations WHERE role='verification'").fetchone()[0]
        connection.execute("UPDATE native_operations SET effect_digest=? WHERE operation_id=?", ("a" * 64, operation))
        connection.execute("UPDATE native_observations SET payload_json=json_set(payload_json,'$.effect_digest',?) WHERE operation_id=? AND kind='effect'",
                           ("a" * 64, operation))
        self.reject(root, run_id, candidate, connection, "verification effect digest differs")

    def test_manifest_hash_tampering_rejected(self):
        root, run_id, candidate, connection = self.copied_pass()
        connection.execute("UPDATE candidates SET manifest_json=json_set(manifest_json,'$.base.commit',?)", ("0" * 40,))
        self.reject(root, run_id, candidate, connection, "manifest digest differs")

    def test_decision_cannot_use_wrong_verifier_execution(self):
        root, run_id, candidate, connection = self.copied_pass()
        connection.execute("UPDATE verification_runs SET verifier_execution_id=(SELECT attempt_id FROM attempts)")
        self.reject(root, run_id, candidate, connection, "builder cannot own its independent verification")

    def test_budget_projection_is_not_trusted(self):
        root, run_id, candidate, connection = self.copied_pass()
        connection.execute("DROP VIEW run_charged_tokens")
        connection.execute("CREATE VIEW run_charged_tokens AS SELECT run_id, 9 AS charged FROM runs")
        self.reject(root, run_id, candidate, connection, "budget projection differs from independent arithmetic")

    def test_schema_user_version_must_match_migration_history(self):
        root, run_id, candidate, connection = self.copied_pass()
        connection.execute("PRAGMA user_version=99")
        self.reject(root, run_id, candidate, connection, "SQLite user_version differs")

    def test_builder_reservation_cannot_shrink_behind_settled_zero(self):
        root, run_id, candidate, connection = self.copied_pass()
        connection.execute("UPDATE budget_reservations SET reserved_tokens=1")
        self.reject(root, run_id, candidate, connection, "native fixture reservation differs")

    def test_incomplete_qa_reservation_cannot_undercharge_its_event(self):
        root, run_id, candidate, connection = self.copied_pass("malformed-checker")
        connection.execute("UPDATE verification_runs SET reserved_tokens=1")
        self.reject(root, run_id, candidate, connection, "native fixture reservation differs", expected="incomplete")

    def test_mutually_consistent_qa_claim_revision_can_still_be_stale(self):
        root, run_id, candidate, connection = self.copied_pass()
        connection.execute("UPDATE native_operations SET revision=1 WHERE role='verification'")
        connection.execute("UPDATE verification_dispatch_claims SET run_revision=1")
        connection.execute("UPDATE events SET payload_json=json_set(payload_json,'$.revision',1) WHERE event_type='native_claimed' AND json_extract(payload_json,'$.operation_id') LIKE '%:native-checker'")
        self.reject(root, run_id, candidate, connection, "native ownership revision differs from reconstructed current phase")

    def test_frozen_candidate_requires_builder_budget_settlement(self):
        root, run_id, candidate, connection = self.copied_pass()
        connection.execute("UPDATE budget_reservations SET state='held'")
        self.reject(root, run_id, candidate, connection, "builder budget state differs from frozen candidate phase")

    def test_committed_decision_requires_qa_budget_settlement(self):
        root, run_id, candidate, connection = self.copied_pass()
        connection.execute("UPDATE verification_runs SET budget_state='unknown'")
        self.reject(root, run_id, candidate, connection, "verification budget state differs from atomic decision phase")

    def test_accepted_candidate_cannot_keep_running_step(self):
        root, run_id, candidate, connection = self.copied_pass()
        connection.execute("UPDATE step_executions SET state='running'")
        self.reject(root, run_id, candidate, connection, "step state differs from atomic freeze or decision phase")

    def test_self_consistent_foreign_owner_policy_is_not_local_authority(self):
        root, run_id, candidate, connection = self.copied_pass()
        old_hash, document = connection.execute("SELECT policy_digest,document_json FROM policies").fetchone()
        new_hash = oracle.sha256(document.replace("local-owner", "pretend-owner").encode())
        tables = connection.execute("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'").fetchall()
        for (table,) in tables:
            quoted_table = '"' + table.replace('"', '""') + '"'
            for column in connection.execute("PRAGMA table_info(" + quoted_table + ")").fetchall():
                if column[2] != "TEXT":
                    continue
                quoted_column = '"' + column[1].replace('"', '""') + '"'
                connection.execute(f"UPDATE {quoted_table} SET {quoted_column}=replace(replace({quoted_column},?,?),?,?) WHERE typeof({quoted_column})='text'",
                                   (old_hash, new_hash, "local-owner", "pretend-owner"))
        self.reject(root, run_id, candidate, connection, "fixture policy owner")

    def test_wrong_expected_mode_is_failure(self):
        root, run_id, _ = self.fixtures["pass"]
        with self.assertRaisesRegex(oracle.VerificationError, "expected incomplete, independently observed accepted"):
            oracle.verify(root / "state.sqlite3", run_id, "incomplete")

    def test_completed_run_cannot_masquerade_as_earlier_crash_boundary(self):
        root, run_id, _ = self.fixtures["pass"]
        summary = fault_matrix.database_summary(root / "state.sqlite3", run_id)
        effect = fault_matrix.effect_count(root)
        expected_end = {"fault": "after-decision", "checkpoint_projection": fault_matrix.checkpoint_projection("after-decision")}
        self.assertEqual(fault_matrix.validate_checkpoint(expected_end, summary, effect), [])
        earlier = {"fault": "after-freeze", "checkpoint_projection": fault_matrix.checkpoint_projection("after-freeze")}
        self.assertIn("crash durable ownership/candidate/decision projection differs from requested checkpoint",
                      fault_matrix.validate_checkpoint(earlier, summary, effect))

    def test_old_pid_identity_without_namespace_fails_closed(self):
        with self.assertRaisesRegex(oracle.VerificationError, "invalid Linux process identity"):
            oracle.process_identity("linux:89cb39f4-7601-4853-8fd5-593394cc705f:pid:27:start:412749:group:27")

    def backup_command(self, root, label, database, destination, *, expected_success):
        """Exercise the real administrative CLI; never substitute Python backup."""
        result = fault_matrix.invoke(
            [str(BINARY), "native", "backup", "--database", str(database),
             "--output", str(destination)], root, label, 30)
        self.assertTrue(result["available"] and not result["timed_out"], result)
        if expected_success:
            self.assertEqual(result["exit_code"], 0, result)
            report = oracle.parsed((root / result["stdout"]).read_bytes(), "backup")
            self.assertIs(report["backup_created"], True)
            self.assertIs(report["backup_validated"], True)
            self.assertEqual(Path(report["path"]).resolve(), destination.resolve())
            self.assertTrue(destination.is_file())
        else:
            self.assertNotEqual(result["exit_code"], 0, result)
        return result

    def test_backup_restore_preserves_all_four_fixture_outcomes(self):
        root = self.root / self._testMethodName
        root.mkdir()
        for scenario, (original, run_id, expected) in self.fixtures.items():
            with self.subTest(scenario=scenario):
                case = root / scenario
                case.mkdir()
                source = original / "state.sqlite3"
                source_hash = oracle.file_sha256(source)
                before = oracle.verify(source, run_id, expected, source_root=SOURCE)
                backup = case / "backup.sqlite3"
                restored = case / "restored.sqlite3"
                self.backup_command(case, "backup", source, backup, expected_success=True)
                backup_hash = oracle.file_sha256(backup)
                self.backup_command(case, "restore", backup, restored, expected_success=True)
                # SQLite backup covers DB state only. The frozen candidate must
                # be separately preserved, and no execution is permitted here.
                candidate = case / "candidate"
                original_candidate = original / "execution" / "candidate"
                if original_candidate.is_dir():
                    shutil.copytree(original_candidate, candidate)
                if before["snapshot"] is not None:
                    missing = oracle.result_or_error(restored, run_id, expected,
                                                     case / "missing-candidate", SOURCE)
                    self.assertIs(missing["verified"], False, missing)
                after = oracle.verify(restored, run_id, expected, candidate, SOURCE)
                for field in ("database", "recorded_at"):
                    before.pop(field)
                    after.pop(field)
                self.assertEqual(after, before)
                self.assertEqual(oracle.file_sha256(source), source_hash)
                self.assertEqual(oracle.file_sha256(backup), backup_hash)
                (case / "restored-oracle.json").write_text(
                    json.dumps(after, indent=2) + "\n", encoding="utf-8")

    def test_backup_refuses_clobber_and_corrupt_source(self):
        root = self.root / self._testMethodName
        root.mkdir()
        source = self.fixtures["pass"][0] / "state.sqlite3"
        before = oracle.file_sha256(source)
        existing = root / "existing.sqlite3"
        existing.write_bytes(b"preserve existing user data")
        self.backup_command(root, "existing", source, existing, expected_success=False)
        self.assertEqual(existing.read_bytes(), b"preserve existing user data")
        self.backup_command(root, "same-source", source, source, expected_success=False)
        self.assertEqual(oracle.file_sha256(source), before)
        corrupt = root / "corrupt.sqlite3"
        corrupt.write_bytes(b"not a SQLite database")
        destination = root / "must-not-exist.sqlite3"
        self.backup_command(root, "corrupt", corrupt, destination, expected_success=False)
        self.assertEqual(corrupt.read_bytes(), b"not a SQLite database")
        self.assertFalse(destination.exists())

    def test_backup_legacy_schema_then_explicit_migrate_only_restored_copy(self):
        root = self.root / self._testMethodName
        root.mkdir()
        legacy = root / "legacy.sqlite3"
        migrations = sorted((SOURCE / "migrations").glob("*.sql"))
        self.assertEqual(len(migrations), 9)
        with closing(sqlite3.connect(legacy)) as db, db:
            db.execute("PRAGMA journal_mode=WAL")
            db.execute("PRAGMA foreign_keys=ON")
            for version, migration in enumerate(migrations[:7], 1):
                db.executescript(migration.read_text(encoding="utf-8"))
                db.execute("INSERT INTO schema_migrations(version,digest) VALUES(?,?)",
                           (version, oracle.file_sha256(migration)))
                db.execute(f"PRAGMA user_version={version}")
            db.execute("INSERT INTO projects(project_id) VALUES('restore-drill-project')")
        before = oracle.file_sha256(legacy)
        restored = root / "restored.sqlite3"
        self.backup_command(root, "legacy-backup", legacy, restored, expected_success=True)
        with closing(sqlite3.connect(restored.as_uri() + "?mode=ro", uri=True)) as db:
            self.assertEqual(db.execute("PRAGMA user_version").fetchone()[0], 7)
        query = fault_matrix.invoke([str(BINARY), "status", "--database", str(restored),
                                     "--run", "restore-drill-run"], root, "old-status", 30)
        self.assertTrue(query["available"] and not query["timed_out"])
        self.assertNotEqual(query["exit_code"], 0)
        self.assertIn("requires explicit migration", (root / query["stderr"]).read_text(encoding="utf-8"))
        with closing(sqlite3.connect(restored.as_uri() + "?mode=ro", uri=True)) as db:
            self.assertEqual(db.execute("PRAGMA user_version").fetchone()[0], 7)
        migrated = fault_matrix.invoke([str(BINARY), "migrate", "--database", str(restored)],
                                       root, "explicit-migrate", 30)
        self.assertTrue(migrated["available"] and not migrated["timed_out"])
        self.assertEqual(migrated["exit_code"], 0, migrated)
        with closing(sqlite3.connect(restored.as_uri() + "?mode=ro", uri=True)) as db:
            self.assertEqual(db.execute("PRAGMA user_version").fetchone()[0], 9)
            self.assertEqual(db.execute("SELECT version,digest FROM schema_migrations ORDER BY version").fetchall(),
                             [(i, oracle.file_sha256(p)) for i, p in enumerate(migrations, 1)])
            self.assertEqual(db.execute("SELECT project_id FROM projects").fetchall(),
                             [("restore-drill-project",)])
            self.assertEqual(db.execute("PRAGMA integrity_check").fetchall(), [("ok",)])
            self.assertEqual(db.execute("PRAGMA foreign_key_check").fetchall(), [])
        self.assertEqual(oracle.file_sha256(legacy), before)

    def test_duplicate_json_key_is_not_silently_overwritten(self):
        with self.assertRaisesRegex(oracle.VerificationError, "duplicate test JSON key"):
            oracle.parsed('{"accepted":false,"accepted":true}', "test")


def main() -> int:
    global BINARY, OUTPUT
    parser = argparse.ArgumentParser(description=__doc__)
    target = Path(os.environ.get("CARGO_TARGET_DIR", SOURCE / "target"))
    parser.add_argument("--binary", type=Path, default=target / "debug" / ("harness.exe" if os.name == "nt" else "harness"))
    parser.add_argument("--output-dir", type=Path, help="New empty directory in which to retain test fixtures and corruption evidence")
    arguments = parser.parse_args()
    BINARY = arguments.binary.resolve()
    OUTPUT = arguments.output_dir.resolve() if arguments.output_dir else None
    if OUTPUT is not None and OUTPUT.exists() and any(OUTPUT.iterdir()):
        parser.error("--output-dir must be new or empty; existing trial evidence is never overwritten")
    suite = unittest.defaultTestLoader.loadTestsFromTestCase(NativeOracleTests)
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    if OUTPUT is not None:
        OUTPUT.mkdir(parents=True, exist_ok=True)
        report = {"schema_version": 1, "binary": str(BINARY), "binary_sha256": oracle.file_sha256(BINARY) if BINARY.is_file() else None,
                  "tests_run": result.testsRun, "successful": result.wasSuccessful(),
                  "failures": [{"test": str(test), "traceback": text} for test, text in result.failures],
                  "errors": [{"test": str(test), "traceback": text} for test, text in result.errors],
                  "skipped": [{"test": str(test), "reason": reason} for test, reason in result.skipped],
                  "scope": "development oracle corruption and backup/restore tests against four real controlled native fixture runs"}
        (OUTPUT / "test-results.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return 0 if result.wasSuccessful() else 1


if __name__ == "__main__":
    raise SystemExit(main())
