"""V4 SQLite claim/abandonment conformance. Uses production query constants.

Tests actual SQLite files and independent connections, not Rust execution or
OS containment. Older schema suites continue to run on their own migrations.
"""
import concurrent.futures
import json
import os
import subprocess
import sys
import sqlite3
import tempfile
import threading
import unittest
from pathlib import Path

from benchmark_sql_path import configure, transaction, q, event
from test_correctness import (ROOT, QUERIES, connect, seed, POLICY, OTHER_POLICY,
                              CONTRACT, MANIFEST, ARTIFACT, ARTIFACT_BYTES, CHECKER, COVERAGE)
from test_audit_runtime import migrate_v3, freeze_and_qa, observe, reject, EXPECTED, start, claim as claim_builder

V4 = (ROOT / 'migrations/0004_verification_dispatch.sql').read_text(encoding='utf-8')


def migrate_v4(db):
    try:
        db.executescript('BEGIN IMMEDIATE;\n' + V4 + '\nPRAGMA user_version=4;\nCOMMIT;')
    except sqlite3.DatabaseError:
        db.rollback()
        raise


def claim(db, v='v', revision=3, fence=2, owner='owner', policy=POLICY):
    q(db, 'CLAIM_VERIFICATION', (v, revision, fence, owner, policy))
    event(db,'r','verification_dispatch_claimed')


def abandon(db, v='v', revision=3, fence=2, owner='owner', policy=POLICY):
    q(db, 'ABANDON_VERIFICATION', (v, revision, fence, owner, policy, 'cancelled before claim'))
    finish(db, v=v, state='inconclusive', run_state='blocked', observed=0, revision=revision, fence=fence)


def finish(db, v='v', state='inconclusive', run_state='blocked', observed=4, revision=3, fence=2):
    cur = db.execute('UPDATE verification_runs SET state=?,observed_tokens=?,budget_state=?,report_json=? WHERE verification_id=? AND state=\'running\'',
                     (state, observed, 'unknown' if observed is None else 'settled', '{}', v))
    if cur.rowcount != 1:
        raise RuntimeError('terminal verification must update one row')
    q(db, 'TRANSITION_RUN', (run_state, 'r', revision, fence))
    event(db,'r','verification_incomplete' if state=='inconclusive' else 'acceptance_decided')


def prepare_frozen(db):
    with transaction(db): start(db)
    with transaction(db): claim_builder(db)
    with transaction(db):
        q(db,'COMPLETE_ATTEMPT',('a',)); q(db,'INSERT_CANDIDATE',('c','r','s','a',CONTRACT,MANIFEST,'{}'))
        q(db,'SETTLE_BUDGET',(10,'settled','a','r')); q(db,'AWAIT_VERIFICATION',('c','r',1,2)); q(db,'COMPLETE_STEP',('s','r'))


def reserve_and_claim(db):
    q(db,'TRANSITION_RUN',('awaiting_verification','r',2,2))
    db.execute("INSERT INTO verification_runs(verification_id,candidate_id,run_id,contract_digest,verifier_execution_id,verifier_profile,policy_digest,state,reserved_tokens,budget_state) VALUES(?,?,?,?,?,?,?,'running',?,'held')",('v','c','r',CONTRACT,'verify-exec','synthetic',POLICY,20))
    q(db,'CLAIM_VERIFICATION',('v',3,2,'owner',POLICY))
    event(db,'r','verification_reserved_and_claimed')


def accepted(db, v='v', revision=3):
    evidence = observe(db, actual=EXPECTED, result='passed')
    q(db, 'INSERT_DECISION', ('d','r','c',CONTRACT,'accepted',json.dumps([evidence]),'[]',v))
    finish(db, v=v, state='accepted', run_state='accepted', revision=revision)


def rotate(db, *, owner='new-owner', sandbox=False):
    doc = json.dumps({'owner':owner, 'run_token_limit':1000,
                      'attempt_token_limit':500, 'require_sandbox':sandbox})
    db.execute("INSERT INTO policies VALUES (?, 'p', 2, ?)", (OTHER_POLICY,doc))
    db.execute("UPDATE project_policy_heads SET policy_digest=? WHERE project_id='p'", (OTHER_POLICY,))


class VerificationDispatchTests(unittest.TestCase):
    def setup_case(self, *, upgrade=True, freeze=True):
        temp = tempfile.TemporaryDirectory(); self.addCleanup(temp.cleanup)
        path = Path(temp.name) / 'test.sqlite3'
        db = connect(path); self.addCleanup(db.close)
        configure(db); seed(db,expected=EXPECTED); migrate_v3(db)
        if upgrade:
            migrate_v4(db)
        if freeze:
            freeze_and_qa(db)
        return db, path

    def count(self, db, table):
        # All table names passed by tests are constant, not caller input.
        return db.execute(f'SELECT count(*) FROM {table}').fetchone()[0]

    def test_immediate_reservation_and_claim_commit_together(self):
        db,path=self.setup_case(freeze=False); prepare_frozen(db)
        with transaction(db): reserve_and_claim(db)
        other=connect(path)
        try:
            self.assertEqual(other.execute('SELECT state,revision FROM runs').fetchone(),('awaiting_verification',3))
            self.assertEqual(other.execute('SELECT charged FROM run_charged_tokens').fetchone(),(30,))
            self.assertEqual(other.execute(QUERIES['ASSERT_VERIFICATION_CLAIM'],('v',)).fetchone(),(1,))
            with self.assertRaises(sqlite3.IntegrityError), transaction(other): claim(other)
        finally: other.close()

    def test_immediate_claim_failure_rolls_back_reservation_and_revision(self):
        db,_=self.setup_case(freeze=False); prepare_frozen(db)
        original=db.execute('SELECT state,revision,fence FROM runs').fetchone()
        events=self.count(db,'events')
        with transaction(db):
            db.execute("CREATE TRIGGER inject_claim_failure BEFORE INSERT ON events WHEN NEW.event_type='verification_reserved_and_claimed' BEGIN SELECT RAISE(ABORT,'injected'); END")
        with self.assertRaisesRegex(sqlite3.IntegrityError,'injected'), transaction(db): reserve_and_claim(db)
        self.assertEqual(db.execute('SELECT state,revision,fence FROM runs').fetchone(),original)
        self.assertEqual(self.count(db,'events'),events)
        self.assertEqual(self.count(db,'verification_runs'),0)
        self.assertEqual(self.count(db,'verification_dispatch_claims'),0)
        self.assertEqual(db.execute('SELECT charged FROM run_charged_tokens').fetchone(),(10,))

    def test_unclaimed_cannot_publish_observation(self):
        db, _ = self.setup_case()
        with self.assertRaisesRegex(sqlite3.IntegrityError,'requires current verification claim'), transaction(db):
            observe(db)
        self.assertEqual(self.count(db,'verification_observations'),0)
        self.assertEqual(self.count(db,'artifacts'),0)

    def test_unclaimed_cannot_finish_even_without_decision(self):
        db, _ = self.setup_case()
        with self.assertRaisesRegex(sqlite3.IntegrityError,'requires claim or authorized'), transaction(db):
            finish(db)
        self.assertEqual(db.execute('SELECT state FROM verification_runs').fetchone(),('running',))

    def test_wrong_principal_cannot_claim(self):
        db, _ = self.setup_case()
        with self.assertRaises(sqlite3.IntegrityError), transaction(db):
            claim(db,owner='outsider')
        self.assertEqual(self.count(db,'verification_dispatch_claims'),0)

    def test_stale_revision_and_epoch_cannot_claim(self):
        db, _ = self.setup_case()
        for revision,fence in [(2,2),(3,1),(4,2)]:
            with self.subTest(revision=revision,fence=fence):
                with self.assertRaises(sqlite3.IntegrityError), transaction(db):
                    claim(db,revision=revision,fence=fence)
        self.assertEqual(self.count(db,'verification_dispatch_claims'),0)

    def test_claim_prevents_revision_drift(self):
        db, _ = self.setup_case()
        with transaction(db): claim(db)
        with self.assertRaisesRegex(sqlite3.IntegrityError,'finish current verification'), transaction(db):
            q(db,'TRANSITION_RUN',('awaiting_verification','r',3,2))
        self.assertEqual(db.execute(QUERIES['ASSERT_VERIFICATION_CLAIM'],('v',)).fetchone(),(1,))

    def test_claim_survives_reopen_and_cannot_replay(self):
        db, path = self.setup_case()
        with transaction(db): claim(db)
        other=connect(path)
        try:
            configure(other)
            self.assertEqual(other.execute(QUERIES['ASSERT_VERIFICATION_CLAIM'],('v',)).fetchone(),(1,))
            with self.assertRaises(sqlite3.IntegrityError), transaction(other): claim(other)
            with self.assertRaises(sqlite3.IntegrityError), transaction(other): abandon(other)
        finally: other.close()
        self.assertEqual(self.count(db,'verification_dispatch_claims'),1)
        self.assertEqual(self.count(db,'verification_abandonments'),0)

    def test_claim_cannot_be_deleted_replaced_or_updated(self):
        db, _ = self.setup_case()
        with transaction(db): claim(db)
        for statement in ("DELETE FROM verification_dispatch_claims", "UPDATE verification_dispatch_claims SET run_revision=4", "INSERT OR REPLACE INTO verification_dispatch_claims SELECT * FROM verification_dispatch_claims"):
            with self.subTest(statement=statement):
                with self.assertRaises(sqlite3.IntegrityError), transaction(db): db.execute(statement)
        self.assertEqual(self.count(db,'verification_dispatch_claims'),1)

    def test_claim_allows_real_sql_accepted_path(self):
        db, _ = self.setup_case()
        with transaction(db): claim(db)
        with transaction(db): accepted(db)
        self.assertEqual(db.execute('SELECT state,revision,fence FROM runs').fetchone(),('accepted',4,2))
        self.assertEqual(db.execute('SELECT charged FROM run_charged_tokens').fetchone(),(14,))
        self.assertEqual(self.count(db,'acceptance_decisions'),1)

    def test_claim_allows_verified_rejection(self):
        db, _ = self.setup_case()
        with transaction(db): claim(db)
        with transaction(db):
            e=observe(db); reject(db,[e]); finish(db,state='rejected',run_state='needs_repair')
            q(db,'TRANSITION_SCOPED_STEP',('retryable','s','r'))
        self.assertEqual(db.execute('SELECT state FROM runs').fetchone(),('needs_repair',))
        self.assertEqual(self.count(db,'evidence'),1)

    def test_policy_rotation_prevents_claim_and_current_owner_can_abandon(self):
        db, _ = self.setup_case()
        with transaction(db): rotate(db)
        with self.assertRaises(sqlite3.IntegrityError), transaction(db): claim(db)
        with self.assertRaises(sqlite3.IntegrityError), transaction(db): claim(db,owner='new-owner',policy=OTHER_POLICY)
        with self.assertRaises(sqlite3.IntegrityError), transaction(db): abandon(db)
        with transaction(db): abandon(db,owner='new-owner',policy=OTHER_POLICY)
        self.assertEqual(db.execute('SELECT state FROM runs').fetchone(),('blocked',))
        self.assertEqual(db.execute('SELECT charged FROM run_charged_tokens').fetchone(),(10,))
        self.assertEqual(self.count(db,'verification_dispatch_claims'),0)
        with transaction(db):
            q(db,'TRANSITION_RUN',('awaiting_verification','r',4,2))
            db.execute("INSERT INTO verification_runs(verification_id,candidate_id,run_id,contract_digest,verifier_execution_id,verifier_profile,policy_digest,state,reserved_tokens,budget_state) VALUES('v2','c','r',?,'exec2','synthetic',?,'running',20,'held')",(CONTRACT,OTHER_POLICY))
        with transaction(db): claim(db,'v2',5,2,'new-owner',OTHER_POLICY)
        self.assertEqual(self.count(db,'attempts'),1)
        self.assertEqual(db.execute('SELECT charged FROM run_charged_tokens').fetchone(),(30,))

    def test_policy_rotation_after_claim_blocks_decision_not_inconclusive_record(self):
        db, _ = self.setup_case()
        with transaction(db): claim(db)
        with transaction(db): rotate(db)
        with self.assertRaises(sqlite3.IntegrityError), transaction(db): accepted(db)
        self.assertEqual(self.count(db,'acceptance_decisions'),0)
        with transaction(db): finish(db)
        self.assertEqual(db.execute('SELECT state FROM runs').fetchone(),('blocked',))
        self.assertEqual(db.execute('SELECT charged FROM run_charged_tokens').fetchone(),(14,))

    def test_abandonment_must_settle_zero_no_effect(self):
        db, _ = self.setup_case()
        with self.assertRaises(sqlite3.IntegrityError), transaction(db):
            q(db,'ABANDON_VERIFICATION',('v',3,2,'owner',POLICY,'no effect'))
            finish(db,observed=5)
        self.assertEqual(self.count(db,'verification_abandonments'),0)
        with transaction(db): abandon(db)
        self.assertEqual(db.execute('SELECT observed_tokens,budget_state FROM verification_runs').fetchone(),(0,'settled'))
        with self.assertRaises(sqlite3.IntegrityError), transaction(db): claim(db)

    def test_concurrent_claimers_only_one_commit(self):
        db, path = self.setup_case()
        barrier=threading.Barrier(2)
        def actor(_):
            c=connect(path)
            try:
                configure(c); barrier.wait(timeout=10)
                try:
                    with transaction(c): claim(c)
                    return True
                except sqlite3.IntegrityError: return False
            finally: c.close()
        with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
            results=list(pool.map(actor,range(2)))
        self.assertEqual(sum(results),1)
        self.assertEqual(self.count(db,'verification_dispatch_claims'),1)

    def test_claim_and_abandon_race_only_one_commit(self):
        db, path = self.setup_case()
        barrier=threading.Barrier(2)
        def actor(operation):
            c=connect(path)
            try:
                configure(c); barrier.wait(timeout=10)
                try:
                    with transaction(c): operation(c)
                    return True
                except sqlite3.IntegrityError: return False
            finally: c.close()
        with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
            results=list(pool.map(actor,[claim,abandon]))
        self.assertEqual(sum(results),1)
        self.assertEqual(self.count(db,'verification_dispatch_claims')+self.count(db,'verification_abandonments'),1)
        self.assertIn(db.execute('SELECT state FROM runs').fetchone()[0],['blocked','awaiting_verification'])

    def test_claim_event_failure_rolls_back_claim(self):
        db,_=self.setup_case()
        with transaction(db):
            db.execute("CREATE TRIGGER inject_qa_claim_event_failure BEFORE INSERT ON events WHEN NEW.event_type='verification_dispatch_claimed' BEGIN SELECT RAISE(ABORT,'injected'); END")
        with self.assertRaisesRegex(sqlite3.IntegrityError,'injected'), transaction(db): claim(db)
        self.assertEqual(self.count(db,'verification_dispatch_claims'),0)
        self.assertEqual(db.execute('SELECT state,budget_state FROM verification_runs').fetchone(),('running','held'))

    def test_abrupt_exit_before_claim_commit_rolls_back(self):
        db,path=self.setup_case()
        result=subprocess.run([sys.executable,str(Path(__file__).resolve()),'--crash-child',str(path),'claim-uncommitted'],capture_output=True,timeout=30)
        self.assertEqual(result.returncode,79,result.stderr.decode(errors='replace'))
        self.assertEqual(self.count(db,'verification_dispatch_claims'),0)
        with transaction(db): claim(db)
        self.assertEqual(self.count(db,'verification_dispatch_claims'),1)

    def test_abrupt_exit_after_claim_commit_retains_single_claim(self):
        db,path=self.setup_case()
        result=subprocess.run([sys.executable,str(Path(__file__).resolve()),'--crash-child',str(path),'claim-committed'],capture_output=True,timeout=30)
        self.assertEqual(result.returncode,79,result.stderr.decode(errors='replace'))
        for _ in range(3):
            other=connect(path)
            try:
                self.assertEqual(other.execute(QUERIES['ASSERT_VERIFICATION_CLAIM'],('v',)).fetchone(),(1,))
                with self.assertRaises(sqlite3.IntegrityError), transaction(other): claim(other)
            finally: other.close()
        self.assertEqual(self.count(db,'verification_dispatch_claims'),1)
        self.assertEqual(db.execute('SELECT charged FROM run_charged_tokens').fetchone(),(30,))

    def test_abrupt_exit_during_abandonment_does_not_release_budget(self):
        db,path=self.setup_case()
        result=subprocess.run([sys.executable,str(Path(__file__).resolve()),'--crash-child',str(path),'abandon-uncommitted'],capture_output=True,timeout=30)
        self.assertEqual(result.returncode,79,result.stderr.decode(errors='replace'))
        self.assertEqual(self.count(db,'verification_abandonments'),0)
        self.assertEqual(db.execute('SELECT charged FROM run_charged_tokens').fetchone(),(30,))
        with transaction(db): abandon(db)
        self.assertEqual(db.execute('SELECT charged FROM run_charged_tokens').fetchone(),(10,))

    def test_migration_rejects_active_legacy_qa_without_inventing_claims(self):
        db,_=self.setup_case(upgrade=False)
        with self.assertRaises(sqlite3.IntegrityError): migrate_v4(db)
        self.assertEqual(db.execute('PRAGMA user_version').fetchone(),(3,))
        self.assertEqual(db.execute('SELECT state FROM verification_runs').fetchone(),('running',))
        self.assertIsNone(db.execute("SELECT name FROM sqlite_master WHERE name='verification_dispatch_claims'").fetchone())

    def test_migration_preserves_terminal_qa_without_false_provenance(self):
        db,_=self.setup_case(upgrade=False)
        with transaction(db): accepted(db)
        before=db.execute('SELECT * FROM acceptance_decisions').fetchall()
        migrate_v4(db)
        self.assertEqual(db.execute('PRAGMA user_version').fetchone(),(4,))
        self.assertEqual(db.execute('SELECT * FROM acceptance_decisions').fetchall(),before)
        self.assertEqual(self.count(db,'verification_dispatch_claims'),0)
        self.assertEqual(db.execute('SELECT charged FROM run_charged_tokens').fetchone(),(14,))
        self.assertEqual(db.execute('PRAGMA foreign_key_check').fetchall(),[])

    def test_session_transfer_requires_explicit_authority(self):
        db,_=self.setup_case(freeze=False)
        with transaction(db):
            q(db,'START_RUN',('r',0,1)); q(db,'START_STEP',('s','r')); q(db,'INSERT_ATTEMPT',('a','r','s','fake',2))
            db.execute('INSERT INTO attempt_authorizations VALUES (?,?,?,?)',('a',POLICY,'owner','synthetic'))
            q(db,'RESERVE_BUDGET',('a','r','s',100)); db.execute('INSERT INTO dispatch_claims VALUES (?,?,?,?,?,?,?)',('a','fake','account','workspace','1','builder',POLICY))
            db.execute("INSERT INTO usage_sessions VALUES ('fake','account','p','session',0,'cumulative','a',0,0)")
            db.execute('UPDATE usage_sessions SET input_baseline=10,output_baseline=2')
            q(db,'FAIL_ATTEMPT',('failed','product','confirmed','a')); q(db,'SETTLE_BUDGET',(12,'settled','a','r')); q(db,'TRANSITION_RUN',('needs_repair','r',1,2)); q(db,'TRANSITION_SCOPED_STEP',('retryable','s','r'))
            q(db,'START_RUN',('r',2,2)); q(db,'START_STEP',('s','r')); q(db,'INSERT_ATTEMPT',('a2','r','s','fake',3))
            db.execute('INSERT INTO attempt_authorizations VALUES (?,?,?,?)',('a2',POLICY,'owner','synthetic'))
            q(db,'RESERVE_BUDGET',('a2','r','s',100)); db.execute('INSERT INTO dispatch_claims VALUES (?,?,?,?,?,?,?)',('a2','fake','account','different-workspace','2','builder',POLICY))
        with self.assertRaisesRegex(sqlite3.IntegrityError,'session transfer requires continuation authority'), transaction(db):
            db.execute("UPDATE usage_sessions SET owner_attempt_id='a2'")
        self.assertEqual(db.execute('SELECT owner_attempt_id,input_baseline,output_baseline FROM usage_sessions').fetchone(),('a',10,2))


def crash_child(path, mode):
    db=connect(path); configure(db); db.execute('BEGIN IMMEDIATE')
    if mode in ('claim-uncommitted','claim-committed'):
        claim(db)
        if mode=='claim-committed': db.commit()
    elif mode=='abandon-uncommitted':
        abandon(db)
    else:
        raise ValueError('unknown crash mode')
    os._exit(79)


if __name__ == '__main__':
    if len(sys.argv)==4 and sys.argv[1]=='--crash-child':
        crash_child(sys.argv[2],sys.argv[3])
    else:
        unittest.main(verbosity=2)
