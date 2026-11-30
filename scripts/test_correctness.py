"""S1.1 SQL regression tests using the actual adapter query constants.

This exercises real SQLite, not Rust, a live agent or OS process isolation.
0001 remains a historical migration; its own 25 tests run separately.
"""
from pathlib import Path
import json
import re
import sqlite3
import tempfile
import unittest

from check_schema import (SQL, POLICY, OTHER_POLICY, CONTRACT, CHECKER, MANIFEST,
                          EXPECTED, COVERAGE, ARTIFACT, ARTIFACT_BYTES, PAYLOAD)

ROOT = Path(__file__).resolve().parents[1]
V2 = (ROOT / 'migrations/0002_correctness.sql').read_text(encoding='utf-8')
SOURCE = (ROOT / 'crates/harness-adapters/src/sqlite/queries.rs').read_text(encoding='utf-8')
QUERIES = {}
for name, body in re.findall(r'pub\(super\) const (\w+): &str\s*=\s*(.*?);', SOURCE, re.S):
    literals = re.findall(r'"(?:\\.|[^"\\])*"', body)
    if not literals or name in QUERIES:
        raise ValueError(f'cannot read query {name}')
    QUERIES[name] = ''.join(json.loads(x) for x in literals)


def connect(path):
    db = sqlite3.connect(path)
    db.execute('PRAGMA foreign_keys=ON')
    db.execute('PRAGMA recursive_triggers=ON')
    return db


def migrate(db):
    try:
        db.executescript('BEGIN IMMEDIATE;\n' + V2 + '\nPRAGMA user_version=2;\nCOMMIT;')
    except sqlite3.DatabaseError:
        db.rollback()
        raise


def seed(db, *, migrate_now=True, expected=EXPECTED, extra_requirements=()):
    db.executescript(SQL)
    db.execute('PRAGMA user_version=1')
    db.execute("INSERT INTO projects VALUES ('p')")
    policy = json.dumps({'owner': 'owner', 'run_token_limit': 1000, 'attempt_token_limit': 500, 'require_sandbox': False})
    db.execute("INSERT INTO policies VALUES (?, 'p', 1, ?)", (POLICY, policy))
    db.execute("INSERT INTO project_policy_heads VALUES ('p', ?)", (POLICY,))
    db.execute("INSERT INTO contracts VALUES (?, 'contract', 1, '{}')", (CONTRACT,))
    db.execute("INSERT INTO requirements VALUES (?, 'unit', 'checker', '1.0', ?, ?, ?)", (CONTRACT, CHECKER, expected, COVERAGE))
    for criterion in extra_requirements:
        db.execute("INSERT INTO requirements VALUES (?, ?, 'checker', '1.0', ?, ?, ?)", (CONTRACT, criterion, CHECKER, expected, COVERAGE))
    db.execute("INSERT INTO tasks VALUES ('p', 'task', 1, ?, 'fixture', 'active')", (CONTRACT,))
    db.execute(QUERIES['INSERT_RUN'], ('r', 'p', 'task', 1, CONTRACT, POLICY, 1000))
    db.commit()
    if migrate_now:
        migrate(db)


class CorrectnessTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.path = Path(self.temp.name) / 'state.db'
        self.db = connect(self.path)
        seed(self.db)

    def tearDown(self):
        self.db.close()
        self.temp.cleanup()

    def scalar(self, sql, args=()):
        return self.db.execute(sql, args).fetchone()[0]

    def view(self):
        return self.db.execute("SELECT state,revision,fence,current_candidate_id FROM runs WHERE run_id='r'").fetchone()

    def q(self, name, args):
        return self.db.execute(QUERIES[name], args)

    def one(self, name, args):
        self.assertEqual(self.q(name, args).rowcount, 1, name)

    def start(self, a='a', step='s', policy=POLICY, tokens=100):
        _, rev, epoch, _ = self.view()
        with self.db:
            self.one('START_RUN', ('r', rev, epoch))
            self.one('START_STEP', (step, 'r'))
            self.one('INSERT_ATTEMPT', (a, 'r', step, 'fake', epoch+1))
            self.db.execute('INSERT INTO attempt_authorizations VALUES (?,?,?,?)', (a, policy, 'owner', 'synthetic'))
            self.one('RESERVE_BUDGET', (a, 'r', step, tokens))
        return rev+1, epoch+1

    def claim(self, a='a', policy=POLICY, account='account'):
        self.db.execute('INSERT INTO dispatch_claims VALUES (?,?,?,?,?,?,?)', (a, 'fake', account, 'workspace', '1', 'builder', policy))

    def fail(self, a='a', step='s', tokens=5, state='needs_repair', certainty='confirmed'):
        _, rev, epoch, _ = self.view()
        with self.db:
            self.assertEqual(self.q('ASSERT_ACTIVE_ATTEMPT', (a, 'r', step, epoch)).fetchone()[0], 1)
            self.one('FAIL_ATTEMPT', ('failed', 'product', certainty, a))
            self.one('SETTLE_BUDGET', (tokens, 'settled', a, 'r'))
            self.one('TRANSITION_RUN', (state, 'r', rev, epoch))
            self.one('TRANSITION_SCOPED_STEP', ('retryable' if state=='needs_repair' else 'blocked', step, 'r'))

    def freeze(self, a='a', candidate='c', step='s'):
        _, rev, epoch, _ = self.view()
        with self.db:
            self.claim(a)
            self.one('COMPLETE_ATTEMPT', (a,))
            self.one('INSERT_CANDIDATE', (candidate, 'r', step, a, CONTRACT, MANIFEST, '{}'))
            self.one('SETTLE_BUDGET', (10, 'settled', a, 'r'))
            self.one('AWAIT_VERIFICATION', (candidate, 'r', rev, epoch))
            self.one('COMPLETE_STEP', (step, 'r'))

    def qa(self, v='v1', candidate='c', tokens=20, execution=None, policy=POLICY):
        _, rev, epoch, _ = self.view()
        with self.db:
            self.one('TRANSITION_RUN', ('awaiting_verification', 'r', rev, epoch))
            self.db.execute("INSERT INTO verification_runs(verification_id,candidate_id,run_id,contract_digest,verifier_execution_id,verifier_profile,policy_digest,state,reserved_tokens,budget_state) VALUES(?,?,?,?,?,?,?,'running',?,'held')", (v,candidate,'r',CONTRACT,execution or f'{v}:exec','synthetic',policy,tokens))

    def finish_qa(self, v, state, runstate, observed=None):
        _, rev, epoch, _ = self.view()
        with self.db:
            self.db.execute('UPDATE verification_runs SET state=?,observed_tokens=?,budget_state=?,report_json=? WHERE verification_id=?', (state,observed,'unknown' if observed is None else 'settled','{}',v))
            self.one('TRANSITION_RUN', (runstate, 'r', rev, epoch))

    def observation(self, v, evidence='e', invocation='i'):
        self.q('INSERT_ARTIFACT', (ARTIFACT,len(ARTIFACT_BYTES),ARTIFACT_BYTES))
        self.db.execute('INSERT INTO verification_observations VALUES (?,?,?,?,?,?,?,?)', (v,evidence,invocation,'unit',ARTIFACT,EXPECTED,COVERAGE,CHECKER))

    def final_evidence(self, v, evidence='e', invocation='i'):
        self.one('INSERT_INVOCATION', (invocation,'c','r','s','a',CONTRACT,'unit','checker','1.0',CHECKER,EXPECTED,COVERAGE,ARTIFACT,v))
        self.one('INSERT_EVIDENCE', (evidence,invocation,'c',CONTRACT,'unit',ARTIFACT,'passed'))

    def decision(self, v, evidence='e'):
        self.one('INSERT_DECISION', ('d','r','c',CONTRACT,'accepted',json.dumps([evidence]),'[]',v))

    def test_epoch_and_stale_lease(self):
        self.assertEqual(self.start(), (1,2))
        self.fail()
        self.assertEqual(self.start('a2'), (3,3))
        self.assertEqual(self.q('ASSERT_ACTIVE_ATTEMPT', ('a','r','s',3)).fetchone()[0],0)
        self.assertEqual(self.q('ASSERT_ACTIVE_ATTEMPT', ('a2','r','s',3)).fetchone()[0],1)
        self.assertEqual(self.q('FAIL_ATTEMPT', ('failed','product','confirmed','a')).rowcount,0)
        self.assertEqual(self.view()[:3], ('running',3,3))

    def test_candidate_cannot_freeze_before_dispatch_claim(self):
        self.start()
        with self.assertRaises(sqlite3.IntegrityError), self.db:
            self.one('COMPLETE_ATTEMPT', ('a',))
            self.one('INSERT_CANDIDATE', ('c','r','s','a',CONTRACT,MANIFEST,'{}'))
        self.assertEqual(self.scalar('SELECT state FROM attempts'),'running')
        self.assertEqual(self.scalar('SELECT count(*) FROM candidates'),0)

    def test_historical_budget_update_rejected(self):
        self.start(); self.fail(); self.start('a2')
        with self.assertRaises(sqlite3.IntegrityError), self.db:
            self.db.execute("UPDATE budget_reservations SET observed_tokens=10 WHERE attempt_id='a'")
        self.assertEqual(self.scalar("SELECT observed_tokens FROM budget_reservations WHERE attempt_id='a'"),5)

    def test_single_writer_across_steps(self):
        self.start()
        with self.assertRaises(sqlite3.IntegrityError), self.db:
            self.one('START_STEP', ('s2','r'))
            self.one('INSERT_ATTEMPT', ('a2','r','s2','fake',2))
        self.assertEqual(self.scalar('SELECT count(*) FROM attempts'),1)

    def test_run_cannot_change_without_finishing_owner(self):
        self.start()
        with self.assertRaises(sqlite3.IntegrityError), self.db:
            self.one('TRANSITION_RUN', ('needs_repair','r',1,2))

    def test_attempt_limit(self):
        for n in range(4):
            a=f'a{n}'; self.start(a); self.fail(a)
        with self.assertRaises(sqlite3.IntegrityError): self.start('a4')
        self.assertEqual(self.scalar('SELECT count(*) FROM attempts'),4)
        self.assertEqual(self.view()[0],'needs_repair')

    def test_dispatch_requires_reservation_and_current_policy(self):
        self.start()
        with self.db: self.claim()
        with self.assertRaises(sqlite3.IntegrityError), self.db: self.claim()
        self.db.close(); self.db=connect(self.path)
        with self.assertRaises(sqlite3.IntegrityError), self.db: self.claim()
        self.assertEqual(self.scalar('SELECT count(*) FROM dispatch_claims'),1)

    def test_no_dispatch_without_reservation(self):
        with self.db:
            self.one('START_RUN', ('r',0,1)); self.one('START_STEP',('s','r'))
            self.one('INSERT_ATTEMPT', ('a','r','s','fake',2))
            self.db.execute('INSERT INTO attempt_authorizations VALUES (?,?,?,?)',('a',POLICY,'owner','synthetic'))
        with self.assertRaises(sqlite3.IntegrityError), self.db: self.claim()

    def rotate(self):
        with self.db:
            self.db.execute("INSERT INTO policies VALUES (?, 'p', 2, ?)",(OTHER_POLICY,json.dumps({'owner':'owner','run_token_limit':250})))
            self.db.execute("UPDATE project_policy_heads SET policy_digest=? WHERE project_id='p'",(OTHER_POLICY,))

    def test_policy_rotation_blocks_old_dispatch_and_reauthorizes_new_attempt(self):
        self.start(); self.rotate()
        with self.assertRaises(sqlite3.IntegrityError), self.db: self.claim()
        self.fail(); self.start('a2',policy=OTHER_POLICY)
        with self.db: self.claim('a2',OTHER_POLICY)
        self.assertEqual(self.scalar("SELECT policy_digest FROM runs WHERE run_id='r'"),POLICY)
        self.assertEqual(self.scalar('SELECT charged FROM run_charged_tokens'),105)

    def test_retry_acknowledgement_required(self):
        self.start(); self.fail(state='blocked', certainty='no_effect')
        with self.db: self.db.execute("INSERT INTO recovery_directives VALUES ('a','wait_for_credentials','no_effect','pending')")
        with self.assertRaises(sqlite3.IntegrityError), self.db: self.one('TRANSITION_RUN',('ready','r',2,2))
        with self.db:
            self.db.execute("UPDATE recovery_directives SET status='acknowledged' WHERE attempt_id='a'")
            self.one('TRANSITION_RUN',('ready','r',2,2))
        self.start('a2')
        self.assertEqual(self.scalar('SELECT charged FROM run_charged_tokens'),105)

    def test_verification_retry_separate_budget_and_history(self):
        self.start(); self.freeze(); self.qa()
        self.assertEqual(self.scalar('SELECT charged FROM run_charged_tokens'),30)
        self.finish_qa('v1','inconclusive','blocked')
        self.assertEqual(self.scalar('SELECT count(*) FROM acceptance_decisions'),0)
        self.qa('v2')
        with self.db:
            self.observation('v2'); self.final_evidence('v2'); self.decision('v2')
            self.finish_qa('v2','accepted','accepted',4)
        self.assertEqual(self.view()[0],'accepted')
        self.assertEqual(self.scalar('SELECT charged FROM run_charged_tokens'),34)
        self.assertEqual(self.scalar('SELECT count(*) FROM verification_runs'),2)
        self.assertEqual(self.scalar('SELECT count(*) FROM acceptance_decisions'),1)
        self.assertEqual(self.scalar("SELECT state FROM step_executions WHERE step_id='s'"),'succeeded')

    def test_verifier_identity_not_builder(self):
        self.start(); self.freeze()
        with self.assertRaises(sqlite3.IntegrityError): self.qa(execution='a')
        self.assertEqual(self.scalar('SELECT count(*) FROM verification_runs'),0)

    def test_stale_observation_and_cross_verification_rejected(self):
        self.start(); self.freeze(); self.qa()
        with self.db: self.observation('v1')
        self.finish_qa('v1','inconclusive','blocked',1); self.qa('v2')
        with self.assertRaises(sqlite3.IntegrityError), self.db: self.final_evidence('v2')
        with self.assertRaises(sqlite3.IntegrityError), self.db: self.observation('v1','e2','i2')
        self.assertEqual(self.scalar('SELECT count(*) FROM invocations'),0)

    def test_verification_retry_limit(self):
        self.start(); self.freeze()
        for n in range(3):
            v=f'v{n}'; self.qa(v); self.finish_qa(v,'inconclusive','blocked',1)
        with self.assertRaises(sqlite3.IntegrityError): self.qa('v3')
        self.assertEqual(self.scalar('SELECT count(*) FROM verification_runs'),3)

    def test_verification_cannot_accept_missing_evidence(self):
        self.start(); self.freeze(); self.qa()
        with self.assertRaises(sqlite3.IntegrityError), self.db: self.decision('v1')
        with self.assertRaises(sqlite3.IntegrityError): self.finish_qa('v1','accepted','accepted',1)
        self.assertEqual(self.view()[0],'awaiting_verification')

    def test_verification_unknown_prevents_new_attempt(self):
        self.start(); self.freeze(); self.qa(); self.finish_qa('v1','outcome_unknown','outcome_unknown')
        with self.assertRaises(sqlite3.IntegrityError): self.qa('v2')
        with self.assertRaises(sqlite3.IntegrityError): self.start('a2')

    def test_usage_events_and_baseline_survive_reopen(self):
        self.start()
        with self.db:
            self.claim()
            self.db.execute("INSERT INTO usage_sessions VALUES ('fake','account','p','session',0,'cumulative','a',0,0)")
            self.db.execute("INSERT INTO usage_events VALUES ('fake','account','p','session',0,'event','a',8,2,8,2)")
            self.db.execute("UPDATE usage_sessions SET input_baseline=8,output_baseline=2 WHERE session_id='session'")
            self.db.execute("UPDATE budget_reservations SET observed_tokens=(SELECT known_tokens FROM attempt_usage_totals WHERE attempt_id='a') WHERE attempt_id='a'")
        self.db.close(); self.db=connect(self.path)
        self.assertEqual(self.scalar('SELECT known_tokens FROM attempt_usage_totals'),10)
        self.assertEqual(self.scalar('SELECT input_baseline FROM usage_sessions'),8)
        with self.assertRaises(sqlite3.IntegrityError), self.db:
            self.db.execute("INSERT INTO usage_events VALUES ('fake','account','p','session',0,'event','a',8,2,8,2)")
        with self.assertRaises(sqlite3.IntegrityError), self.db:
            self.db.execute("UPDATE usage_sessions SET input_baseline=0")
        with self.assertRaises(sqlite3.IntegrityError), self.db: self.db.execute('DELETE FROM usage_sessions')

    def test_delivery_forward_only_and_approval_required(self):
        with self.db: self.db.execute("INSERT INTO operations VALUES ('op','r','push','remote','key',?,?,'intent')", (PAYLOAD,POLICY))
        for target in ('confirmed','dispatched'):
            with self.assertRaises(sqlite3.IntegrityError), self.db:
                self.db.execute('UPDATE operations SET state=? WHERE operation_id=\'op\'',(target,))
        with self.db: self.db.execute("UPDATE operations SET state='failed' WHERE operation_id='op'")
        with self.assertRaises(sqlite3.IntegrityError), self.db: self.db.execute("UPDATE operations SET state='intent'")

    def test_resource_epoch_never_reset_by_delete_replace(self):
        with self.db: self.db.execute("INSERT INTO resource_leases VALUES ('res','owner',42,100)")
        with self.assertRaises(sqlite3.IntegrityError), self.db: self.db.execute('DELETE FROM resource_leases')
        with self.assertRaises(sqlite3.IntegrityError), self.db: self.db.execute("INSERT OR REPLACE INTO resource_leases VALUES ('res','owner2',1,200)")
        self.assertEqual(self.scalar('SELECT fence FROM resource_leases'),42)

    def test_policy_revocation_during_verification_blocks_final_decision(self):
        self.start(); self.freeze(); self.qa()
        self.rotate()
        with self.assertRaises(sqlite3.IntegrityError), self.db:
            self.observation('v1'); self.final_evidence('v1'); self.decision('v1')
        self.finish_qa('v1','inconclusive','blocked',2)
        self.qa('v2',policy=OTHER_POLICY)
        self.assertEqual(self.scalar('SELECT count(*) FROM acceptance_decisions'),0)

    def test_verification_cannot_request_repair_without_decision(self):
        self.start(); self.freeze(); self.qa()
        with self.assertRaises(sqlite3.IntegrityError): self.finish_qa('v1','inconclusive','needs_repair',2)
        self.assertEqual(self.view()[0],'awaiting_verification')
        self.assertEqual(self.scalar('SELECT state FROM verification_runs'),'running')

    def test_forward_migration_preserves_historical_epoch_and_budget(self):
        db=connect(Path(self.temp.name)/'legacy-history.db')
        try:
            seed(db,migrate_now=False)
            with db:
                db.execute("UPDATE runs SET state='running',revision=1,fence=8")
                db.execute("INSERT INTO step_executions VALUES ('s','r','implementation','running')")
                db.execute("INSERT INTO attempts VALUES ('old','r','s','fake','running',8,NULL,NULL)")
                db.execute("INSERT INTO budget_reservations(reservation_id,run_id,step_id,attempt_id,reserved_tokens,state) VALUES ('b','r','s','old',100,'held')")
                db.execute("UPDATE attempts SET state='failed',effect_certainty='confirmed',failure_cause='product'")
                db.execute("UPDATE budget_reservations SET state='settled',observed_tokens=7")
                db.execute("UPDATE runs SET state='needs_repair',revision=2")
                db.execute("UPDATE step_executions SET state='retryable'")
            migrate(db)
            self.assertEqual(db.execute('SELECT state,revision,fence FROM runs').fetchone(),('needs_repair',2,9))
            self.assertEqual(db.execute('SELECT state,fence FROM attempts').fetchone(),('failed',9))
            self.assertEqual(db.execute('SELECT charged FROM run_charged_tokens').fetchone()[0],7)
            self.assertEqual(db.execute('PRAGMA foreign_key_check').fetchall(),[])
        finally: db.close()

    def test_forward_migration_quiescent_preserves_data(self):
        db=connect(Path(self.temp.name)/'legacy.db')
        try:
            seed(db,migrate_now=False)
            migrate(db)
            self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],2)
            self.assertEqual(db.execute('SELECT state,revision,fence FROM runs').fetchone(),('ready',0,1))
            self.assertEqual(db.execute('PRAGMA foreign_key_check').fetchall(),[])
        finally: db.close()

    def test_forward_migration_refuses_unresolved_legacy_atomically(self):
        db=connect(Path(self.temp.name)/'legacy-active.db')
        try:
            seed(db,migrate_now=False)
            with db: db.execute("UPDATE runs SET state='running',revision=1")
            with self.assertRaises(sqlite3.IntegrityError): migrate(db)
            self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],1)
            self.assertEqual(db.execute('SELECT state FROM runs').fetchone()[0],'running')
            self.assertIsNone(db.execute("SELECT name FROM sqlite_master WHERE name='verification_runs'").fetchone())
        finally: db.close()

if __name__=='__main__': unittest.main(verbosity=2)
