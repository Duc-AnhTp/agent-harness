"""V8 cross-lifecycle SQLite regressions (actual migration, adapter SQL).

No Rust execution or OS teardown is inferred by these tests. Historical V7
state is retained; stranded V7 runs are blocked, never silently repaired.
"""
import json
import sqlite3
import tempfile
import unittest
from pathlib import Path

from benchmark_sql_path import configure, transaction, q, event
from test_correctness import ROOT, POLICY, OTHER_POLICY, CONTRACT, connect, seed
from test_audit_runtime import migrate_v3
from test_verification_dispatch import migrate_v4, prepare_frozen, rotate, abandon as abandon_qa
from test_maintenance import migrate_v5, abandon as abandon_builder
from test_accounting_invariants import migrate_v6


def migrate(db, version):
    path, = (ROOT / 'migrations').glob(f'{version:04d}_*.sql')
    try:
        db.executescript('BEGIN IMMEDIATE;\n' + path.read_text(encoding='utf-8') +
                         f'\nPRAGMA user_version={version};\nCOMMIT;')
    except sqlite3.DatabaseError:
        db.rollback()
        raise


def prepare(db, role):
    if role == 'builder':
        with transaction(db):
            q(db, 'START_RUN', ('r', 0, 1))
            q(db, 'START_STEP', ('s', 'r'))
            q(db, 'INSERT_ATTEMPT', ('a', 'r', 's', 'native-fixture', 2))
            db.execute('INSERT INTO attempt_authorizations VALUES (?,?,?,?)', ('a', POLICY, 'owner', 'user_process'))
            q(db, 'RESERVE_BUDGET', ('a', 'r', 's', 100))
            event(db, 'r', 'attempt_reserved')
        attempt, verification, rev, profile, meter, engine = 'a', None, 1, 'controlled-fixture', 'fixture', 'native-fixture'
    else:
        prepare_frozen(db)
        with transaction(db):
            q(db, 'TRANSITION_RUN', ('awaiting_verification', 'r', 2, 2))
            db.execute("INSERT INTO verification_runs(verification_id,candidate_id,run_id,contract_digest,verifier_execution_id,verifier_profile,policy_digest,state,reserved_tokens,budget_state) VALUES(?,?,?,?,?,?,?,'running',?,'held')", ('v','c','r',CONTRACT,'verify-exec','native-checker-controlled',POLICY,20))
        attempt, verification, rev, profile, meter, engine = None, 'v', 3, 'native-checker-controlled', 'checker', 'native-checker'
    binding = json.dumps({'engine':engine, 'workspace':'fixture-workspace', 'auth_profile':'fixture-account', 'engine_version':'1'})
    with transaction(db):
        db.execute("INSERT INTO native_operations(operation_id,run_id,attempt_id,verification_id,role,revision,fence,principal,policy_digest,request_digest,workspace_digest,binding_json,profile,boundary,metering) VALUES('op','r',?,?,?,?,2,'owner',?,?,?,?,?,'user_process',?)",
                   (attempt,verification,role,rev,POLICY,'1'*64,'2'*64,binding,profile,meter))


def claim(db, role):
    if role == 'builder':
        db.execute('INSERT INTO dispatch_claims VALUES (?,?,?,?,?,?,?)', ('a','native-fixture','fixture-account','fixture-workspace','1','builder',POLICY))
    else:
        q(db, 'CLAIM_VERIFICATION', ('v',3,2,'owner',POLICY))
    db.execute("UPDATE native_operations SET state='claimed' WHERE operation_id='op'")


def state(db, role):
    budget = db.execute('SELECT state,observed_tokens FROM budget_reservations').fetchone() if role == 'builder' else db.execute('SELECT budget_state,observed_tokens FROM verification_runs').fetchone()
    return (db.execute('SELECT state,revision,fence FROM runs').fetchone(),
            db.execute('SELECT state,policy_digest,teardown_confirmed,usage_complete,observed_tokens FROM native_operations').fetchone(),budget,
            db.execute('SELECT count(*) FROM attempts').fetchone()[0],db.execute('SELECT count(*) FROM verification_runs').fetchone()[0])


def initialize_case(db, role='builder', upgrade=True, claimed=False, running=False):
    """Shared SQL fixture for lifecycle and real-process component tests."""
    configure(db); seed(db); migrate_v3(db); migrate_v4(db); migrate_v5(db); migrate_v6(db); migrate(db, 7)
    prepare(db, role)
    if claimed or running:
        with transaction(db): claim(db, role)
    if running:
        with transaction(db):
            db.execute("INSERT INTO native_observations VALUES('op','running',1,'running',?)", (json.dumps({'process_identity':'fixture:pid:group'}),))
            db.execute("UPDATE native_operations SET state='running',process_identity='fixture:pid:group'")
    if upgrade: migrate(db, 8)


class NativeLifecycleTests(unittest.TestCase):
    def case(self, role='builder', upgrade=True, claimed=False, running=False):
        tmp = tempfile.TemporaryDirectory(); self.addCleanup(tmp.cleanup)
        db = connect(Path(tmp.name) / 'state.db'); self.addCleanup(db.close)
        initialize_case(db, role, upgrade, claimed, running)
        return db

    def rejected(self, db, role, action, match):
        before = state(db,role)
        with self.assertRaisesRegex(sqlite3.IntegrityError, match), transaction(db): action()
        self.assertEqual(before,state(db,role))

    def test_v7_reproduces_failure_bypass_and_v8_blocks_replacement_of_stranded_owner(self):
        db = self.case(upgrade=False, running=True)
        with transaction(db):
            q(db,'FAIL_ATTEMPT',('failed','product','confirmed','a'))
            q(db,'SETTLE_BUDGET',(None,'unknown','a','r'))
            q(db,'TRANSITION_RUN',('needs_repair','r',1,2))
            q(db,'TRANSITION_SCOPED_STEP',('retryable','s','r'))
        self.assertEqual(state(db,'builder')[0],('needs_repair',2,2))
        before = state(db,'builder'); migrate(db,8); self.assertEqual(before,state(db,'builder'))
        self.rejected(db,'builder',lambda:q(db,'START_RUN',('r',2,2)),'unresolved native operation')

    def test_existing_v7_replacement_intent_cannot_claim_after_upgrade(self):
        db = self.case(upgrade=False,running=True)
        with transaction(db):
            q(db,'FAIL_ATTEMPT',('failed','product','confirmed','a'))
            q(db,'SETTLE_BUDGET',(None,'unknown','a','r'))
            q(db,'TRANSITION_RUN',('needs_repair','r',1,2))
            q(db,'TRANSITION_SCOPED_STEP',('retryable','s','r'))
            q(db,'START_RUN',('r',2,2));q(db,'START_STEP',('s','r'))
            q(db,'INSERT_ATTEMPT',('a2','r','s','native-fixture',3))
            db.execute('INSERT INTO attempt_authorizations VALUES (?,?,?,?)',('a2',POLICY,'owner','user_process'))
            q(db,'RESERVE_BUDGET',('a2','r','s',100))
            db.execute("INSERT INTO native_operations(operation_id,run_id,attempt_id,role,revision,fence,principal,policy_digest,request_digest,workspace_digest,binding_json,profile,boundary,metering) SELECT 'op2',run_id,'a2',role,3,3,principal,policy_digest,request_digest,workspace_digest,binding_json,profile,boundary,metering FROM native_operations WHERE operation_id='op'")
        migrate(db,8)
        before = db.execute('SELECT operation_id,state FROM native_operations ORDER BY operation_id').fetchall()
        with self.assertRaisesRegex(sqlite3.IntegrityError,'replacement builder claim'),transaction(db):
            db.execute('INSERT INTO dispatch_claims VALUES (?,?,?,?,?,?,?)',('a2','native-fixture','fixture-account','fixture-workspace','1','builder',POLICY))
        self.assertEqual(db.execute('SELECT operation_id,state FROM native_operations ORDER BY operation_id').fetchall(),before)
        self.assertEqual(db.execute('SELECT attempt_id FROM dispatch_claims').fetchall(),[('a',)])

    def test_claim_projection_without_claim_and_unknown_before_claim_rejected(self):
        for role in ('builder','verification'):
            with self.subTest(role=role):
                db = self.case(role)
                self.rejected(db,role,lambda:db.execute("UPDATE native_operations SET state='claimed'"),'matching durable claim')
                self.rejected(db,role,lambda:db.execute("UPDATE native_operations SET state='unknown'"),'claim before observation')
                with transaction(db): claim(db,role)
                self.assertEqual(state(db,role)[1][0],'claimed')

    def test_failure_cancel_and_unknown_cannot_fence_running_native_builder(self):
        db = self.case(running=True)
        for new,cause,certainty in [('failed','product','confirmed'),('cancelled','cancelled','no_effect'),('outcome_unknown','timeout','unknown')]:
            with self.subTest(new=new): self.rejected(db,'builder',lambda:q(db,'FAIL_ATTEMPT',(new,cause,certainty,'a')),'close native builder')

    def test_run_revision_and_step_cannot_advance_on_claim_or_unknown(self):
        db = self.case(claimed=True)
        self.rejected(db,'builder',lambda:q(db,'BUMP_RUN_REVISION',('r',1,2)),'unresolved native operation')
        with transaction(db): db.execute("UPDATE native_operations SET state='unknown',quarantined=1")
        self.rejected(db,'builder',lambda:q(db,'TRANSITION_RUN',('cancelled','r',1,2)),'unresolved native operation')
        self.rejected(db,'builder',lambda:q(db,'TRANSITION_SCOPED_STEP',('retryable','s','r')),'unresolved native operation')

    def test_reservation_cannot_be_released_or_changed_to_unknown_while_running(self):
        db = self.case(running=True)
        self.rejected(db,'builder',lambda:q(db,'SETTLE_BUDGET',(None,'unknown','a','r')),'preserve unresolved native builder')

    def test_verification_interrupt_cannot_advance_or_release_checker(self):
        db = self.case('verification',running=True)
        self.rejected(db,'verification',lambda:db.execute("UPDATE verification_runs SET state='outcome_unknown' WHERE verification_id='v'"),'close native checker')
        self.rejected(db,'verification',lambda:db.execute("UPDATE verification_runs SET budget_state='unknown' WHERE verification_id='v'"),'preserve unresolved native checker')

    def test_v7_reproduces_stale_policy_abandonment_failure(self):
        db = self.case(upgrade=False)
        with transaction(db): rotate(db,owner='owner')
        self.rejected(db,'builder',lambda:abandon_builder(db,policy=OTHER_POLICY),'stale native owner')

    def test_current_owner_after_rotation_can_abandon_only_unclaimed_builder(self):
        for current in ('owner','new-owner'):
            with self.subTest(current=current):
                db = self.case()
                with transaction(db): rotate(db,owner=current)
                with transaction(db): abandon_builder(db,owner=current,policy=OTHER_POLICY)
                self.assertEqual(state(db,'builder')[0],('blocked',2,2))
                self.assertEqual(state(db,'builder')[1],('abandoned',POLICY,0,0,None))
                self.assertEqual(state(db,'builder')[2],('settled',0))
                self.assertEqual(db.execute('SELECT count(*) FROM dispatch_claims').fetchone()[0],0)
                self.assertEqual(db.execute('SELECT principal,policy_digest FROM builder_abandonments').fetchone(),(current,OTHER_POLICY))
                self.rejected(db,'builder',lambda:claim(db,'builder'),'abandoned|current|prepared')

    def test_current_owner_after_rotation_can_abandon_unclaimed_checker(self):
        db = self.case('verification')
        with transaction(db): rotate(db,owner='new-owner')
        with transaction(db): abandon_qa(db,owner='new-owner',policy=OTHER_POLICY)
        self.assertEqual(state(db,'verification')[0],('blocked',4,2))
        self.assertEqual(state(db,'verification')[1],('abandoned',POLICY,0,0,None))
        self.assertEqual(state(db,'verification')[2],('settled',0))

    def test_old_owner_cannot_cleanup_after_rotation(self):
        for role,abandon in [('builder',abandon_builder),('verification',abandon_qa)]:
            with self.subTest(role=role):
                db = self.case(role)
                with transaction(db): rotate(db,owner='new-owner')
                self.rejected(db,role,lambda:abandon(db,owner='owner',policy=OTHER_POLICY),'current unclaimed')

    def test_claimed_operation_cannot_be_abandoned_even_by_current_owner(self):
        for role,abandon in [('builder',abandon_builder),('verification',abandon_qa)]:
            with self.subTest(role=role):
                db = self.case(role,claimed=True)
                with transaction(db): rotate(db,owner='new-owner')
                self.rejected(db,role,lambda:abandon(db,owner='new-owner',policy=OTHER_POLICY),'current unclaimed')
                self.rejected(db,role,lambda:db.execute("UPDATE native_operations SET state='abandoned'"),'cannot replay or abandon')

    def test_direct_unclaimed_abandon_requires_receipt(self):
        db = self.case()
        self.rejected(db,'builder',lambda:db.execute("UPDATE native_operations SET state='abandoned'"),'durable no-claim proof')

    def test_normal_preclaim_abandonment_and_no_fake_observations(self):
        db = self.case()
        with transaction(db): abandon_builder(db)
        self.assertEqual(state(db,'builder')[1][0],'abandoned')
        self.rejected(db,'builder',lambda:db.execute("INSERT INTO native_observations VALUES('op','invented',1,'unknown','{}')"),'abandoned native operation')
        self.assertEqual(db.execute('SELECT count(*) FROM native_observations').fetchone()[0],0)

    def test_partial_usage_can_be_observed_while_reservation_remains_held(self):
        db = self.case(running=True)
        with transaction(db): db.execute("UPDATE budget_reservations SET observed_tokens=9 WHERE attempt_id='a'")
        self.assertEqual(state(db,'builder')[2],('held',9))


if __name__ == '__main__':
    unittest.main(verbosity=2)
