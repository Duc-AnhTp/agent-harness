"""Independent V1 SQL and process-fault tests for round 1.

No Rust runtime, engine, or sandbox claims. The subprocess is a Python SQLite
client using actual adapter SQL. Crash gates exit abruptly without close/Drop.
"""
import concurrent.futures
import json
import os
import sqlite3
import subprocess
import sys
import tempfile
import threading
import unittest
from pathlib import Path

from test_correctness import ROOT, QUERIES, connect, seed, POLICY, CONTRACT, MANIFEST, ARTIFACT, ARTIFACT_BYTES, COVERAGE, CHECKER
from benchmark_sql_path import configure, transaction, q, event

V3 = (ROOT/'migrations/0003_rejection_guard.sql').read_text(encoding='utf-8')
EXPECTED = '{"kind":"exit_code","value":0}'
MISMATCH = '{"kind":"exit_code","value":1}'


def migrate_v3(db):
    try:
        db.executescript('BEGIN IMMEDIATE;\n'+V3+'\nPRAGMA user_version=3;\nCOMMIT;')
    except sqlite3.DatabaseError:
        db.rollback()
        raise


def start(db):
    q(db,'START_RUN',('r',0,1)); q(db,'START_STEP',('s','r'))
    q(db,'INSERT_ATTEMPT',('a','r','s','fake',2))
    db.execute('INSERT INTO attempt_authorizations VALUES (?,?,?,?)',('a',POLICY,'owner','synthetic'))
    q(db,'RESERVE_BUDGET',('a','r','s',100)); event(db,'r','dispatch_intent')


def claim(db):
    db.execute('INSERT INTO dispatch_claims VALUES (?,?,?,?,?,?,?)',('a','fake','account','workspace','1','builder',POLICY))
    event(db,'r','dispatch_claimed')


def freeze_and_qa(db):
    with transaction(db): start(db)
    with transaction(db): claim(db)
    with transaction(db):
        q(db,'COMPLETE_ATTEMPT',('a',)); q(db,'INSERT_CANDIDATE',('c','r','s','a',CONTRACT,MANIFEST,'{}'))
        q(db,'SETTLE_BUDGET',(10,'settled','a','r')); q(db,'AWAIT_VERIFICATION',('c','r',1,2)); q(db,'COMPLETE_STEP',('s','r'))
    with transaction(db):
        q(db,'TRANSITION_RUN',('awaiting_verification','r',2,2))
        db.execute("INSERT INTO verification_runs(verification_id,candidate_id,run_id,contract_digest,verifier_execution_id,verifier_profile,policy_digest,state,reserved_tokens,budget_state) VALUES(?,?,?,?,?,?,?,'running',?,'held')",('v','c','r',CONTRACT,'verify-exec','synthetic',POLICY,20))


def observe(db, actual=MISMATCH, coverage=COVERAGE, result='failed', criterion='unit'):
    invocation,evidence=f'i:{criterion}',f'e:{criterion}'
    db.execute(QUERIES['INSERT_ARTIFACT'],(ARTIFACT,len(ARTIFACT_BYTES),ARTIFACT_BYTES))
    db.execute('INSERT INTO verification_observations VALUES (?,?,?,?,?,?,?,?)',('v',evidence,invocation,criterion,ARTIFACT,actual,coverage,CHECKER))
    q(db,'INSERT_INVOCATION',(invocation,'c','r','s','a',CONTRACT,criterion,'checker','1.0',CHECKER,actual,coverage,ARTIFACT,'v'))
    q(db,'INSERT_EVIDENCE',(evidence,invocation,'c',CONTRACT,criterion,ARTIFACT,result))
    return evidence


def reject(db, evidence):
    q(db,'INSERT_DECISION',('d','r','c',CONTRACT,'rejected',json.dumps(evidence),'["unexpected result"]','v'))


def crash_child(path, mode):
    db=connect(path); configure(db)
    db.execute('BEGIN IMMEDIATE'); start(db); claim(db)
    if mode=='committed':
        db.commit()
    elif mode!='uncommitted':
        raise RuntimeError('unknown crash mode')
    os._exit(77)


class RejectionTests(unittest.TestCase):
    def setup_case(self, *, extra=(), upgrade=True):
        temp=tempfile.TemporaryDirectory(); self.addCleanup(temp.cleanup)
        db=connect(Path(temp.name)/'test.sqlite3'); self.addCleanup(db.close)
        configure(db); seed(db,expected=EXPECTED,extra_requirements=extra)
        if upgrade: migrate_v3(db)
        freeze_and_qa(db)
        return db

    def assert_rejection_blocked(self, db, evidence):
        with self.assertRaises(sqlite3.IntegrityError), transaction(db):
            reject(db,evidence)
        self.assertEqual(db.execute('SELECT count(*) FROM acceptance_decisions').fetchone()[0],0)
        self.assertEqual(db.execute('SELECT state FROM runs').fetchone()[0],'awaiting_verification')

    def test_empty_rejection_rejected(self):
        self.assert_rejection_blocked(self.setup_case(),[])

    def test_passing_observation_labeled_failed_rejected(self):
        db=self.setup_case()
        with transaction(db): e=observe(db,actual=EXPECTED)
        self.assert_rejection_blocked(db,[e])

    def test_skipped_checker_rejected(self):
        db=self.setup_case()
        with transaction(db): e=observe(db,actual='{"kind":"skipped"}')
        self.assert_rejection_blocked(db,[e])

    def test_checker_error_rejected(self):
        db=self.setup_case()
        with transaction(db): e=observe(db,actual='{"kind":"error","value":"timeout"}')
        self.assert_rejection_blocked(db,[e])

    def test_malformed_observation_rejected(self):
        db=self.setup_case()
        with transaction(db): e=observe(db,actual='{"kind":"exit_code","value":"1"}')
        self.assert_rejection_blocked(db,[e])

    def test_out_of_range_exit_code_rejected(self):
        db=self.setup_case()
        with transaction(db): e=observe(db,actual='{"kind":"exit_code","value":2147483648}')
        self.assert_rejection_blocked(db,[e])

    def test_duplicate_json_key_rejected(self):
        db=self.setup_case()
        with transaction(db): e=observe(db,actual='{"kind":"exit_code","value":1,"value":0}')
        self.assert_rejection_blocked(db,[e])

    def test_unknown_json_field_rejected(self):
        db=self.setup_case()
        with transaction(db): e=observe(db,actual='{"kind":"exit_code","value":1,"extra":true}')
        self.assert_rejection_blocked(db,[e])

    def test_duplicate_coverage_target_rejected(self):
        db=self.setup_case()
        # The pre-existing invocation guard already rejects duplicate coverage
        # before decision insertion. Assert the entire transaction rolls back.
        with self.assertRaises(sqlite3.IntegrityError), transaction(db):
            observe(db,coverage='["unit:fixture","unit:fixture"]')
        self.assertEqual(db.execute('SELECT count(*) FROM evidence').fetchone()[0],0)
        self.assertEqual(db.execute('SELECT count(*) FROM verification_observations').fetchone()[0],0)
        self.assert_rejection_blocked(db,[])

    def test_incomplete_coverage_rejected(self):
        db=self.setup_case()
        with transaction(db): e=observe(db,coverage='[]')
        self.assert_rejection_blocked(db,[e])

    def test_missing_other_criterion_rejected(self):
        db=self.setup_case(extra=('other',))
        with transaction(db): e=observe(db)
        self.assert_rejection_blocked(db,[e])

    def test_complete_verified_mismatch_allows_repair(self):
        db=self.setup_case(extra=('other',))
        with transaction(db):
            e=observe(db); e2=observe(db,actual=EXPECTED,result='passed',criterion='other')
            reject(db,[e,e2])
            db.execute("UPDATE verification_runs SET state='rejected',observed_tokens=4,budget_state='settled',report_json='{}' WHERE verification_id='v'")
            q(db,'TRANSITION_RUN',('needs_repair','r',3,2))
            q(db,'TRANSITION_SCOPED_STEP',('retryable','s','r'))
        self.assertEqual(db.execute('SELECT state FROM runs').fetchone()[0],'needs_repair')
        self.assertEqual(db.execute('SELECT count(*) FROM evidence').fetchone()[0],2)
        self.assertEqual(db.execute('PRAGMA integrity_check').fetchone()[0],'ok')

    def test_forward_migration_preserves_historical_rejection_without_claiming_validity(self):
        db=self.setup_case(upgrade=False)
        with transaction(db):
            reject(db,[])
            db.execute("UPDATE verification_runs SET state='rejected',observed_tokens=4,budget_state='settled',report_json='{}' WHERE verification_id='v'")
            q(db,'TRANSITION_RUN',('needs_repair','r',3,2))
        before=db.execute('SELECT * FROM acceptance_decisions').fetchall()
        migrate_v3(db)
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],3)
        self.assertEqual(db.execute('SELECT * FROM acceptance_decisions').fetchall(),before)
        self.assertEqual(list(db.execute('PRAGMA foreign_key_check')),[])


class ProcessFaultTests(unittest.TestCase):
    def setup_db(self):
        temp=tempfile.TemporaryDirectory(); self.addCleanup(temp.cleanup)
        path=Path(temp.name)/'crash.sqlite3'
        db=connect(path); configure(db); seed(db,expected=EXPECTED); migrate_v3(db)
        db.close(); return path

    def run_crash(self,path,mode):
        result=subprocess.run([sys.executable,str(Path(__file__).resolve()),'--crash-child',str(path),mode],capture_output=True,timeout=30)
        self.assertEqual(result.returncode,77,result.stderr.decode(errors='replace'))

    def read(self,path):
        db=connect(path)
        try:
            return (db.execute('SELECT state,revision,fence FROM runs').fetchone(),db.execute('SELECT count(*) FROM dispatch_claims').fetchone()[0],db.execute("SELECT COALESCE((SELECT charged FROM run_charged_tokens WHERE run_id='r'),0)").fetchone(),db.execute('SELECT count(*) FROM events').fetchone()[0],db.execute('PRAGMA integrity_check').fetchone()[0],list(db.execute('PRAGMA foreign_key_check')))
        finally: db.close()

    def test_repeated_abrupt_exit_before_commit_has_no_partial_intent(self):
        path=self.setup_db(); baseline=self.read(path)
        for _ in range(3):
            self.run_crash(path,'uncommitted')
            self.assertEqual(self.read(path),baseline)
        self.assertEqual(baseline,(('ready',0,1),0,(0,),0,'ok',[]))

    def test_abrupt_exit_after_commit_retains_claim_and_budget_across_reopen(self):
        path=self.setup_db(); self.run_crash(path,'committed')
        expected=(('running',1,2),1,(100,),2,'ok',[])
        for _ in range(3): self.assertEqual(self.read(path),expected)
        db=connect(path); self.addCleanup(db.close)
        with self.assertRaises(sqlite3.IntegrityError),transaction(db): claim(db)
        self.assertEqual(self.read(path),expected)

    def test_two_concurrent_claimers_exactly_one_commit(self):
        path=self.setup_db()
        db=connect(path)
        with transaction(db): start(db)
        db.close()
        barrier=threading.Barrier(2)
        def worker():
            db=connect(path)
            try:
                configure(db); barrier.wait(timeout=10)
                try:
                    with transaction(db): claim(db)
                    return 'claimed'
                except sqlite3.IntegrityError: return 'rejected'
            finally: db.close()
        with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
            a,b=pool.submit(worker),pool.submit(worker)
            outcomes=sorted([a.result(timeout=30),b.result(timeout=30)])
        self.assertEqual(outcomes,['claimed','rejected'])
        self.assertEqual(self.read(path),(('running',1,2),1,(100,),2,'ok',[]))


if __name__=='__main__':
    if len(sys.argv)>1 and sys.argv[1]=='--crash-child': crash_child(Path(sys.argv[2]),sys.argv[3])
    else: unittest.main(verbosity=2)
