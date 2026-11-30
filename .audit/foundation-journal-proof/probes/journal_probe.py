"""Replay isolated historical copies; no current Rust binary claim."""
import hashlib
import importlib.util
import json
from pathlib import Path
import shutil
import sqlite3
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[3]
HISTORY = ROOT / '.audit/native-implementation/final-ci-optimized/native-faults'
MIGRATION = next((ROOT/'migrations').glob('0008_*.sql'))
sys.path.insert(0, str(ROOT/'scripts'))
import verify_native_run as current
spec = importlib.util.spec_from_file_location('baseline', sys.argv[1])
old = importlib.util.module_from_spec(spec)
spec.loader.exec_module(old)

def copy_case(root, case):
    src = HISTORY/case/'fixture'
    root.mkdir()
    for p in src.glob('state.sqlite3*'):
        shutil.copy2(p, root/p.name)
    candidate = src/'execution'/'candidate'
    if candidate.is_dir():
        shutil.copytree(candidate, root/'execution'/'candidate')
    db = root/'state.sqlite3'
    with sqlite3.connect(db) as connection:
        assert connection.execute('PRAGMA user_version').fetchone()[0] == 7
        connection.executescript(MIGRATION.read_text())
        connection.execute('INSERT INTO schema_migrations(version,digest) VALUES(8,?)',(hashlib.sha256(MIGRATION.read_bytes()).hexdigest(),))
        connection.execute('PRAGMA user_version=8')
        run = connection.execute('SELECT run_id FROM runs').fetchone()[0]
    connection.close()
    return db, run

cases = [
    ('event-state', 'scenario-pass', 'accepted', "UPDATE events SET payload_json=json_set(payload_json,'$.state','exited') WHERE event_type='native_observed' AND json_extract(payload_json,'$.kind')='running'"),
    ('projection-state', 'crash-after-exit-1', 'incomplete', "UPDATE native_operations SET state='running' WHERE role='builder'"),
    ('projection-quarantine', 'crash-after-exit-1', 'incomplete', "UPDATE native_operations SET quarantined=1 WHERE role='builder'"),
    ('migration-default', 'scenario-pass', 'accepted', "UPDATE schema_migrations SET digest='" + 'f'*64 + "' WHERE version=8"),
    ('event-shape', 'scenario-pass', 'accepted', "UPDATE events SET payload_json='[]' WHERE event_type='native_observed' AND json_extract(payload_json,'$.kind')='running'")]
report = []
with tempfile.TemporaryDirectory() as tmp:
    for name, case, expect, sql in cases:
        db, run = copy_case(Path(tmp)/name,case)
        with sqlite3.connect(db) as con:
            for (trigger,) in con.execute("SELECT name FROM sqlite_master WHERE type='trigger'").fetchall():
                con.execute('DROP TRIGGER "'+trigger.replace('"','""')+'"')
            con.execute(sql)
        con.close()
        def observe(module):
            try:
                args = {} if name == 'migration-default' else {'source_root': ROOT}
                r = module.result_or_error(db,run,expect,**args)
                return {'verified':r['verified'], 'error':r.get('error')}
            except Exception as error:
                return {'uncaught':type(error).__name__, 'error':str(error)}
        report.append({'probe':name,'historical_case':case,'baseline':observe(old),'candidate':observe(current)})
print(json.dumps(report,indent=2))
