"""Verify legacy V8 fixture evidence remains compatible after migration 0009.
Only test-owned DB/candidate copies are opened; no historical process resumes.
"""
import contextlib
import importlib.util
import json
from pathlib import Path
import shutil
import sqlite3
import tempfile

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location('historical_restore', ROOT/'.audit/release-closure/historical_restore_drill.py')
restore = importlib.util.module_from_spec(spec)
spec.loader.exec_module(restore)
old = json.loads((ROOT/'.audit/release-closure/historical-restore-final.json').read_text())
migration = ROOT/'migrations/0009_trusted_plan_registry.sql'
records = []
with tempfile.TemporaryDirectory() as temporary:
    for case in old['cases']:
        original = restore.HISTORY/case['case']/'fixture'
        root = Path(temporary)/case['case']; root.mkdir()
        source_hashes = {p.name: restore.oracle.file_sha256(p) for p in original.glob('state.sqlite3*') if p.is_file()}
        for name in source_hashes:
            shutil.copy2(original/name, root/name)
        db = root/'state.sqlite3'
        restore.migrate_copy(db)
        before_tables, before_history = restore.inspect(db, 8)
        with contextlib.closing(restore.read_only(db)) as reader:
            [(run_id,)] = reader.execute('SELECT run_id FROM runs').fetchall()
        candidate = root/'candidate'
        if (original/'execution/candidate').is_dir():
            shutil.copytree(original/'execution/candidate', candidate)
        before = restore.oracle.verify(db, run_id, case['expected'], candidate, ROOT, historical_v8=True)
        with contextlib.closing(sqlite3.connect(db)) as writer:
            writer.execute('PRAGMA foreign_keys=ON')
            writer.execute('PRAGMA recursive_triggers=ON')
            writer.executescript('BEGIN IMMEDIATE;\n'+migration.read_text(encoding='utf-8')+
                "\nINSERT INTO schema_migrations(version,digest) VALUES(9,'"+restore.oracle.file_sha256(migration)+"');\nPRAGMA user_version=9;")
            assert writer.execute('PRAGMA foreign_key_check').fetchall() == []
            writer.commit()
        after_tables, after_history = restore.inspect(db, 9)
        assert {name: after_tables[name] for name in before_tables} == before_tables
        assert set(after_tables)-set(before_tables) == {'approved_plans','policy_role_routes'}
        assert all(after_tables[name]['rows']==0 for name in ('approved_plans','policy_role_routes'))
        assert after_history[:8] == before_history
        after = restore.oracle.verify(db, run_id, case['expected'], candidate, ROOT)
        # Compare substantive fixture evidence, not schema/version or timestamp.
        for field in ('actual','run_state','contract_sha256','policy_sha256','snapshot','decision','accounting','operations','counts'):
            assert before[field] == after[field], (case['case'], field)
        assert all(restore.oracle.file_sha256(original/name)==digest for name,digest in source_hashes.items())
        records.append({'case':case['case'],'run_id':run_id,'actual':after['actual'],
                        'v8_v9_business_rows_equal':True,'history_preserved':True,
                        'oracle_equivalent':True,'source_unchanged':True})
print(json.dumps({'scope':'historical fixture v7 to v8 to v9 copy replay; no Rust execution','cases':records,'passed':len(records)},indent=2))
