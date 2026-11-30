"""Independent lifecycle projection tests; no compiled fixture is claimed."""
import hashlib
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
import contextlib
import io

import verify_native_run as oracle


class NativeHistoryTests(unittest.TestCase):
    def verify(self, state, quarantined, entries, *, claimed=True, identity='recorded-identity'):
        observations = [{'kind': kind, 'payload': payload} for kind, payload, _ in entries]
        operation = {'state': state, 'quarantined': quarantined, 'process_identity': identity}
        oracle.verify_observation_projection(operation, observations,
                                             [event_state for _, _, event_state in entries], claimed)

    def test_valid_prefixes_of_complete_lifecycle(self):
        entries = [('running', {}, 'running'), ('exited', {'teardown_confirmed': True}, 'exited'),
                   ('effect', {}, 'effect_confirmed'), ('usage', {}, 'terminal')]
        for n, state in enumerate(('claimed', 'running', 'exited', 'effect_confirmed', 'terminal')):
            with self.subTest(state=state):
                self.verify(state, 0, entries[:n])
        self.verify('prepared', 0, [], claimed=False, identity=None)

    def test_event_state_cannot_disagree_with_receipt(self):
        entries = [('running', {}, 'exited'), ('exited', {'teardown_confirmed': True}, 'exited'),
                   ('effect', {}, 'effect_confirmed'), ('usage', {}, 'terminal')]
        with self.assertRaisesRegex(oracle.VerificationError, 'event state differs'):
            self.verify('terminal', 0, entries)

    def test_incomplete_projection_and_quarantine_cannot_disagree(self):
        entries = [('running', {}, 'running'), ('exited', {'teardown_confirmed': True}, 'exited')]
        for state, quarantined in [('running', 0), ('exited', 1), ('unknown', 1)]:
            with self.subTest(state=state, quarantined=quarantined):
                with self.assertRaisesRegex(oracle.VerificationError, 'state or quarantine projection differs'):
                    self.verify(state, quarantined, entries)

    def test_unknown_without_identity_cannot_be_reconciled(self):
        entries = [('unknown', {}, 'unknown')]
        self.verify('unknown', 1, entries, identity=None)
        with self.assertRaisesRegex(oracle.VerificationError, 'known process'):
            self.verify('exited', 0, entries + [('reconciled_stopped', {}, 'exited')], identity=None)

    def test_reconciliation_requires_quarantine(self):
        with self.assertRaisesRegex(oracle.VerificationError, 'quarantined known process'):
            self.verify('exited', 0, [('running', {}, 'running'), ('reconciled_stopped', {}, 'exited')])

    def test_inventory_stop_is_not_terminal(self):
        entries = [('running', {}, 'running'), ('unknown', {}, 'unknown'),
                   ('reconciled_stopped', {}, 'exited')]
        self.verify('exited', 0, entries)
        with self.assertRaisesRegex(oracle.VerificationError, 'precedes exit receipt'):
            self.verify('terminal', 0, entries + [('effect', {}, 'effect_confirmed'), ('usage', {}, 'terminal')])

    def test_exit_without_teardown_remains_quarantined(self):
        entries = [('running', {}, 'running'), ('exited', {'teardown_confirmed': False}, 'unknown')]
        self.verify('unknown', 1, entries)
        self.verify('exited', 0, entries + [('reconciled_stopped', {}, 'exited')])
        with self.assertRaisesRegex(oracle.VerificationError, 'state or quarantine projection differs'):
            self.verify('exited', 0, entries)

    def test_observation_after_terminal_or_before_claim_is_rejected(self):
        terminal = [('running', {}, 'running'), ('exited', {'teardown_confirmed': True}, 'exited'),
                    ('effect', {}, 'effect_confirmed'), ('usage', {}, 'terminal')]
        with self.assertRaisesRegex(oracle.VerificationError, 'outside active native lifecycle'):
            self.verify('unknown', 1, terminal + [('unknown', {}, 'unknown')])
        with self.assertRaisesRegex(oracle.VerificationError, 'outside active native lifecycle'):
            self.verify('running', 0, [('running', {}, 'running')], claimed=False)

    def test_duplicate_running_cannot_be_a_fresh_claim(self):
        with self.assertRaisesRegex(oracle.VerificationError, 'fresh claim'):
            self.verify('running', 0, [('running', {}, 'running'), ('running', {}, 'running')])

    def test_teardown_proof_cannot_regress(self):
        entries = [('running', {}, 'running'), ('unknown', {}, 'unknown'),
                   ('reconciled_stopped', {}, 'exited'), ('unknown', {}, 'unknown'),
                   ('exited', {'teardown_confirmed': False}, 'unknown')]
        with self.assertRaisesRegex(oracle.VerificationError, 'teardown proof regressed'):
            self.verify('unknown', 1, entries)

    def test_cli_cannot_overwrite_database_or_write_into_candidate(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            db = root / 'state.sqlite3'
            with sqlite3.connect(db) as connection:
                connection.execute('CREATE TABLE marker(value)')
            connection.close()
            before = db.read_bytes()
            candidate = root / 'execution' / 'candidate'
            candidate.mkdir(parents=True)
            command = [sys.executable, oracle.__file__, '--database', str(db), '--run', 'r', '--expect', 'incomplete']
            for path in (db, candidate / 'new.json', db.with_name(db.name + '-wal')):
                with self.subTest(path=path):
                    completed = subprocess.run(command + ['--output', str(path)], capture_output=True, timeout=5)
                    self.assertNotEqual(completed.returncode, 0)
                    self.assertIn(b'output receipt must', completed.stderr)
                    self.assertEqual(db.read_bytes(), before)
                    if path != db:
                        self.assertFalse(path.exists())
            fresh = root / 'receipt.json'
            completed = subprocess.run(command + ['--output', str(fresh)], capture_output=True, timeout=5)
            self.assertEqual(completed.returncode, 1)  # invalid schema, structured failure receipt
            self.assertIn(b'"verified": false', fresh.read_bytes())
            self.assertEqual(db.read_bytes(), before)

    def test_output_created_during_verification_is_not_overwritten(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            output = root / 'receipt.json'
            def verify(*args):
                output.write_text('another writer', encoding='utf-8')
                return {'verified': True}
            argv = ['verify_native_run.py', '--database', str(root/'db'), '--run', 'r',
                    '--expect', 'accepted', '--output', str(output)]
            stdout = io.StringIO()
            with (patch.object(oracle, 'result_or_error', side_effect=verify), patch.object(sys, 'argv', argv),
                  contextlib.redirect_stderr(io.StringIO()), contextlib.redirect_stdout(stdout)):
                self.assertEqual(oracle.main(), 1)
            self.assertEqual(output.read_text(), 'another writer')
            self.assertEqual(stdout.getvalue(), '')

    def test_migration_source_is_mandatory_even_without_explicit_root(self):
        root = Path(oracle.__file__).resolve().parents[1]
        with tempfile.TemporaryDirectory() as temporary:
            db = Path(temporary) / 'state.sqlite3'
            con = sqlite3.connect(db)
            try:
                for version, migration in enumerate(sorted((root/'migrations').glob('*.sql')), 1):
                    con.executescript(migration.read_text(encoding='utf-8'))
                    con.execute('INSERT INTO schema_migrations(version,digest) VALUES(?,?)',
                                (version, hashlib.sha256(migration.read_bytes()).hexdigest()))
                    con.execute(f'PRAGMA user_version={version}')
                con.commit()
                # The fixture itself is intentionally absent; schema validation must precede it.
                report = oracle.result_or_error(db, 'not-present', 'incomplete')
                self.assertIn('selected run', report['error'])
                con.execute("UPDATE schema_migrations SET digest=? WHERE version=8", ('f'*64,))
                con.commit()
            finally:
                con.close()
            report = oracle.result_or_error(db, 'not-present', 'incomplete')
            self.assertFalse(report['verified'])
            self.assertIn('migration digest differs', report['error'])

    def test_current_oracle_does_not_accept_legacy_schema_by_default(self):
        root = Path(oracle.__file__).resolve().parents[1]
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / 'legacy.sqlite3'
            con = sqlite3.connect(path)
            try:
                for version, migration in enumerate(sorted((root/'migrations').glob('*.sql'))[:8], 1):
                    con.executescript(migration.read_text(encoding='utf-8'))
                    con.execute('INSERT INTO schema_migrations(version,digest) VALUES(?,?)',
                                (version, hashlib.sha256(migration.read_bytes()).hexdigest()))
                    con.execute(f'PRAGMA user_version={version}')
                con.commit()
            finally:
                con.close()
            self.assertIn('unsupported native schema migration chain',
                          oracle.result_or_error(path, 'absent', 'incomplete')['error'])
            # Only the explicit historical API gets through the schema check.
            with self.assertRaisesRegex(oracle.VerificationError, 'selected run'):
                oracle.verify(path, 'absent', 'incomplete', historical_v8=True)


if __name__ == '__main__':
    unittest.main(verbosity=2)
