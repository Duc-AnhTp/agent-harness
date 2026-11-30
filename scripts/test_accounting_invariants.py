"""Exercise v6 ledger arithmetic using real SQLite transactions and migrations."""
from pathlib import Path
import concurrent.futures
import sqlite3
import tempfile
import threading
import unittest

from benchmark_sql_path import configure, transaction, q
from test_correctness import ROOT, POLICY, connect, seed
from test_audit_runtime import migrate_v3, start, claim
from test_verification_dispatch import migrate_v4
from test_maintenance import migrate_v5

V6 = (ROOT / 'migrations/0006_accounting_invariants.sql').read_text(encoding='utf-8')
MAX = 9223372036854775807


def migrate_v6(db):
    try:
        db.executescript('BEGIN IMMEDIATE;\n' + V6 + '\nPRAGMA user_version=6;\nCOMMIT;')
    except sqlite3.DatabaseError:
        db.rollback()
        raise


def sample(db, key='one', input_total=8, output_total=2, input_delta=8, output_delta=2):
    db.execute('INSERT INTO usage_events VALUES (?,?,?,?,?,?,?,?,?,?,?)',
               ('fake', 'account', 'p', 'session', 0, key, 'a',
                input_total, output_total, input_delta, output_delta))


class AccountingInvariantTests(unittest.TestCase):
    def setup_case(self, *, mode='cumulative', upgrade=True):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        path = Path(temporary.name) / 'ledger.db'
        db = connect(path)
        self.addCleanup(db.close)
        configure(db)
        seed(db)
        migrate_v3(db)
        migrate_v4(db)
        migrate_v5(db)
        with transaction(db):
            start(db)
            claim(db)
            db.execute('INSERT INTO usage_sessions VALUES (?,?,?,?,?,?,?,?,?)',
                       ('fake', 'account', 'p', 'session', 0, mode, 'a', 0, 0))
        if upgrade:
            migrate_v6(db)
        return db, path

    def snapshot(self, db):
        return (
            db.execute('SELECT input_baseline,output_baseline FROM usage_sessions').fetchall(),
            db.execute('SELECT observed_tokens,state FROM budget_reservations').fetchall(),
            db.execute('SELECT count(*) FROM usage_events').fetchone()[0],
        )

    def rejects_without_mutation(self, db, **values):
        before = self.snapshot(db)
        with self.assertRaises(sqlite3.DatabaseError), transaction(db):
            sample(db, **values)
        self.assertEqual(self.snapshot(db), before)

    def test_original_v5_accepts_undercharge_and_v6_migration_refuses_it(self):
        db, _ = self.setup_case(upgrade=False)
        with transaction(db):
            sample(db, input_total=100, input_delta=0, output_total=0, output_delta=0)
            db.execute('UPDATE usage_sessions SET input_baseline=100')
        self.assertEqual(db.execute('SELECT known_tokens FROM attempt_usage_totals').fetchone()[0], 0)
        before = self.snapshot(db)
        with self.assertRaises(sqlite3.IntegrityError):
            migrate_v6(db)
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0], 5)
        self.assertEqual(self.snapshot(db), before)
        self.assertEqual(db.execute("SELECT count(*) FROM sqlite_master WHERE name='usage_arithmetic'").fetchone()[0], 0)

    def test_valid_v5_history_migrates_without_changing_ledger(self):
        db, _ = self.setup_case(upgrade=False)
        with transaction(db):
            sample(db)
            db.execute('UPDATE usage_sessions SET input_baseline=8,output_baseline=2')
            db.execute('UPDATE budget_reservations SET observed_tokens=10')
        before = self.snapshot(db)
        migrate_v6(db)
        self.assertEqual(self.snapshot(db), before)
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0], 6)

    def test_cumulative_totals_must_match_both_deltas(self):
        db, _ = self.setup_case()
        for values in ({'input_delta': 0}, {'output_delta': 0}, {'input_delta': None},
                       {'output_total': None}, {'input_total': None}, {'input_delta': 9}):
            with self.subTest(values=values):
                self.rejects_without_mutation(db, **values)

    def test_delta_mode_requires_exact_null_safe_equality(self):
        db, _ = self.setup_case(mode='delta')
        self.rejects_without_mutation(db, input_total=100, input_delta=1)
        self.rejects_without_mutation(db, input_total=None, input_delta=0)
        with transaction(db):
            sample(db, input_total=None, input_delta=None)
        self.assertEqual(db.execute('SELECT known_tokens,incomplete_events FROM attempt_usage_totals').fetchone(), (2, 1))
        self.assertEqual(db.execute('SELECT input_baseline,output_baseline FROM usage_sessions').fetchone(), (0, 0))

    def test_event_atomically_advances_baselines_and_budget_without_adapter_updates(self):
        db, path = self.setup_case()
        with transaction(db):
            sample(db)
        self.assertEqual(self.snapshot(db), ([(8, 2)], [(10, 'held')], 1))
        reopened = connect(path)
        self.addCleanup(reopened.close)
        self.assertEqual(self.snapshot(reopened), self.snapshot(db))
        self.assertEqual(reopened.execute('PRAGMA integrity_check').fetchone()[0], 'ok')
        self.assertEqual(reopened.execute('PRAGMA foreign_key_check').fetchall(), [])

    def test_missing_side_stays_unknown_without_losing_previous_baseline(self):
        db, _ = self.setup_case()
        with transaction(db):
            sample(db)
            sample(db, key='two', input_total=11, input_delta=3, output_total=None, output_delta=None)
            sample(db, key='three', input_total=None, input_delta=None, output_total=5, output_delta=3)
        self.assertEqual(self.snapshot(db), ([(11, 5)], [(16, 'held')], 3))
        self.assertEqual(db.execute('SELECT known_tokens,incomplete_events FROM attempt_usage_totals').fetchone(), (16, 2))

    def test_all_unknown_does_not_fabricate_zero_usage(self):
        db, _ = self.setup_case()
        with transaction(db):
            sample(db, input_total=None, input_delta=None, output_total=None, output_delta=None)
        self.assertEqual(db.execute('SELECT input_delta,output_delta FROM usage_events').fetchone(), (None, None))
        self.assertEqual(db.execute('SELECT known_tokens,incomplete_events FROM attempt_usage_totals').fetchone(), (0, 1))

    def test_duplicate_event_and_changed_replay_are_rejected(self):
        db, _ = self.setup_case()
        with transaction(db):
            sample(db)
        self.rejects_without_mutation(db, input_delta=0, output_delta=0)
        self.rejects_without_mutation(db, input_total=20, input_delta=12, output_delta=0)

    def test_regressed_cumulative_counter_is_rejected(self):
        db, _ = self.setup_case()
        with transaction(db):
            sample(db)
        self.rejects_without_mutation(db, key='two', input_total=7, input_delta=0, output_delta=0)

    def test_arbitrary_baseline_advance_and_nonzero_fresh_baseline_are_rejected(self):
        db, _ = self.setup_case()
        for sql in ('UPDATE usage_sessions SET input_baseline=100',
                    "INSERT INTO usage_sessions VALUES ('fake','account','p','other',0,'cumulative','a',100,0)"):
            before = self.snapshot(db)
            with self.assertRaises(sqlite3.IntegrityError), transaction(db):
                db.execute(sql)
            self.assertEqual(self.snapshot(db), before)

    def test_legacy_adapter_idempotent_projection_updates_remain_valid(self):
        db, _ = self.setup_case()
        with transaction(db):
            sample(db)
            db.execute('UPDATE usage_sessions SET input_baseline=8,output_baseline=2')
            db.execute('UPDATE budget_reservations SET observed_tokens=10')
        self.assertEqual(self.snapshot(db), ([(8, 2)], [(10, 'held')], 1))

    def test_usage_overrun_is_preserved_in_charge(self):
        db, _ = self.setup_case()
        with transaction(db):
            sample(db, input_total=1200, input_delta=1200, output_total=0, output_delta=0)
        self.assertEqual(db.execute("SELECT charged FROM run_charged_tokens WHERE run_id='r'").fetchone()[0], 1200)

    def test_row_and_attempt_overflow_roll_back_all_projections(self):
        db, _ = self.setup_case(mode='delta')
        self.rejects_without_mutation(db, input_total=MAX, input_delta=MAX, output_total=1, output_delta=1)
        with transaction(db):
            sample(db, input_total=MAX-1, input_delta=MAX-1, output_total=0, output_delta=0)
        self.rejects_without_mutation(db, key='two', input_total=2, input_delta=2, output_total=0, output_delta=0)

    def successor_after_ten_tokens(self, db):
        with transaction(db):
            sample(db, input_total=10, input_delta=10, output_total=0, output_delta=0)
            db.execute('UPDATE usage_sessions SET input_baseline=10,output_baseline=0')
            q(db, 'FAIL_ATTEMPT', ('failed', 'product', 'confirmed', 'a'))
            q(db, 'SETTLE_BUDGET', (10, 'settled', 'a', 'r'))
            q(db, 'TRANSITION_RUN', ('needs_repair', 'r', 1, 2))
            q(db, 'TRANSITION_SCOPED_STEP', ('retryable', 's', 'r'))
        with transaction(db):
            q(db, 'START_RUN', ('r', 2, 2))
            q(db, 'START_STEP', ('s', 'r'))
            q(db, 'INSERT_ATTEMPT', ('a2', 'r', 's', 'fake', 3))
            db.execute("INSERT INTO attempt_authorizations VALUES ('a2',?,'owner','synthetic')", (POLICY,))
            q(db, 'RESERVE_BUDGET', ('a2', 'r', 's', 100))
            db.execute("INSERT INTO dispatch_claims VALUES ('a2','fake','account','workspace','1','builder',?)", (POLICY,))
            db.execute("INSERT INTO usage_sessions VALUES ('fake','account','p','successor',0,'cumulative','a2',0,0)")

    def test_run_overflow_across_distinct_attempts_is_rejected_atomically(self):
        db, _ = self.setup_case()
        self.successor_after_ten_tokens(db)
        before = self.snapshot(db)
        with self.assertRaisesRegex(sqlite3.IntegrityError, 'run token counter overflow'), transaction(db):
            db.execute("INSERT INTO usage_events VALUES ('fake','account','p','successor',0,'huge','a2',?,0,?,0)", (MAX-5, MAX-5))
        self.assertEqual(self.snapshot(db), before)
        self.assertEqual(db.execute("SELECT charged FROM run_charged_tokens WHERE run_id='r'").fetchone()[0], 110)

    def test_migration_refuses_historical_aggregate_overflow_with_valid_attempts(self):
        db, _ = self.setup_case(upgrade=False)
        self.successor_after_ten_tokens(db)
        with transaction(db):
            db.execute("INSERT INTO usage_events VALUES ('fake','account','p','successor',0,'huge','a2',?,0,?,0)", (MAX-5, MAX-5))
            db.execute("UPDATE usage_sessions SET input_baseline=? WHERE session_id='successor'", (MAX-5,))
            db.execute("UPDATE budget_reservations SET observed_tokens=? WHERE attempt_id='a2'", (MAX-5,))
        before = self.snapshot(db)
        with self.assertRaisesRegex(sqlite3.DatabaseError, 'integer overflow'):
            migrate_v6(db)
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0], 5)
        self.assertEqual(self.snapshot(db), before)

    def test_projection_failure_rolls_back_insert_and_counter(self):
        db, _ = self.setup_case()
        db.execute("CREATE TRIGGER injected BEFORE UPDATE ON budget_reservations BEGIN SELECT RAISE(ABORT,'injected'); END")
        self.rejects_without_mutation(db)

    def test_two_writers_cannot_double_charge_from_the_same_baseline(self):
        db, path = self.setup_case()
        barrier = threading.Barrier(2)

        def writer(key):
            other = connect(path)
            configure(other)
            try:
                barrier.wait(timeout=10)
                with transaction(other):
                    sample(other, key=key)
                return 'committed'
            except sqlite3.IntegrityError:
                return 'conflict'
            finally:
                other.close()

        with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
            futures = [pool.submit(writer, key) for key in ('one', 'two')]
            results = [future.result(timeout=15) for future in futures]
        self.assertCountEqual(results, ['committed', 'conflict'])
        self.assertEqual(self.snapshot(db), ([(8, 2)], [(10, 'held')], 1))

    def test_history_event_replacement_cannot_reset_charge(self):
        db, _ = self.setup_case()
        with transaction(db):
            sample(db)
        before = self.snapshot(db)
        with self.assertRaises(sqlite3.IntegrityError), transaction(db):
            db.execute("INSERT OR REPLACE INTO usage_events VALUES ('fake','account','p','session',0,'one','a',8,2,0,0)")
        self.assertEqual(self.snapshot(db), before)


if __name__ == '__main__':
    unittest.main(verbosity=2)
