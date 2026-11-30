"""Repeatable SQLite component recovery rehearsal on copies of retained v7 runs.

This is deliberately NOT the Rust CLI backup/restore integration gate. No process
is spawned, reconciled, resumed, or granted authority from archived identities.
"""
import argparse
import contextlib
import hashlib
import json
from pathlib import Path
import shutil
import sqlite3
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'scripts'))
import verify_native_run as oracle

HISTORY = ROOT / '.audit/native-implementation/final-ci-optimized/native-faults'
MIGRATIONS = sorted((ROOT / 'migrations').glob('*.sql'))


def read_only(path):
    return sqlite3.connect(path.as_uri() + '?mode=ro', uri=True, timeout=5)


def snapshot(source, destination):
    # Exclusive destination and a committed read snapshot; only test-owned paths.
    with destination.open('xb'):
        pass
    with contextlib.closing(read_only(source)) as src, contextlib.closing(sqlite3.connect(destination)) as dst:
        src.execute('PRAGMA query_only=ON')
        src.execute('BEGIN')
        src.execute('PRAGMA user_version').fetchone()
        src.backup(dst)


def table_digest(db):
    tables = db.execute("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' AND name!='schema_migrations' ORDER BY name").fetchall()
    result = {}
    for (name,) in tables:
        cursor = db.execute('SELECT * FROM "' + name.replace('"', '""') + '"')
        columns = [item[0] for item in cursor.description]
        def value(item):
            return {'blob_hex': item.hex()} if isinstance(item, bytes) else item
        rows = sorted(json.dumps([value(v) for v in row], sort_keys=True, separators=(',', ':')) for row in cursor)
        result[name] = {'rows': len(rows), 'sha256': hashlib.sha256(json.dumps([columns, rows], separators=(',', ':')).encode()).hexdigest()}
    return result


def inspect(path, expected_version):
    with contextlib.closing(read_only(path)) as db:
        db.execute('PRAGMA query_only=ON')
        db.execute('BEGIN')
        assert db.execute('PRAGMA user_version').fetchone()[0] == expected_version
        assert db.execute('PRAGMA integrity_check').fetchall() == [('ok',)]
        assert db.execute('PRAGMA foreign_key_check').fetchall() == []
        actual = db.execute('SELECT version,digest FROM schema_migrations ORDER BY version').fetchall()
        assert actual == [(i, oracle.file_sha256(p)) for i, p in enumerate(MIGRATIONS[:expected_version], 1)]
        return table_digest(db), actual


def migrate_copy(path):
    migration = MIGRATIONS[7]
    digest = oracle.file_sha256(migration)
    with contextlib.closing(sqlite3.connect(path)) as db:
        db.execute('PRAGMA foreign_keys=ON')
        db.execute('PRAGMA recursive_triggers=ON')
        assert db.execute('PRAGMA user_version').fetchone()[0] == 7
        # A single transaction, including history and user_version, as in Rust.
        db.executescript('BEGIN IMMEDIATE;\n' + migration.read_text(encoding='utf-8') +
                         f"\nINSERT INTO schema_migrations(version,digest) VALUES(8,'{digest}');\nPRAGMA user_version=8;")
        assert db.execute('PRAGMA foreign_key_check').fetchall() == []
        db.commit()


def case_drill(case, root):
    original = HISTORY / case['id'] / 'fixture'
    original_files = {p.name: oracle.file_sha256(p) for p in original.glob('state.sqlite3*') if p.is_file()}
    case_root = root / case['id']
    case_root.mkdir()
    for name in original_files:
        shutil.copy2(original / name, case_root / name)
    source = case_root / 'state.sqlite3'
    backup = case_root / 'backup-v7.sqlite3'
    restored = case_root / 'restored.sqlite3'
    source_hash = oracle.file_sha256(source)
    before_tables, before_history = inspect(source, 7)
    snapshot(source, backup)
    assert inspect(backup, 7) == (before_tables, before_history)
    backup_hash = oracle.file_sha256(backup)
    snapshot(backup, restored)
    assert inspect(restored, 7) == (before_tables, before_history)
    migrate_copy(restored)
    after_tables, after_history = inspect(restored, 8)
    assert before_tables == after_tables
    assert after_history[:7] == before_history
    candidate = case_root / 'candidate'
    old_candidate = original / 'execution' / 'candidate'
    if old_candidate.is_dir():
        shutil.copytree(old_candidate, candidate)
    with contextlib.closing(read_only(restored)) as db:
        [(run_id,)] = db.execute('SELECT run_id FROM runs').fetchall()
    report = oracle.verify(restored, run_id, case['expected'], candidate, ROOT)
    assert oracle.file_sha256(source) == source_hash
    assert oracle.file_sha256(backup) == backup_hash
    assert all(oracle.file_sha256(original / name) == digest for name, digest in original_files.items())
    return {'case': case['id'], 'expected': case['expected'], 'original_database_and_sidecar_sha256': original_files,
            'backup_sha256': backup_hash, 'restored_v8_sha256': oracle.file_sha256(restored),
            'business_table_digests': before_tables, 'migration_history_preserved': True,
            'source_and_backup_unchanged': True, 'integrity_and_foreign_keys': 'passed', 'oracle': report}


def wal_drill(root):
    path = root / 'wal-test.sqlite3'
    src = HISTORY / 'scenario-pass/fixture/state.sqlite3'
    # This archived source is not opened directly; copy its sidecars too.
    for file in src.parent.glob('state.sqlite3*'):
        shutil.copy2(file, root / file.name)
    snapshot(root / 'state.sqlite3', path)
    with contextlib.closing(sqlite3.connect(path)) as writer:
        writer.execute('PRAGMA journal_mode=WAL')
        writer.execute('PRAGMA wal_autocheckpoint=0')
        writer.execute("INSERT INTO projects VALUES('restore-wal-committed')")
        writer.commit()
        writer.execute("INSERT INTO projects VALUES('restore-wal-uncommitted')")
        backup = root / 'wal-backup.sqlite3'
        snapshot(path, backup)
        with contextlib.closing(read_only(backup)) as db:
            assert db.execute("SELECT project_id FROM projects WHERE project_id LIKE 'restore-wal-%' ORDER BY project_id").fetchall() == [('restore-wal-committed',)]
            assert db.execute('PRAGMA integrity_check').fetchall() == [('ok',)]
        writer.rollback()
    return {'committed_wal_included': True, 'uncommitted_writer_excluded': True, 'backup_sha256': oracle.file_sha256(backup)}


def main():
    cases = json.loads((HISTORY / 'results.json').read_text())['plan']['cases']
    assert len(cases) == 20
    result = {'scope': 'historical v7 SQLite component backup/restore and atomic migration, not Rust integration or process recovery',
              'sqlite_version': sqlite3.sqlite_version, 'source_sha256': oracle.source_binding(ROOT)['sha256'],
              'cases': [], 'current_binary_executed': False, 'production_accepted': False}
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    output = parser.parse_args().output
    # Reserve once; do not overwrite a failed earlier rehearsal.
    with output.open('x', encoding='utf-8') as stream:
        try:
            with tempfile.TemporaryDirectory(prefix='historical-restore-') as directory:
                root = Path(directory)
                for case in cases:
                    result['cases'].append(case_drill(case, root))
                result['wal'] = wal_drill(root)
            result['passed'] = True
        except BaseException as error:
            result['passed'] = False
            result['failure'] = repr(error)
            raise
        finally:
            json.dump(result, stream, indent=2)
            stream.write('\n')
    print(f"{len(result['cases'])}/{len(cases)} historical roundtrips, WAL drill passed")


if __name__ == '__main__':
    main()
