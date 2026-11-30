"""V9 relational approval/admission tests using real SQLite and adapter SQL.

The trusted Rust decoder, principal and idempotent response remain separate
integration tests; these SQL tests do not simulate a successful Rust dispatch.
"""
import concurrent.futures
import hashlib
import json
import sqlite3
import subprocess
import sys
import tempfile
import threading
import unittest
from pathlib import Path

from benchmark_sql_path import configure, q, transaction
from test_correctness import CONTRACT, OTHER_POLICY, POLICY, QUERIES, connect, seed
from test_audit_runtime import migrate_v3
from test_verification_dispatch import migrate_v4, rotate
from test_maintenance import migrate_v5
from test_accounting_invariants import migrate_v6
from test_native_lifecycle_guards import migrate


def compact(value):
    return json.dumps(value, separators=(',', ':'))


def sha(document):
    return hashlib.sha256(document.encode()).hexdigest()


class PlanRegistryTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.path = Path(tmp.name) / 'state.db'
        self.db = connect(self.path)
        self.addCleanup(self.db.close)
        configure(self.db)
        seed(self.db)
        migrate_v3(self.db)
        migrate_v4(self.db)
        migrate_v5(self.db)
        migrate_v6(self.db)
        migrate(self.db, 7)
        migrate(self.db, 8)
        self.before_v9 = list(self.db.iterdump())
        migrate(self.db, 9)
        self.routes = compact({'schema_version': 1, 'project_id': 'p',
                               'planner': {'engine': 'fake'}, 'builder': {'engine': 'fake'},
                               'evaluator': {'engine': 'fake'}})

    def plan(self, revision=1, policy=POLICY, routes=None, **fields):
        routes = self.routes if routes is None else routes
        proposal = {'schema_version': 1, 'project_id': 'p', 'task_id': 'task', 'task_version': 1,
                    'plan_revision': revision, 'contract_digest': CONTRACT, 'policy_digest': policy,
                    'routes_digest': sha(routes), 'steps': [{'id': 'S01', 'depends_on': [], 'criteria': ['unit']}]}
        proposal.update(fields)
        document = compact(proposal)
        return ('p', 'task', 1, revision, CONTRACT, policy, sha(routes), sha(document), 'owner', document)

    def insert(self, db, params=None, routes=None):
        routes = self.routes if routes is None else routes
        params = self.plan(routes=routes) if params is None else params
        db.execute(QUERIES['INSERT_POLICY_ROLE_ROUTES'], (params[5], params[0], sha(routes), routes))
        # Match the adapter's exact-byte binding check. DB enforces the FK.
        binding = db.execute('SELECT routes_digest,document_json FROM policy_role_routes WHERE policy_digest=?',
                             (params[5],)).fetchone()
        if binding != (sha(routes), routes):
            raise sqlite3.IntegrityError('route binding conflict')
        q(db, 'INSERT_APPROVED_PLAN', params)

    def approve(self, **kwargs):
        with transaction(self.db):
            self.insert(self.db, **kwargs)

    def counts(self):
        return tuple(self.db.execute(f'SELECT count(*) FROM {table}').fetchone()[0]
                     for table in ('policy_role_routes', 'approved_plans', 'attempts', 'budget_reservations', 'dispatch_claims'))

    def test_forward_migration_preserves_legacy_rows_and_run(self):
        before = self.before_v9
        after = set(self.db.iterdump())
        self.assertTrue(all(line in after for line in before))
        self.assertEqual(self.db.execute('PRAGMA user_version').fetchone()[0], 9)
        self.assertEqual(self.db.execute('PRAGMA foreign_key_check').fetchall(), [])
        # A task without approval still uses the existing reservation path.
        with transaction(self.db):
            q(self.db, 'START_RUN', ('r', 0, 1))
            q(self.db, 'START_STEP', ('s', 'r'))
            q(self.db, 'INSERT_ATTEMPT', ('a', 'r', 's', 'fake', 2))
            self.db.execute('INSERT INTO attempt_authorizations VALUES(?,?,?,?)', ('a', POLICY, 'owner', 'synthetic'))
            q(self.db, 'RESERVE_BUDGET', ('a', 'r', 's', 100))
        self.assertEqual(self.counts(), (0, 0, 1, 1, 0))

    def test_approval_persists_without_mutating_run_budget_or_events(self):
        before = self.db.execute('SELECT * FROM runs').fetchall()
        events = self.db.execute('SELECT * FROM events').fetchall()
        self.approve()
        from contextlib import closing
        with closing(connect(self.path)) as reopened:
            self.assertEqual(reopened.execute('SELECT plan_digest,document_json FROM approved_plans').fetchone(), self.plan()[7::2])
            self.assertEqual(reopened.execute('SELECT * FROM runs').fetchall(), before)
            self.assertEqual(reopened.execute('SELECT * FROM events').fetchall(), events)
        self.assertEqual(self.counts(), (1, 1, 0, 0, 0))

    def test_revision_append_and_duplicate_are_durable(self):
        self.approve()
        with self.assertRaises(sqlite3.IntegrityError):
            self.approve()
        self.approve(params=self.plan(revision=2))
        self.assertEqual(self.db.execute('SELECT plan_revision FROM approved_plans ORDER BY plan_revision').fetchall(), [(1,), (2,)])
        with self.assertRaises(sqlite3.IntegrityError):
            self.approve(params=self.plan(revision=4))
        self.assertEqual(self.counts(), (1, 2, 0, 0, 0))

    def test_invalid_plan_rolls_back_initial_routes(self):
        cases = [self.plan(revision=2), self.plan(task_id='other'), self.plan(steps=[]),
                 self.plan(steps=[{'id':'S1','depends_on':['S0']}]),
                 self.plan(steps=[{'id':'S1','depends_on':[]}, {'id':'S2','depends_on':['S1']}])]
        wrong_owner = list(self.plan()); wrong_owner[8] = 'intruder'
        cases.append(tuple(wrong_owner))
        for params in cases:
            with self.subTest(params=params), self.assertRaises(sqlite3.IntegrityError):
                self.approve(params=params)
            self.assertEqual(self.counts(), (0, 0, 0, 0, 0))

    def test_routes_are_immutable_and_cannot_be_rebound_under_same_policy(self):
        self.approve()
        changed = self.routes + ' '
        with self.assertRaises(sqlite3.IntegrityError):
            self.approve(params=self.plan(revision=2, routes=changed), routes=changed)
        for statement in ("UPDATE policy_role_routes SET document_json='{}'", 'DELETE FROM policy_role_routes',
                          "UPDATE approved_plans SET approved_by='other'", 'DELETE FROM approved_plans'):
            with self.assertRaises(sqlite3.IntegrityError), transaction(self.db):
                self.db.execute(statement)
        self.assertEqual(self.counts(), (1, 1, 0, 0, 0))

    def test_replace_cannot_erase_plan_or_routes(self):
        self.approve()
        with self.assertRaises(sqlite3.IntegrityError), transaction(self.db):
            self.db.execute('INSERT OR REPLACE INTO policy_role_routes SELECT * FROM policy_role_routes')
        with self.assertRaises(sqlite3.IntegrityError), transaction(self.db):
            self.db.execute('INSERT OR REPLACE INTO approved_plans SELECT * FROM approved_plans')
        self.assertEqual(self.counts(), (1, 1, 0, 0, 0))

    def test_legacy_run_and_other_run_of_same_task_are_blocked(self):
        self.approve()
        with transaction(self.db):
            q(self.db, 'INSERT_RUN', ('r2', 'p', 'task', 1, CONTRACT, POLICY, 1000))
        for run in ('r', 'r2'):
            with self.assertRaisesRegex(sqlite3.IntegrityError, 'plan-aware dispatch'), transaction(self.db):
                q(self.db, 'START_RUN', (run, 0, 1))
            # Defense-in-depth: no bypass by attempting direct insertion.
            with self.assertRaises(sqlite3.IntegrityError), transaction(self.db):
                q(self.db, 'START_STEP', ('s-'+run, run))
                q(self.db, 'INSERT_ATTEMPT', ('a-'+run, run, 's-'+run, 'fake', 2))
        self.assertEqual(self.counts(), (1, 1, 0, 0, 0))
        self.assertEqual(self.db.execute('SELECT state,revision,fence FROM runs ORDER BY run_id').fetchall(), [('ready', 0, 1)]*2)

    def test_newer_task_version_rejects_approval(self):
        with transaction(self.db):
            self.db.execute("INSERT INTO tasks VALUES ('p','task',2,?,'newer','active')", (CONTRACT,))
        with self.assertRaisesRegex(sqlite3.IntegrityError, 'current active task'):
            self.approve()
        # A new task version without a plan is intentionally not implicitly approved.
        with transaction(self.db):
            q(self.db, 'INSERT_RUN', ('new', 'p', 'task', 2, CONTRACT, POLICY, 1000))
        self.assertEqual(self.counts(), (0, 0, 0, 0, 0))

    def test_archived_task_rejects_approval(self):
        with transaction(self.db):
            self.db.execute("UPDATE tasks SET lifecycle='archived' WHERE task_id='task'")
        with self.assertRaisesRegex(sqlite3.IntegrityError, 'current active task'):
            self.approve()
        self.assertEqual(self.counts(), (0, 0, 0, 0, 0))

    def test_rotation_rejects_old_policy_and_keeps_old_plan(self):
        self.approve()
        with transaction(self.db):
            rotate(self.db, owner="owner")
        with self.assertRaises(sqlite3.IntegrityError):
            self.approve(params=self.plan(revision=2))
        with transaction(self.db):
            q(self.db, 'INSERT_RUN', ('r-new', 'p', 'task', 1, CONTRACT, OTHER_POLICY, 1000))
        changed = self.routes + ' '
        self.approve(params=self.plan(revision=2, policy=OTHER_POLICY, routes=changed), routes=changed)
        self.assertEqual(self.db.execute('SELECT policy_digest FROM approved_plans ORDER BY plan_revision').fetchall(), [(POLICY,), (OTHER_POLICY,)])
        self.assertEqual(self.counts(), (2, 2, 0, 0, 0))

    def test_approval_winner_blocks_concurrent_legacy_admission(self):
        # First writer holds the transaction until the other has attempted to
        # acquire it. No sleeps or mock locks; actual SQLite serialization.
        def second(action, entered):
            db = connect(self.path)
            try:
                db.execute('PRAGMA busy_timeout=3000')
                entered.set()
                try:
                    with transaction(db): action(db)
                except sqlite3.IntegrityError as error:
                    return str(error)
                return 'committed'
            finally:
                db.close()

        def begin(db):
            q(db, 'START_RUN', ('r', 0, 1))
            q(db, 'START_STEP', ('s', 'r'))
            q(db, 'INSERT_ATTEMPT', ('a', 'r', 's', 'fake', 2))

        entered = threading.Event()
        with concurrent.futures.ThreadPoolExecutor(max_workers=1) as pool:
            with transaction(self.db):
                self.insert(self.db)
                future = pool.submit(second, begin, entered)
                self.assertTrue(entered.wait(2))
            self.assertIn('plan-aware dispatch', future.result(timeout=5))
        self.assertEqual(self.counts(), (1, 1, 0, 0, 0))

    def test_legacy_winner_prevents_approval_after_commit(self):
        entered = threading.Event()
        def approve_after_lock():
            db = connect(self.path)
            try:
                db.execute('PRAGMA busy_timeout=3000')
                entered.set()
                with transaction(db):
                    self.insert(db)
            finally:
                db.close()
        with concurrent.futures.ThreadPoolExecutor(max_workers=1) as pool:
            with transaction(self.db):
                q(self.db, 'START_RUN', ('r', 0, 1))
                q(self.db, 'START_STEP', ('s', 'r'))
                q(self.db, 'INSERT_ATTEMPT', ('a', 'r', 's', 'fake', 2))
                self.db.execute('INSERT INTO attempt_authorizations VALUES(?,?,?,?)', ('a', POLICY, 'owner', 'synthetic'))
                q(self.db, 'RESERVE_BUDGET', ('a', 'r', 's', 100))
                future = pool.submit(approve_after_lock)
                self.assertTrue(entered.wait(2))
            with self.assertRaisesRegex(sqlite3.IntegrityError, 'no execution history'):
                future.result(timeout=5)
        self.assertEqual(self.counts(), (0, 0, 1, 1, 0))

    def test_uncommitted_approval_not_visible_and_rolls_back(self):
        self.db.execute('BEGIN IMMEDIATE')
        self.insert(self.db)
        reader = sqlite3.connect(self.path.as_uri()+'?mode=ro', uri=True)
        try:
            self.assertEqual(reader.execute('SELECT count(*) FROM approved_plans').fetchone()[0], 0)
            self.db.rollback()
            self.assertEqual(reader.execute('SELECT count(*) FROM approved_plans').fetchone()[0], 0)
        finally:
            reader.close()
        self.assertEqual(self.counts(), (0, 0, 0, 0, 0))

    def test_process_death_before_or_after_commit(self):
        # Use actual SQL constants in a separate writer process. No stdout ACK.
        child = """
import json, os, sqlite3, sys
p, mode, routes_sql, plan_sql, routes_args, plan_args = json.loads(sys.argv[1])
db = sqlite3.connect(p)
db.execute('PRAGMA foreign_keys=ON')
db.execute('PRAGMA recursive_triggers=ON')
db.execute('PRAGMA synchronous=FULL')
db.execute('BEGIN IMMEDIATE')
db.execute(routes_sql, routes_args)
db.execute(plan_sql, plan_args)
if mode == 'committed':
    db.commit()
os._exit(17)
"""
        for mode, expected in [('uncommitted', (0, 0, 0, 0, 0)), ('committed', (1, 1, 0, 0, 0))]:
            data = json.dumps([str(self.path), mode, QUERIES['INSERT_POLICY_ROLE_ROUTES'], QUERIES['INSERT_APPROVED_PLAN'],
                               [POLICY, 'p', sha(self.routes), self.routes], self.plan()])
            process = subprocess.run([sys.executable, '-c', child, data], capture_output=True, timeout=5)
            self.assertEqual(process.returncode, 17, process.stderr.decode(errors='replace'))
            self.assertEqual(process.stdout, b'')
            self.assertEqual(self.counts(), expected)
            self.assertEqual(self.db.execute('PRAGMA integrity_check').fetchall(), [('ok',)])
            self.assertEqual(self.db.execute('PRAGMA foreign_key_check').fetchall(), [])


if __name__ == '__main__':
    unittest.main(verbosity=2)
