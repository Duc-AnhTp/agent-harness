"""V5 maintenance conformance: real SQLite transactions, shared Rust queries.

Owner attestation here is synthetic-only. No native billing or process proof.
Older migration suites remain unchanged and run independently.
"""
import concurrent.futures
import json
import sqlite3
import tempfile
import threading
import unittest
from pathlib import Path

from benchmark_sql_path import configure, transaction, q, event
from test_correctness import ROOT, QUERIES, connect, seed, POLICY, OTHER_POLICY, CONTRACT, MANIFEST
from test_audit_runtime import migrate_v3, start, claim as claim_builder, observe, EXPECTED
from test_verification_dispatch import migrate_v4, reserve_and_claim, prepare_frozen, finish, rotate

V5 = (ROOT / 'migrations/0005_maintenance.sql').read_text(encoding='utf-8')


def migrate_v5(db):
    try:
        db.executescript('BEGIN IMMEDIATE;\n' + V5 + '\nPRAGMA user_version=5;\nCOMMIT;')
    except sqlite3.DatabaseError:
        db.rollback()
        raise


def abandon(db, owner='owner', policy=POLICY, revision=1, fence=2):
    q(db, 'ABANDON_BUILDER', ('a', revision, fence, owner, policy, 'unused dispatch reservation'))
    q(db, 'FAIL_ATTEMPT', ('failed', 'infrastructure', 'no_effect', 'a'))
    q(db, 'SETTLE_BUDGET', (0, 'settled', 'a', 'r'))
    q(db, 'TRANSITION_RUN', ('blocked', 'r', revision, fence))
    q(db, 'TRANSITION_SCOPED_STEP', ('blocked', 's', 'r'))
    q(db, 'RECORD_ABANDONED_BUILDER_RETRY', ('a',))
    event(db, 'r', 'builder_abandoned_before_claim')


def settle(db, *, attempt=None, verification='v', revision=4, fence=2, owner='owner', policy=POLICY, final=4, run='r'):
    q(db, 'RECORD_SYNTHETIC_SETTLEMENT', (run, attempt, verification, revision, fence, owner, policy, final, 'synthetic fixture counter recovered'))
    q(db, 'BUMP_RUN_REVISION', (run, revision, fence))
    event(db, run, 'synthetic_usage_attested')


def accepted_unknown(db, observed=None):
    prepare_frozen(db)
    with transaction(db): reserve_and_claim(db)
    with transaction(db):
        evidence = observe(db, actual=EXPECTED, result='passed')
        q(db, 'INSERT_DECISION', ('d', 'r', 'c', CONTRACT, 'accepted', json.dumps([evidence]), '[]', 'v'))
        # Historical observed usage may be a lower bound, not a final total.
        if observed is None:
            finish(db, state='accepted', run_state='accepted', observed=None)
        else:
            db.execute("UPDATE verification_runs SET state='accepted',observed_tokens=?,budget_state='unknown',report_json='{}' WHERE verification_id='v'", (observed,))
            q(db, 'TRANSITION_RUN', ('accepted', 'r', 3, 2))
            event(db, 'r', 'acceptance_decided')


def builder_terminal_unknown(db):
    with transaction(db): start(db)
    with transaction(db): claim_builder(db)
    with transaction(db):
        q(db, 'COMPLETE_ATTEMPT', ('a',))
        q(db, 'INSERT_CANDIDATE', ('c', 'r', 's', 'a', CONTRACT, MANIFEST, '{}'))
        q(db, 'SETTLE_BUDGET', (7, 'unknown', 'a', 'r'))
        q(db, 'AWAIT_VERIFICATION', ('c', 'r', 1, 2))
        q(db, 'COMPLETE_STEP', ('s', 'r'))
        event(db, 'r', 'candidate_frozen')


class MaintenanceTests(unittest.TestCase):
    def setup_case(self, upgrade=True):
        tmp = tempfile.TemporaryDirectory(); self.addCleanup(tmp.cleanup)
        path = Path(tmp.name) / 'state.sqlite3'
        db = connect(path); self.addCleanup(db.close); configure(db)
        seed(db, expected=EXPECTED); migrate_v3(db); migrate_v4(db)
        if upgrade: migrate_v5(db)
        return db, path

    def view(self, db):
        return db.execute('SELECT state,revision,fence,current_candidate_id FROM runs WHERE run_id=\'r\'').fetchone()

    def charged(self, db):
        return db.execute("SELECT COALESCE((SELECT charged FROM run_charged_tokens WHERE run_id='r'),0)").fetchone()[0]

    def count(self, db, table):
        return db.execute(f'SELECT count(*) FROM {table}').fetchone()[0]

    def start(self, db):
        with transaction(db): start(db)

    def test_abandonment_after_lost_reservation_ack_and_reopen(self):
        db,path=self.setup_case(); self.start(db)
        other=connect(path)
        try:
            configure(other)
            with transaction(other): abandon(other)
        finally: other.close()
        self.assertEqual(self.view(db), ('blocked',2,2,None))
        self.assertEqual(self.charged(db),0)
        self.assertEqual(db.execute('SELECT state,failure_cause,effect_certainty FROM attempts').fetchone(),('failed','infrastructure','no_effect'))
        self.assertEqual(db.execute('SELECT action,certainty,status FROM recovery_directives').fetchone(),('retry_after_backoff','no_effect','pending'))
        with self.assertRaises(sqlite3.IntegrityError), transaction(db): claim_builder(db)

    def test_abandonment_does_not_reset_attempt_limit_or_epoch(self):
        db,_=self.setup_case(); self.start(db)
        with transaction(db): abandon(db)
        with transaction(db):
            db.execute("UPDATE recovery_directives SET status='acknowledged' WHERE attempt_id='a'")
            q(db,'TRANSITION_RUN',('ready','r',2,2))
        with transaction(db):
            q(db,'START_RUN',('r',3,2)); q(db,'START_STEP',('s','r'))
            q(db,'INSERT_ATTEMPT',('a2','r','s','fake',3))
            db.execute('INSERT INTO attempt_authorizations VALUES (?,?,?,?)',('a2',POLICY,'owner','synthetic'))
            q(db,'RESERVE_BUDGET',('a2','r','s',100))
        self.assertEqual(self.view(db),('running',4,3,None))
        self.assertEqual(self.count(db,'attempts'),2)
        self.assertEqual(self.charged(db),100)

    def test_claimed_builder_cannot_be_abandoned(self):
        db,_=self.setup_case(); self.start(db)
        with transaction(db): claim_builder(db)
        with self.assertRaisesRegex(sqlite3.IntegrityError,'unclaimed builder'), transaction(db): abandon(db)
        self.assertEqual(self.view(db),('running',1,2,None)); self.assertEqual(self.charged(db),100)

    def test_wrong_owner_stale_revision_epoch_and_policy_rejected(self):
        db,_=self.setup_case(); self.start(db)
        for params in ({'owner':'outsider'},{'revision':0},{'fence':1},{'policy':OTHER_POLICY}):
            with self.subTest(params=params), self.assertRaises(sqlite3.IntegrityError), transaction(db): abandon(db,**params)
        self.assertEqual(self.count(db,'builder_abandonments'),0)

    def test_current_owner_can_abandon_after_policy_rotation(self):
        db,_=self.setup_case(); self.start(db)
        with transaction(db): rotate(db)
        with self.assertRaises(sqlite3.IntegrityError), transaction(db): abandon(db)
        with transaction(db): abandon(db,owner='new-owner',policy=OTHER_POLICY)
        self.assertEqual(self.charged(db),0)
        self.assertEqual(db.execute('SELECT principal,policy_digest FROM builder_abandonments').fetchone(),('new-owner',OTHER_POLICY))

    def test_claim_abandon_contention_has_one_winner(self):
        db,path=self.setup_case(); self.start(db)
        barrier=threading.Barrier(2)
        def worker(action):
            c=connect(path)
            try:
                configure(c); barrier.wait(timeout=5)
                with transaction(c): action(c)
                return True
            except sqlite3.IntegrityError: return False
            finally: c.close()
        with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
            a=pool.submit(worker,abandon); b=pool.submit(worker,claim_builder)
            self.assertEqual(sum([a.result(timeout=15),b.result(timeout=15)]),1)
        self.assertEqual(self.count(db,'builder_abandonments')+self.count(db,'dispatch_claims'),1)

    def test_abandonment_journal_failure_rolls_back_all(self):
        db,_=self.setup_case(); self.start(db)
        with transaction(db): db.execute("CREATE TRIGGER injected BEFORE INSERT ON events WHEN NEW.event_type='builder_abandoned_before_claim' BEGIN SELECT RAISE(ABORT,'injected'); END")
        with self.assertRaisesRegex(sqlite3.IntegrityError,'injected'), transaction(db): abandon(db)
        self.assertEqual(self.view(db),('running',1,2,None)); self.assertEqual(self.charged(db),100)
        self.assertEqual(self.count(db,'builder_abandonments'),0); self.assertEqual(self.count(db,'recovery_directives'),0)
        with transaction(db): claim_builder(db)

    def test_terminal_qa_unknown_settles_without_mutating_acceptance(self):
        db,path=self.setup_case(); accepted_unknown(db)
        before=db.execute('SELECT * FROM acceptance_decisions').fetchall()
        qa=db.execute('SELECT * FROM verification_runs').fetchall()
        self.assertEqual(self.charged(db),30)
        with transaction(db): settle(db)
        self.assertEqual(self.view(db),('accepted',5,2,'c')); self.assertEqual(self.charged(db),14)
        self.assertEqual(db.execute('SELECT * FROM acceptance_decisions').fetchall(),before)
        self.assertEqual(db.execute('SELECT * FROM verification_runs').fetchall(),qa)
        other=connect(path)
        try: self.assertEqual(self.charged(other),14)
        finally: other.close()

    def test_terminal_builder_unknown_settlement_does_not_change_execution(self):
        db,_=self.setup_case(); builder_terminal_unknown(db)
        old=db.execute('SELECT * FROM attempts').fetchall()
        self.assertEqual(self.charged(db),100)
        with transaction(db): settle(db,attempt='a',verification=None,revision=2,final=8)
        self.assertEqual(self.charged(db),8)
        self.assertEqual(self.view(db),('awaiting_verification',3,2,'c'))
        self.assertEqual(db.execute('SELECT * FROM attempts').fetchall(),old)
        self.assertEqual(db.execute('SELECT state,observed_tokens FROM budget_reservations').fetchone(),('unknown',7))

    def test_qa_actual_cannot_be_below_observed_lower_bound(self):
        db,_=self.setup_case(); accepted_unknown(db,observed=9)
        with self.assertRaisesRegex(sqlite3.IntegrityError,'non-regressing usage'), transaction(db): settle(db,final=8)
        with transaction(db): settle(db,final=9)
        self.assertEqual(self.charged(db),19)

    def test_builder_actual_cannot_be_below_observed_lower_bound(self):
        db,_=self.setup_case(); builder_terminal_unknown(db)
        with self.assertRaisesRegex(sqlite3.IntegrityError,'non-regressing usage'), transaction(db): settle(db,attempt='a',verification=None,revision=2,final=6)
        self.assertEqual(self.charged(db),100)

    def test_qa_actual_over_reservation_is_not_truncated(self):
        db,_=self.setup_case(); accepted_unknown(db)
        with transaction(db): settle(db,final=2000)
        self.assertEqual(self.charged(db),2010)

    def test_duplicate_settlement_and_stale_revision_are_rejected(self):
        db,_=self.setup_case(); accepted_unknown(db)
        with transaction(db): settle(db)
        for revision in (4,5):
            with self.assertRaises(sqlite3.IntegrityError), transaction(db): settle(db,revision=revision,final=5)
        self.assertEqual(self.charged(db),14); self.assertEqual(self.count(db,'synthetic_usage_settlements'),1)

    def test_settlement_owner_policy_scope_and_epoch_checked(self):
        db,_=self.setup_case(); accepted_unknown(db)
        for args in ({'owner':'outsider'},{'policy':OTHER_POLICY},{'revision':3},{'fence':1},{'run':'wrong-run'}, {'verification':'wrong-qa'}):
            with self.subTest(args=args), self.assertRaises(sqlite3.IntegrityError), transaction(db): settle(db,**args)
        self.assertEqual(self.charged(db),30)

    def test_settlement_uses_current_not_historical_policy(self):
        db,_=self.setup_case(); accepted_unknown(db)
        with transaction(db): rotate(db)
        with self.assertRaises(sqlite3.IntegrityError), transaction(db): settle(db)
        with transaction(db): settle(db,owner='new-owner',policy=OTHER_POLICY)
        self.assertEqual(self.charged(db),14)

    def test_unresolved_execution_does_not_release_budget(self):
        db,_=self.setup_case(); prepare_frozen(db)
        with transaction(db): reserve_and_claim(db)
        with transaction(db): finish(db,state='outcome_unknown',run_state='outcome_unknown',observed=None)
        with self.assertRaises(sqlite3.IntegrityError), transaction(db): settle(db)
        self.assertEqual(self.charged(db),30); self.assertEqual(self.view(db)[0],'outcome_unknown')

    def test_no_settlement_while_verification_owns_run(self):
        db,_=self.setup_case(); builder_terminal_unknown(db)
        with transaction(db): reserve_and_claim(db)
        with self.assertRaises(sqlite3.IntegrityError), transaction(db): settle(db,attempt='a',verification=None,revision=3,final=8)
        self.assertEqual(self.charged(db),120)

    def test_receipt_immutable_even_replace(self):
        db,_=self.setup_case(); accepted_unknown(db)
        with transaction(db): settle(db)
        for sql in ('DELETE FROM synthetic_usage_settlements','UPDATE synthetic_usage_settlements SET final_tokens=0'):
            with self.subTest(sql=sql), self.assertRaisesRegex(sqlite3.IntegrityError,'immutable settlement'), transaction(db): db.execute(sql)
        # Supply the CURRENT revision so the stale-revision guard cannot mask
        # the DELETE trigger during REPLACE. Recursive triggers are enabled.
        with self.assertRaisesRegex(sqlite3.IntegrityError,'immutable settlement'), transaction(db):
            db.execute(QUERIES['RECORD_SYNTHETIC_SETTLEMENT'].replace('INSERT INTO','INSERT OR REPLACE INTO',1),('r',None,'v',5,2,'owner',POLICY,3,'attempted replacement'))
        self.assertEqual(self.charged(db),14)

    def test_settlement_journal_failure_rolls_back_record_and_revision(self):
        db,_=self.setup_case(); accepted_unknown(db)
        with transaction(db): db.execute("CREATE TRIGGER injected BEFORE INSERT ON events WHEN NEW.event_type='synthetic_usage_attested' BEGIN SELECT RAISE(ABORT,'injected'); END")
        with self.assertRaisesRegex(sqlite3.IntegrityError,'injected'), transaction(db): settle(db)
        self.assertEqual(self.view(db),('accepted',4,2,'c')); self.assertEqual(self.charged(db),30)
        self.assertEqual(self.count(db,'synthetic_usage_settlements'),0)

    def test_forward_migration_keeps_legacy_v4_history_and_charge(self):
        db,_=self.setup_case(upgrade=False); accepted_unknown(db)
        before=db.execute('SELECT * FROM verification_runs').fetchall()
        self.assertEqual(self.charged(db),30)
        migrate_v5(db)
        self.assertEqual(db.execute('PRAGMA user_version').fetchone(),(5,))
        self.assertEqual(db.execute('PRAGMA foreign_key_check').fetchall(),[])
        self.assertEqual(db.execute('SELECT * FROM verification_runs').fetchall(),before)
        self.assertEqual(self.charged(db),30)
        with transaction(db): settle(db)
        self.assertEqual(self.charged(db),14)

    def test_token_aggregate_overflow_is_rejected_before_commit(self):
        db,_=self.setup_case(); accepted_unknown(db)
        with self.assertRaisesRegex(sqlite3.IntegrityError,'overflow'), transaction(db): settle(db,final=2**63-1)
        self.assertEqual(self.charged(db),30)
        self.assertEqual(self.count(db,'synthetic_usage_settlements'),0)

    def test_existing_other_run_cannot_settle_qa(self):
        db,_=self.setup_case(); accepted_unknown(db)
        with transaction(db): q(db,'INSERT_RUN',('other','p','task',1,CONTRACT,POLICY,1000))
        with self.assertRaises(sqlite3.IntegrityError), transaction(db): settle(db,run='other',revision=0,fence=1)
        self.assertEqual(self.charged(db),30)
        self.assertEqual(db.execute("SELECT charged FROM run_charged_tokens WHERE run_id='other'").fetchone(),(0,))

    def test_native_builder_cannot_use_synthetic_attestation(self):
        # Deliberate SQL-only historical fixture: native dispatch remains
        # disabled by the Rust supervisor boundary. Do not enable it for test.
        db,_=self.setup_case()
        with transaction(db):
            q(db,'START_RUN',('r',0,1)); q(db,'START_STEP',('s','r'))
            q(db,'INSERT_ATTEMPT',('a','r','s','fake',2))
            db.execute('INSERT INTO attempt_authorizations VALUES (?,?,?,?)',('a',POLICY,'owner','user_process'))
            q(db,'RESERVE_BUDGET',('a','r','s',100))
            claim_builder(db)
            q(db,'FAIL_ATTEMPT',('failed','infrastructure','confirmed','a'))
            q(db,'SETTLE_BUDGET',(7,'unknown','a','r'))
            q(db,'TRANSITION_RUN',('blocked','r',1,2))
            q(db,'TRANSITION_SCOPED_STEP',('blocked','s','r'))
        with self.assertRaisesRegex(sqlite3.IntegrityError,'terminal synthetic builder'), transaction(db): settle(db,attempt='a',verification=None,revision=2,final=8)
        self.assertEqual(self.charged(db),100)

    def test_over_budget_terminal_actual_blocks_next_reservation(self):
        db,_=self.setup_case(); builder_terminal_unknown(db)
        with transaction(db): settle(db,attempt='a',verification=None,revision=2,final=1100)
        self.assertEqual(self.charged(db),1100)
        with self.assertRaisesRegex(sqlite3.IntegrityError,'budget exceeded'), transaction(db):
            db.execute("INSERT INTO verification_runs(verification_id,candidate_id,run_id,contract_digest,verifier_execution_id,verifier_profile,policy_digest,state,reserved_tokens,budget_state) VALUES(?,?,?,?,?,?,?,'running',?,'held')",('v','c','r',CONTRACT,'exec','synthetic',POLICY,20))
        self.assertEqual(self.count(db,'verification_runs'),0)

    def test_budget_query_has_scoped_indexes(self):
        db,_=self.setup_case(); accepted_unknown(db)
        plan='\n'.join(r[3] for r in db.execute("EXPLAIN QUERY PLAN SELECT COALESCE((SELECT charged FROM run_charged_tokens WHERE run_id='r'),0)"))
        self.assertIn('budget_reservations_by_run',plan)
        self.assertIn('verification_runs_by_run',plan)
        self.assertEqual(self.charged(db),30)


if __name__=='__main__': unittest.main(verbosity=2)
