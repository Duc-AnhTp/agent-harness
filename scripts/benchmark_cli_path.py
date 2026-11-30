"""Benchmark the compiled Rust CLI + real auth/store + synthetic stage path.

Use the same binary build profile and parameters for baseline and candidate.
Each measured operation executes demo(pass) then reopens status in a separate
process. Includes OS process launch and local persistence. Does not exercise a
native coding agent or OS sandbox, so it is not the final production benchmark.
"""
import argparse
import concurrent.futures
import hashlib
import json
import platform
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

from benchmark_sql_path import percentile


def invoke(binary, args):
    result = subprocess.run([str(binary), *args], capture_output=True, text=True, encoding='utf-8', timeout=60, check=True)
    return json.loads(result.stdout)


def accepted(binary, database):
    t0 = time.perf_counter_ns()
    result = invoke(binary,['demo','--scenario','pass','--database',str(database)])
    restored = invoke(binary,['status','--database',str(database),'--run',result['run_id']])
    for value in (result,restored):
        if value.get('accepted') is not True or value.get('status') != 'accepted' or value.get('charged_tokens') != 120:
            raise RuntimeError('nonaccepted or accounting mismatch')
    for field in ('run_id','revision','events','evidence','decisions','charged_tokens'):
        if result[field] != restored[field]:
            raise RuntimeError(f'reopen mismatch: {field}')
    return result['run_id'],(time.perf_counter_ns()-t0)/1e6


def trial(binary, workers, operations):
    with tempfile.TemporaryDirectory() as temp:
        database=Path(temp)/'bench.sqlite3'
        accepted(binary,database)  # initialize DB and policy before measurement
        start=time.perf_counter()
        with concurrent.futures.ThreadPoolExecutor(max_workers=workers) as pool:
            samples=list(pool.map(lambda _: accepted(binary,database), range(operations)))
        elapsed=time.perf_counter()-start
        if len({r[0] for r in samples})!=operations:
            raise RuntimeError('duplicate run identity')
        timings=[r[1] for r in samples]
        return {'ops_sec':operations/elapsed,'p50_ms':percentile(timings,.5),'p95_ms':percentile(timings,.95),'p99_ms':percentile(timings,.99)}


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary',required=True,type=Path)
    parser.add_argument('--operations',default=80,type=int)
    parser.add_argument('--trials',default=5,type=int)
    parser.add_argument('--output',required=True,type=Path)
    args=parser.parse_args()
    if args.operations<4 or args.trials<3:
        parser.error('at least 4 operations and 3 trials')
    binary=args.binary.resolve()
    if not binary.is_file():
        parser.error('compiled release binary not found; build Rust first')
    report={'scope':'compiled Rust synthetic CLI auth/persistence; no live coding engine, no sandbox or native protocol execution','platform':platform.platform(),'binary_sha256':hashlib.sha256(binary.read_bytes()).hexdigest(),'operations':args.operations,'trials':{},'median':{}}
    for workers in (1,4):
        rows=[trial(binary,workers,args.operations) for _ in range(args.trials)]
        report['trials'][str(workers)]=rows
        report['median'][str(workers)]={k:statistics.median(r[k] for r in rows) for k in rows[0]}
    try:
        import resource
        rss=resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
        report['child_peak_rss_bytes']=int(rss if platform.system()=='Darwin' else rss*1024)
    except ImportError:
        report['child_peak_rss_bytes']=None
    report['allocation_footprint']='not measured; separate allocator profile required'
    args.output.parent.mkdir(parents=True,exist_ok=True)
    args.output.write_text(json.dumps(report,indent=2)+'\n',encoding='utf-8')
    print(json.dumps(report['median'],indent=2))

if __name__=='__main__':
    main()
