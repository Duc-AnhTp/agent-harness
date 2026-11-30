"""SQLite engine evidence for approval/query boundaries, not Rust integration."""
import hashlib
from pathlib import Path
import sqlite3
from tempfile import TemporaryDirectory
import unittest

from test_plan_registry import PlanRegistryTests

ROOT = Path(__file__).resolve().parents[1]
MIGRATIONS = sorted((ROOT / 'migrations').glob('*.sql'))


class ReadOnlyContractTests(unittest.TestCase):
    def setUp(self):
        self.directory = TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.path = Path(self.directory.name) / 'state.sqlite3'

    def seed(self, version):
        with sqlite3.connect(self.path) as db:
            db.execute('PRAGMA journal_mode=WAL')
            db.execute('PRAGMA foreign_keys=ON')
            for i, migration in enumerate(MIGRATIONS[:version], 1):
                db.executescript(migration.read_text(encoding='utf-8'))
                db.execute('INSERT INTO schema_migrations(version,digest) VALUES(?,?)',
                           (i, hashlib.sha256(migration.read_bytes()).hexdigest()))
                db.execute(f'PRAGMA user_version={i}')
            db.commit()
        db.close()

    def readonly(self):
        return sqlite3.connect(self.path.as_uri() + '?mode=ro', uri=True)

    def test_missing_file_not_created(self):
        with self.assertRaises(sqlite3.OperationalError):
            self.readonly()
        self.assertFalse(self.path.exists())

    def test_old_schema_cannot_be_upgraded_by_read_only_connection(self):
        self.seed(7)
        before = self.path.read_bytes()
        with self.readonly() as db:
            self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0], 7)
            db.execute('PRAGMA query_only=ON')
            with self.assertRaises(sqlite3.OperationalError):
                db.execute('PRAGMA user_version=8')
        db.close()
        self.assertEqual(self.path.read_bytes(), before)

    def test_physical_readonly_even_if_query_only_disabled(self):
        self.seed(len(MIGRATIONS))
        before = self.path.read_bytes()
        with self.readonly() as db:
            db.execute('PRAGMA query_only=OFF')
            with self.assertRaises(sqlite3.OperationalError):
                db.execute("INSERT INTO projects VALUES('unexpected-write')")
        db.close()
        self.assertEqual(self.path.read_bytes(), before)

    def test_read_only_backup_preserves_old_schema_and_source_bytes(self):
        self.seed(7)
        before = self.path.read_bytes()
        destination = self.path.with_name('copy.sqlite3')
        source = self.readonly()
        target = sqlite3.connect(destination)
        try:
            source.execute('PRAGMA query_only=ON')
            source.execute('BEGIN')
            self.assertEqual(source.execute('PRAGMA user_version').fetchone()[0], 7)
            source.backup(target)
            self.assertEqual(target.execute('PRAGMA user_version').fetchone()[0], 7)
            self.assertEqual(target.execute('PRAGMA integrity_check').fetchall(), [('ok',)])
            self.assertEqual(target.execute('PRAGMA foreign_key_check').fetchall(), [])
            self.assertEqual(source.execute('SELECT * FROM schema_migrations ORDER BY version').fetchall(),
                             target.execute('SELECT * FROM schema_migrations ORDER BY version').fetchall())
        finally:
            source.close()
            target.close()
        self.assertEqual(self.path.read_bytes(), before)

    def test_current_schema_snapshot_and_history(self):
        self.seed(len(MIGRATIONS))
        before = self.path.read_bytes()
        with self.readonly() as db:
            db.execute('PRAGMA query_only=ON')
            db.execute('BEGIN')
            self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0], len(MIGRATIONS))
            self.assertEqual(db.execute('SELECT version,digest FROM schema_migrations ORDER BY version').fetchall(),
                             [(i, hashlib.sha256(m.read_bytes()).hexdigest()) for i, m in enumerate(MIGRATIONS, 1)])
            self.assertFalse(db.execute('PRAGMA foreign_key_check').fetchall())
            self.assertEqual(db.execute('PRAGMA journal_mode').fetchone()[0], 'wal')
            db.commit()
        db.close()
        self.assertEqual(self.path.read_bytes(), before)


if __name__ == '__main__':
    unittest.main(verbosity=2)
