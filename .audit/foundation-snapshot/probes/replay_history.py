"""Replay current and old oracle on copies of historical v7 fault fixtures."""
import hashlib, importlib.util, json, pathlib, shutil, sqlite3, sys, tempfile, zipfile
ROOT = pathlib.Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT/'scripts'))
import verify_native_run as current
ARCHIVE = pathlib.Path(sys.argv[1])
HISTORY = ROOT/'.audit/native-implementation/final-ci-optimized/native-faults'
MIGRATION = next((ROOT/'migrations').glob('0008_*.sql'))
sha = lambda p: hashlib.sha256(p.read_bytes()).hexdigest()
report={'scope':'Historical v7 native fixture copies upgraded to v8; oracle replay only, no current compiled execution', 'results':[]}
with tempfile.TemporaryDirectory() as directory:
    temp=pathlib.Path(directory)
    old_source=temp/'old_oracle.py'
    with zipfile.ZipFile(ARCHIVE) as z: old_source.write_bytes(z.read('rust-agent-harness/scripts/verify_native_run.py'))
    spec=importlib.util.spec_from_file_location('old_oracle',old_source)
    old=importlib.util.module_from_spec(spec); spec.loader.exec_module(old)
    for case in json.loads((HISTORY/'results.json').read_text())['plan']['cases']:
        src=HISTORY/case['id']/'fixture'; root=temp/case['id']; root.mkdir()
        db_path=root/'state.sqlite3'
        for p in src.glob('state.sqlite3*'): shutil.copy2(p,root/p.name)
        cand=src/'execution'/'candidate'
        if cand.is_dir(): shutil.copytree(cand,root/'execution'/'candidate')
        with sqlite3.connect(db_path) as db:
            run_id=db.execute('SELECT run_id FROM runs').fetchone()[0]
            assert db.execute('PRAGMA user_version').fetchone()[0]==7
            db.executescript(MIGRATION.read_text())
            db.execute('INSERT INTO schema_migrations(version,digest) VALUES(8,?)',(sha(MIGRATION),))
            db.execute('PRAGMA user_version=8'); db.commit()
        db.close()
        before=sha(db_path)
        a=old.result_or_error(db_path,run_id,case['expected'],source_root=ROOT)
        b=current.result_or_error(db_path,run_id,case['expected'],source_root=ROOT)
        after=sha(db_path)
        equal={k:v for k,v in a.items() if k not in ('recorded_at','limitations')}=={k:v for k,v in b.items() if k not in ('recorded_at','limitations')}
        report['results'].append({'case':case['id'],'expected':case['expected'],'original_database_sha256':sha(src/'state.sqlite3'),'v8_database_sha256':before,'unchanged':before==after,'old_verified':a.get('verified'),'new_verified':b.get('verified'),'outcome_equal_except_documented_limitations_and_timestamp':equal,'new_report':b})
report['passed']=sum(r['old_verified'] is True and r['new_verified'] is True and r['unchanged'] and r['outcome_equal_except_documented_limitations_and_timestamp'] for r in report['results'])
report['total']=len(report['results'])
print(json.dumps(report,indent=2)); sys.exit(0 if report['passed']==report['total'] else 1)
