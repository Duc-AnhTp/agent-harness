"""Replay the mutation suite on archived v7 fixtures upgraded on copies.

This substitutes only fixture setup. It is NOT the current-binary oracle gate.
"""
import hashlib
import json
from pathlib import Path
import shutil
import sqlite3
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / 'scripts'))
import test_native_oracle as tests
HISTORY = ROOT / '.audit/native-implementation/final-ci-optimized/native-faults'
MIGRATION = next((ROOT / 'migrations').glob('0008_*.sql'))


def archived_setup(cls):
    cls.temporary = tempfile.TemporaryDirectory(prefix='historical-oracle-replay-')
    cls.root = Path(cls.temporary.name)
    cls.fixtures = {}
    for scenario, expected in [('pass', 'accepted'), ('fail', 'rejected'),
                               ('missing', 'rejected'), ('malformed-checker', 'incomplete')]:
        source = HISTORY / ('scenario-' + scenario) / 'fixture'
        target = cls.root / ('original-' + scenario)
        target.mkdir()
        for path in source.glob('state.sqlite3*'):
            shutil.copy2(path, target / path.name)
        shutil.copytree(source / 'execution' / 'candidate', target / 'execution' / 'candidate')
        shutil.copytree(source / 'execution' / 'builder', target / 'execution' / 'builder')
        db = sqlite3.connect(target / 'state.sqlite3')
        try:
            assert db.execute('PRAGMA user_version').fetchone()[0] == 7
            db.executescript(MIGRATION.read_text(encoding='utf-8'))
            db.execute('INSERT INTO schema_migrations(version,digest) VALUES(8,?)',
                       (hashlib.sha256(MIGRATION.read_bytes()).hexdigest(),))
            db.execute('PRAGMA user_version=8')
            run = db.execute('SELECT run_id FROM runs').fetchone()[0]
            db.commit()
        finally:
            db.close()
        cls.fixtures[scenario] = (target, run, expected)


tests.NativeOracleTests.setUpClass = classmethod(archived_setup)
result = unittest.TextTestRunner(verbosity=2).run(unittest.defaultTestLoader.loadTestsFromTestCase(tests.NativeOracleTests))
print(json.dumps({'scope': 'historical v7 fixture copies upgraded to v8; current binary NOT executed',
                  'tests_run': result.testsRun, 'passed': result.wasSuccessful(),
                  'failures': len(result.failures), 'errors': len(result.errors), 'skipped': len(result.skipped)}))
sys.exit(0 if result.wasSuccessful() else 1)
