"""Exercise S1 relational guards and transactions with a real SQLite file.

SQL cannot authenticate callers, hash artifact bytes, or attest engine shutdown.
Those responsibilities remain in trusted Rust application/adapter boundaries.
"""
from pathlib import Path
import hashlib
import json
import sqlite3
import tempfile
import unittest

SQL = (Path(__file__).resolve().parents[1] / 'migrations/0001_foundation.sql').read_text()
POLICY, CHECKER, CONTRACT, MANIFEST, OTHER_POLICY, PAYLOAD = [x * 64 for x in 'abcdef']
EXPECTED, COVERAGE = '{"exit_code":0}', '["unit:fixture"]'
ARTIFACT_BYTES = b'checker report'
ARTIFACT = hashlib.sha256(ARTIFACT_BYTES).hexdigest()


class FoundationSchemaTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.path = str(Path(self.directory.name) / 'state.db')
        self.db = self.connect()
        self.db.executescript(SQL)
        self.db.execute("INSERT INTO projects VALUES ('p')")
        self.db.execute("INSERT INTO policies VALUES (?, 'p', 1, '{}')", (POLICY,))
        self.db.execute("INSERT INTO project_policy_heads VALUES ('p', ?)", (POLICY,))
        self.db.execute("INSERT INTO contracts VALUES (?, 'contract', 1, '{}')", (CONTRACT,))
        self.db.execute("INSERT INTO requirements VALUES (?, 'unit', 'checker', '1.0', ?, ?, ?)", (CONTRACT, CHECKER, EXPECTED, COVERAGE))
        self.db.execute("INSERT INTO tasks VALUES ('p', 'task', 1, ?, 'fixture', 'active')", (CONTRACT,))
        self.create_run()
        self.db.commit()

    def connect(self):
        db = sqlite3.connect(self.path)
        db.execute('PRAGMA foreign_keys=ON')
        db.execute('PRAGMA recursive_triggers=ON')
        self.assertEqual(db.execute('PRAGMA foreign_keys').fetchone()[0], 1)
        self.assertEqual(db.execute('PRAGMA recursive_triggers').fetchone()[0], 1)
        return db

    def tearDown(self):
        self.db.close()
        self.directory.cleanup()

    def create_run(self, run='r', step='s', state='ready', limit=100):
        self.db.execute('INSERT INTO runs(run_id,project_id,task_id,task_version,contract_digest,policy_digest,state,token_limit) '
                        "VALUES (?, 'p', 'task', 1, ?, ?, ?, ?)", (run, CONTRACT, POLICY, state, limit))
        self.db.execute("INSERT INTO step_executions VALUES (?, ?, 'implement', 'pending')", (step, run))

    def transition(self, state, candidate=None, run='r'):
        self.db.execute('UPDATE runs SET state=?,current_candidate_id=?,revision=revision+1 WHERE run_id=?', (state, candidate, run))

    def begin(self, run='r', step='s', attempt='a', tokens=50):
        self.transition('running', run=run)
        self.db.execute("UPDATE step_executions SET state='running' WHERE step_id=?", (step,))
        self.db.execute("INSERT INTO attempts VALUES (?, ?, ?, 'fake', 'running', 1, NULL, NULL)", (attempt, run, step))
        if tokens is not None:
            self.db.execute("INSERT INTO budget_reservations VALUES (?, ?, ?, ?, ?, NULL, 'held', NULL, NULL)",
                            ('budget-' + attempt, run, step, attempt, tokens))

    def candidate(self):
        self.begin()
        self.db.execute("UPDATE attempts SET state='succeeded' WHERE attempt_id='a'")
        self.db.execute("INSERT INTO candidates VALUES ('c', 'r', 's', 'a', ?, ?, '{}')", (CONTRACT, MANIFEST))
        self.transition('awaiting_verification', 'c')
        self.db.execute("UPDATE step_executions SET state='succeeded' WHERE step_id='s'")

    def artifact(self):
        self.db.execute('INSERT INTO artifacts VALUES (?, ?, ?)', (ARTIFACT, len(ARTIFACT_BYTES), ARTIFACT_BYTES))

    def invocation(self, invocation='i', criterion='unit', checker='checker', version='1.0',
                   observed=EXPECTED, coverage=COVERAGE, artifact=ARTIFACT):
        self.db.execute("INSERT INTO invocations VALUES (?, 'c', 'r', 's', 'a', ?, ?, ?, ?, ?, ?, ?, ?)",
                        (invocation, CONTRACT, criterion, checker, version, CHECKER, observed, coverage, artifact))

    def evidence(self, result='passed'):
        self.db.execute("INSERT INTO evidence VALUES ('e', 'i', 'c', ?, 'unit', ?, ?)", (CONTRACT, ARTIFACT, result))

    def decision(self, outcome='accepted', evidence_ids=None, failures=None):
        if evidence_ids is None:
            evidence_ids = ['e']
        if failures is None:
            failures = [] if outcome == 'accepted' else ['criterion failed']
        self.db.execute("INSERT INTO acceptance_decisions VALUES ('decision', 'r', 'c', ?, ?, ?, ?)",
                        (CONTRACT, outcome, json.dumps(evidence_ids), json.dumps(failures)))

    def verified_candidate(self):
        self.candidate()
        self.artifact()
        self.invocation()
        self.evidence()

    def operation(self):
        self.db.execute("INSERT INTO operations VALUES ('op', 'r', 'open_pr', 'repo:branch', 'idempotency', ?, ?, 'intent')", (PAYLOAD, POLICY))

    def assert_rejected(self, statement, values=()):
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute(statement, values)

    def test_regression_cross_run_budget_is_rejected(self):
        self.create_run('other', 'other-step')
        self.begin(tokens=None)
        self.assert_rejected("INSERT INTO budget_reservations VALUES ('bad', 'other', 'other-step', 'a', 10, NULL, 'held', NULL, NULL)")
        self.assertEqual(self.db.execute('SELECT COUNT(*) FROM budget_reservations').fetchone()[0], 0)

    def test_regression_acceptance_needs_passing_decision(self):
        self.candidate()
        with self.assertRaises(sqlite3.IntegrityError):
            self.decision(evidence_ids=[])
        with self.assertRaises(sqlite3.IntegrityError):
            self.transition('accepted', 'c')
        self.assertEqual(self.db.execute('SELECT state FROM runs').fetchone()[0], 'awaiting_verification')

    def test_regression_approval_binds_payload_and_policy(self):
        self.operation()
        self.db.execute("INSERT INTO policies VALUES (?, 'p', 2, '{}')", (OTHER_POLICY,))
        for payload, policy in [(MANIFEST, POLICY), (PAYLOAD, OTHER_POLICY)]:
            with self.subTest(payload=payload, policy=policy):
                self.assert_rejected("INSERT INTO approvals VALUES ('bad', 'op', 'user', ?, ?, 10000, NULL)", (payload, policy))
        self.db.execute("INSERT INTO approvals VALUES ('ok', 'op', 'user', ?, ?, 10000, NULL)", (PAYLOAD, POLICY))

    def test_regression_unknown_criterion_and_empty_checker_or_artifact(self):
        self.candidate()
        self.artifact()
        for args in [{'criterion': 'unknown'}, {'checker': ''}, {'version': ''}, {'artifact': ''}]:
            with self.subTest(args=args), self.assertRaises(sqlite3.IntegrityError):
                self.invocation(**args)
        self.assert_rejected("INSERT INTO artifacts VALUES ('', 0, X'')")

    def test_regression_event_payload_must_be_json_and_sequence_contiguous(self):
        self.assert_rejected("INSERT INTO events(run_id,run_sequence,event_type,payload_json) VALUES ('r', 1, 'start', 'not-json')")
        self.db.execute("INSERT INTO events(run_id,run_sequence,event_type,payload_json) VALUES ('r', 1, 'start', '{}')")
        self.assert_rejected("INSERT INTO events(run_id,run_sequence,event_type,payload_json) VALUES ('r', 3, 'gap', '{}')")
        self.assert_rejected("UPDATE events SET payload_json='[]'")

    def test_regression_fence_cannot_regress_even_above_zero(self):
        self.db.execute("UPDATE runs SET fence=2,revision=revision+1 WHERE run_id='r'")
        self.assert_rejected("UPDATE runs SET fence=1,revision=revision+1 WHERE run_id='r'")
        query = 'UPDATE runs SET revision=revision+1 WHERE run_id=? AND revision=? AND fence=?'
        self.assertEqual(self.db.execute(query, ('r', 0, 1)).rowcount, 0)
        self.assertEqual(self.db.execute(query, ('r', 1, 2)).rowcount, 1)

    def test_initial_run_cannot_skip_lifecycle_or_use_archived_task(self):
        for state in ['running', 'accepted', 'needs_repair', 'cancelled']:
            with self.subTest(state=state), self.assertRaises(sqlite3.IntegrityError):
                self.create_run('bad-' + state, 'bad-step-' + state, state)
        self.db.execute("UPDATE tasks SET lifecycle='archived'")
        with self.assertRaises(sqlite3.IntegrityError):
            self.create_run('new', 'new-step')
        self.assert_rejected("UPDATE tasks SET lifecycle='active'")

    def test_attempt_requires_current_fence_and_one_active_writer(self):
        self.begin()
        for attempt, fence in [('parallel', 1), ('stale', 2)]:
            with self.subTest(attempt=attempt):
                self.assert_rejected("INSERT INTO attempts VALUES (?, 'r', 's', 'fake', 'running', ?, NULL, NULL)", (attempt, fence))
        self.assert_rejected("UPDATE attempts SET run_id='missing' WHERE attempt_id='a'")

    def test_candidate_requires_completed_owned_attempt(self):
        self.begin()
        sql = "INSERT INTO candidates VALUES ('c', 'r', 's', 'a', ?, ?, '{}')"
        self.assert_rejected(sql, (CONTRACT, MANIFEST))
        self.db.execute("UPDATE attempts SET state='succeeded' WHERE attempt_id='a'")
        self.db.execute("UPDATE runs SET fence=2,revision=revision+1 WHERE run_id='r'")
        self.assert_rejected(sql, (CONTRACT, MANIFEST))

    def test_candidate_from_another_run_cannot_be_attached(self):
        self.candidate()
        self.create_run('other', 'other-step')
        self.transition('running', run='other')
        with self.assertRaises(sqlite3.IntegrityError):
            self.transition('awaiting_verification', 'c', run='other')

    def test_passing_evidence_checks_expected_result(self):
        self.candidate()
        self.artifact()
        self.invocation(observed='{"exit_code":1}')
        with self.assertRaises(sqlite3.IntegrityError):
            self.evidence()
        self.evidence('failed')
        with self.assertRaises(sqlite3.IntegrityError):
            self.decision()
        self.decision('rejected')

    def test_passing_evidence_checks_required_coverage(self):
        self.candidate()
        self.artifact()
        self.invocation(coverage='[]')
        with self.assertRaises(sqlite3.IntegrityError):
            self.evidence()

    def test_decision_binds_exact_evidence_set_and_no_failures(self):
        self.verified_candidate()
        for ids in [[], ['missing'], ['e', 'e'], [7]]:
            with self.subTest(evidence_ids=ids), self.assertRaises(sqlite3.IntegrityError):
                self.decision(evidence_ids=ids)
        with self.assertRaises(sqlite3.IntegrityError):
            self.decision(failures=['failure cannot be hidden'])
        self.decision()
        self.transition('accepted', 'c')

    def test_accepted_history_is_immutable_and_cannot_reopen(self):
        self.verified_candidate()
        self.decision()
        self.transition('accepted', 'c')
        for statement in [
            'UPDATE contracts SET version=2',
            "UPDATE requirements SET checker_version='2.0'",
            "UPDATE artifacts SET content=X'0000',byte_count=2",
            "UPDATE evidence SET result='failed'", 'DELETE FROM evidence',
            "UPDATE acceptance_decisions SET outcome='rejected',failures_json='[\"x\"]'",
            "UPDATE attempts SET state='failed'",
            "UPDATE runs SET state='running',current_candidate_id=NULL,revision=revision+1",
            'DELETE FROM runs',
        ]:
            with self.subTest(statement=statement):
                self.assert_rejected(statement)

    def test_explicit_repair_uses_new_attempt_and_preserves_decision(self):
        self.candidate()
        self.artifact()
        self.invocation(observed='{"exit_code":1}')
        self.evidence('failed')
        self.decision('rejected', failures=['deterministic checker mismatch'])
        self.transition('needs_repair', 'c')
        self.db.execute("UPDATE step_executions SET state='retryable' WHERE step_id='s'")
        self.db.execute("UPDATE budget_reservations SET state='settled',observed_tokens=20 WHERE attempt_id='a'")
        self.begin(attempt='a2', tokens=50)
        self.assertEqual(self.db.execute('SELECT COUNT(*) FROM attempts').fetchone()[0], 2)
        self.assertEqual(self.db.execute('SELECT outcome FROM acceptance_decisions').fetchone()[0], 'rejected')
        self.assertIsNone(self.db.execute('SELECT current_candidate_id FROM runs').fetchone()[0])

    def test_unknown_outcome_cannot_be_blindly_retried(self):
        self.begin()
        self.db.execute("UPDATE attempts SET state='outcome_unknown',failure_cause='timeout',effect_certainty='unknown' WHERE attempt_id='a'")
        self.transition('outcome_unknown')
        with self.assertRaises(sqlite3.IntegrityError):
            self.transition('running')
        self.assert_rejected("UPDATE attempts SET state='running' WHERE attempt_id='a'")

    def test_state_intent_budget_and_event_rollback_together(self):
        with self.assertRaises(RuntimeError):
            with self.db:
                self.begin()
                self.db.execute("INSERT INTO events(run_id,run_sequence,event_type,payload_json) VALUES ('r', 1, 'started', '{}')")
                raise RuntimeError('injected failure before commit')
        self.assertEqual(self.db.execute('SELECT state,revision FROM runs').fetchone(), ('ready', 0))
        for table in ['attempts', 'budget_reservations', 'events']:
            self.assertEqual(self.db.execute('SELECT COUNT(*) FROM ' + table).fetchone()[0], 0)

    def test_acceptance_transaction_rolls_back_all_rows(self):
        self.candidate()
        self.db.commit()
        with self.assertRaises(RuntimeError):
            with self.db:
                self.artifact()
                self.invocation()
                self.evidence()
                self.decision()
                self.transition('accepted', 'c')
                self.db.execute("UPDATE budget_reservations SET state='settled',observed_tokens=20")
                self.db.execute("INSERT INTO events(run_id,run_sequence,event_type,payload_json) VALUES ('r', 1, 'accepted', '{}')")
                raise RuntimeError('injected failure after decision before commit')
        self.assertEqual(self.db.execute('SELECT state FROM runs').fetchone()[0], 'awaiting_verification')
        self.assertEqual(self.db.execute('SELECT state FROM budget_reservations').fetchone()[0], 'held')
        for table in ['artifacts', 'invocations', 'evidence', 'acceptance_decisions', 'events']:
            self.assertEqual(self.db.execute('SELECT COUNT(*) FROM ' + table).fetchone()[0], 0)

    def test_budget_survives_reopen_and_blocks_overcommit_atomically(self):
        self.begin(tokens=100)
        self.db.execute("UPDATE attempts SET state='failed',failure_cause='product',effect_certainty='confirmed'")
        self.db.execute("UPDATE budget_reservations SET state='unknown'")
        self.transition('needs_repair')
        self.db.execute("UPDATE step_executions SET state='retryable'")
        self.db.commit()
        self.db.close()
        self.db = self.connect()
        self.assertEqual(self.db.execute('SELECT reserved_tokens,state,cost_minor_units FROM budget_reservations').fetchone(), (100, 'unknown', None))
        with self.assertRaises(sqlite3.IntegrityError):
            with self.db:
                self.begin(attempt='a2', tokens=1)
        self.assertEqual(self.db.execute('SELECT state FROM runs').fetchone()[0], 'needs_repair')
        self.assertEqual(self.db.execute('SELECT COUNT(*) FROM attempts').fetchone()[0], 1)
        self.assert_rejected('DELETE FROM budget_reservations')

    def test_unknown_cost_and_observed_usage_cannot_be_reset(self):
        self.begin(tokens=10)
        self.db.execute("UPDATE budget_reservations SET state='settled',observed_tokens=15")
        self.assertIsNone(self.db.execute('SELECT cost_minor_units FROM budget_reservations').fetchone()[0])
        for statement in ['UPDATE budget_reservations SET observed_tokens=5',
                          "UPDATE budget_reservations SET state='held'",
                          'UPDATE budget_reservations SET cost_minor_units=0',
                          'UPDATE runs SET token_limit=1000,revision=revision+1']:
            with self.subTest(statement=statement):
                self.assert_rejected(statement)

    def test_operation_intent_and_consumed_approval_remain_bound(self):
        self.operation()
        self.db.execute("INSERT INTO approvals VALUES ('approval', 'op', 'user', ?, ?, 10000, NULL)", (PAYLOAD, POLICY))
        self.db.execute("UPDATE approvals SET consumed_at_ms=5000 WHERE approval_id='approval'")
        for statement in ["UPDATE operations SET target='another-repo'",
                          'UPDATE approvals SET consumed_at_ms=NULL',
                          "UPDATE approvals SET principal='other-user'",
                          'UPDATE approvals SET expires_at_ms=20000']:
            with self.subTest(statement=statement):
                self.assert_rejected(statement)
        self.assert_rejected("INSERT INTO operations VALUES ('op2', 'r', 'open_pr', 'repo:branch', 'idempotency', ?, ?, 'intent')", (PAYLOAD, POLICY))

    def test_contract_freeze_allows_identical_idempotent_registration(self):
        self.db.execute("INSERT OR IGNORE INTO requirements VALUES (?, 'unit', 'checker', '1.0', ?, ?, ?)", (CONTRACT, CHECKER, EXPECTED, COVERAGE))
        self.assert_rejected("INSERT INTO requirements VALUES (?, 'new', 'checker', '1.0', ?, ?, ?)", (CONTRACT, CHECKER, EXPECTED, COVERAGE))
        self.assert_rejected('UPDATE runs SET policy_digest=?,revision=revision+1', (OTHER_POLICY,))

    def test_trusted_policy_head_cannot_be_downgraded_or_reset(self):
        self.db.execute("INSERT INTO policies VALUES (?, 'p', 2, '{}')", (OTHER_POLICY,))
        self.db.execute("UPDATE project_policy_heads SET policy_digest=? WHERE project_id='p'", (OTHER_POLICY,))
        self.assert_rejected("UPDATE project_policy_heads SET policy_digest=? WHERE project_id='p'", (POLICY,))
        self.assert_rejected('DELETE FROM project_policy_heads')
        with self.assertRaises(sqlite3.IntegrityError):
            self.create_run('stale-policy-run', 'stale-policy-step')

    def test_replace_cannot_rewrite_immutable_artifact_after_reopen(self):
        self.verified_candidate()
        self.db.commit()
        self.db.close()
        self.db = self.connect()
        self.assert_rejected('INSERT OR REPLACE INTO artifacts VALUES (?, 1, ?)', (ARTIFACT, b'x'))
        self.assertEqual(self.db.execute('SELECT content FROM artifacts').fetchone()[0], ARTIFACT_BYTES)

    def test_missing_evidence_blocks_run_and_completed_step_cannot_restart(self):
        self.candidate()
        self.assert_rejected("UPDATE step_executions SET state='running'")
        self.decision('rejected', evidence_ids=[], failures=['missing evidence'])
        self.transition('blocked', 'c')
        self.db.execute("UPDATE step_executions SET state='blocked'")
        self.assert_rejected("UPDATE step_executions SET state='running'")


if __name__ == '__main__':
    unittest.main(verbosity=2)
