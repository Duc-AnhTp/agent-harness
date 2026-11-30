"""Partial, reproducible persistence benchmark: real SQLite WAL/FULL and adapter SQL.

This is NOT a Rust, authorization, engine, allocator, or end-to-end benchmark.
Fixture contracts/checker observations are synthetic. Setup/migrations are excluded.
Each operation registers, reserves/claims, freezes, verifies, commits and reads back
one distinct run. Contention uses distinct connections to the same local DB.
"""
import argparse
import concurrent.futures
import hashlib
import json
import math
import platform
import sqlite3
import statistics
import tempfile
import threading
import time
import tracemalloc
from contextlib import contextmanager
from pathlib import Path

from test_correctness import (QUERIES, ROOT, seed, connect, POLICY, CONTRACT,
                              CHECKER, MANIFEST, EXPECTED, COVERAGE, ARTIFACT, ARTIFACT_BYTES)


@contextmanager
def transaction(db):
    db.execute('BEGIN IMMEDIATE')
    try:
        yield
        db.commit()
    except BaseException:
        db.rollback()
        raise


def configure(db):
    db.execute('PRAGMA busy_timeout=10000')
    mode = db.execute('PRAGMA journal_mode=WAL').fetchone()[0]
    if mode != 'wal':
        raise RuntimeError('WAL required')
    db.execute('PRAGMA synchronous=FULL')
    if db.execute('PRAGMA synchronous').fetchone()[0] != 2:
        raise RuntimeError('FULL durability required')


def q(db, name, args):
    cur = db.execute(QUERIES[name], args)
    if cur.rowcount != 1:
        raise RuntimeError(f'{name} affected {cur.rowcount} rows')


def event(db, r, kind):
    db.execute('INSERT INTO events(run_id,run_sequence,event_type,payload_json) SELECT ?,COALESCE(MAX(run_sequence),0)+1,?,? FROM events WHERE run_id=?', (r,kind,'{}',r))


def accepted_run(db, ident):
    r,s,a,c,v,i,e,d = (f'{ident}:{x}' for x in 'rsacvied')
    with transaction(db):
        # The Rust principal/contract validation is NOT exercised here.
        head = db.execute('SELECT policy_digest FROM project_policy_heads WHERE project_id=?', ('p',)).fetchone()
        if head != (POLICY,):
            raise RuntimeError('unexpected policy')
        q(db,'INSERT_RUN',(r,'p','task',1,CONTRACT,POLICY,1000))
        event(db,r,'run_registered')
    with transaction(db):
        q(db,'START_RUN',(r,0,1)); q(db,'START_STEP',(s,r)); q(db,'INSERT_ATTEMPT',(a,r,s,'fake',2))
        db.execute('INSERT INTO attempt_authorizations VALUES (?,?,?,?)',(a,POLICY,'owner','synthetic'))
        q(db,'RESERVE_BUDGET',(a,r,s,100)); event(db,r,'dispatch_intent')
    with transaction(db):
        db.execute('INSERT INTO dispatch_claims VALUES (?,?,?,?,?,?,?)',(a,'fake','account',ident,'1','builder',POLICY))
        event(db,r,'dispatch_claimed')
    with transaction(db):
        active = db.execute(QUERIES['ASSERT_ACTIVE_ATTEMPT'],(a,r,s,2)).fetchone()[0]
        if active != 1:
            raise RuntimeError('invalid owner')
        q(db,'COMPLETE_ATTEMPT',(a,)); q(db,'INSERT_CANDIDATE',(c,r,s,a,CONTRACT,MANIFEST,'{}'))
        q(db,'SETTLE_BUDGET',(10,'settled',a,r)); q(db,'AWAIT_VERIFICATION',(c,r,1,2)); q(db,'COMPLETE_STEP',(s,r)); event(db,r,'candidate_frozen')
    with transaction(db):
        q(db,'TRANSITION_RUN',('awaiting_verification',r,2,2))
        db.execute("INSERT INTO verification_runs(verification_id,candidate_id,run_id,contract_digest,verifier_execution_id,verifier_profile,policy_digest,state,reserved_tokens,budget_state) VALUES(?,?,?,?,?,?,?,'running',?,'held')",(v,c,r,CONTRACT,v+':exec','synthetic',POLICY,20))
        # Immediate verification commits reservation + claim atomically with
        # one journal record. Queued work has a later separate claim.
        if 'CLAIM_VERIFICATION' in QUERIES:
            q(db,'CLAIM_VERIFICATION',(v,3,2,'owner',POLICY))
            event(db,r,'verification_reserved_and_claimed')
        else:
            event(db,r,'verification_started')
    with transaction(db):
        db.execute(QUERIES['INSERT_ARTIFACT'],(ARTIFACT,len(ARTIFACT_BYTES),ARTIFACT_BYTES))
        stored = db.execute(QUERIES['SELECT_ARTIFACT_CONTENT'],(ARTIFACT,)).fetchone()[0]
        if hashlib.sha256(stored).hexdigest() != ARTIFACT:
            raise RuntimeError('artifact hash mismatch')
        db.execute('INSERT INTO verification_observations VALUES (?,?,?,?,?,?,?,?)',(v,e,i,'unit',ARTIFACT,EXPECTED,COVERAGE,CHECKER))
        q(db,'INSERT_INVOCATION',(i,c,r,s,a,CONTRACT,'unit','checker','1.0',CHECKER,EXPECTED,COVERAGE,ARTIFACT,v))
        q(db,'INSERT_EVIDENCE',(e,i,c,CONTRACT,'unit',ARTIFACT,'passed'))
        q(db,'INSERT_DECISION',(d,r,c,CONTRACT,'accepted',json.dumps([e]),'[]',v))
        db.execute("UPDATE verification_runs SET state='accepted',observed_tokens=4,budget_state='settled',report_json='{}' WHERE verification_id=?",(v,))
        q(db,'TRANSITION_RUN',('accepted',r,3,2)); event(db,r,'accepted')
    row = db.execute('SELECT state,revision,fence,current_candidate_id FROM runs WHERE run_id=?',(r,)).fetchone()
    charge = db.execute('SELECT charged FROM run_charged_tokens WHERE run_id=?',(r,)).fetchone()
    if row != ('accepted',4,2,c) or charge != (14,):
        raise RuntimeError(f'acceptance/budget mismatch: {row} {charge}')


def percentile(values, fraction):
    return sorted(values)[max(0, math.ceil(fraction*len(values))-1)]


def trial(workers, operations, *, memory=False, include_samples=False):
    with tempfile.TemporaryDirectory() as temp:
        path = Path(temp)/'benchmark.sqlite3'
        with connect(path) as db:
            configure(db); seed(db)
            # Keep the same workload on every candidate; apply its new migration
            # when present, before the timed section. Baseline only has v1/v2.
            for migration in sorted((ROOT / 'migrations').glob('*.sql')):
                version = int(migration.name.split('_',1)[0])
                if version > 2:
                    db.executescript('BEGIN IMMEDIATE;\n' + migration.read_text(encoding='utf-8') + f'\nPRAGMA user_version={version};\nCOMMIT;')
            accepted_run(db,'warmup')
        db.close()
        barrier = threading.Barrier(workers+1)
        go = threading.Event()
        def worker(index):
            db = connect(path)
            try:
                configure(db)
                barrier.wait(timeout=30)
                if not go.wait(timeout=30):
                    raise RuntimeError('benchmark start timeout')
                samples = []
                for ident in range(index,operations,workers):
                    start = time.perf_counter_ns()
                    accepted_run(db,f'run-{ident}')
                    samples.append((time.perf_counter_ns()-start)/1e6)
                return samples
            finally:
                db.close()
        if memory:
            tracemalloc.start()
        with concurrent.futures.ThreadPoolExecutor(max_workers=workers) as pool:
            futures = [pool.submit(worker,i) for i in range(workers)]
            barrier.wait(timeout=30)
            started = time.perf_counter()
            go.set()
            samples = [value for future in futures for value in future.result()]
            elapsed = time.perf_counter()-started
        peak = None
        if memory:
            _,peak = tracemalloc.get_traced_memory(); tracemalloc.stop()
        with connect(path) as db:
            accepted = db.execute("SELECT COUNT(*) FROM runs WHERE state='accepted'").fetchone()[0]
            integrity = db.execute('PRAGMA integrity_check').fetchone()[0]
            violations = list(db.execute('PRAGMA foreign_key_check'))
            if accepted != operations+1 or integrity!='ok' or violations:
                raise RuntimeError(f'postcondition failed: {accepted}, {integrity}, {violations}')
        db.close()
        if len(samples) != operations:
            raise RuntimeError('missing samples')
        result = {'workers':workers,'operations':operations,'seconds':elapsed,'ops_sec':operations/elapsed,'p50_ms':percentile(samples,.5),'p95_ms':percentile(samples,.95),'p99_ms':percentile(samples,.99),'python_tracemalloc_peak_bytes':peak}
        if include_samples:
            result['latencies_ms']=samples
        return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--operations',type=int,default=80)
    parser.add_argument('--trials',type=int,default=5)
    parser.add_argument('--output',type=Path,required=True)
    args=parser.parse_args()
    if args.operations<4 or args.trials<3:
        parser.error('at least 4 operations and 3 trials required')
    data={'scope':'partial SQLite path via production query constants; synthetic input; excludes Rust/engine/auth runtime', 'platform':platform.platform(),'python':platform.python_version(),'sqlite':sqlite3.sqlite_version,'query_sha256':hashlib.sha256((ROOT/'crates/harness-adapters/src/sqlite/queries.rs').read_bytes()).hexdigest(),'schema_sha256':{p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted((ROOT/'migrations').glob('*.sql'))},'trials':{},'median':{}}
    for workers in (1,4):
        rows=[trial(workers,args.operations) for _ in range(args.trials)]
        data['trials'][str(workers)]=rows
        data['median'][str(workers)]={k:statistics.median(r[k] for r in rows) for k in ('ops_sec','p50_ms','p95_ms','p99_ms')}
    # Trace allocations in a separate run to avoid distorting the timing trials.
    data['memory_trial']=trial(1,args.operations,memory=True)
    try:
        import resource
        rss=resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
        data['process_peak_rss_bytes']=int(rss if platform.system()=='Darwin' else rss*1024)
    except ImportError:
        data['process_peak_rss_bytes']=None
    args.output.parent.mkdir(parents=True,exist_ok=True)
    args.output.write_text(json.dumps(data,indent=2)+'\n',encoding='utf-8')
    print(json.dumps({'median':data['median'],'memory_trial':data['memory_trial'],'rss_bytes':data['process_peak_rss_bytes']},indent=2))

if __name__=='__main__':
    main()
