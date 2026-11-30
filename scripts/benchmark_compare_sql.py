"""Interleaved SQLite-only comparison using one harness across source versions.

Copies only the source SQL/migrations into disposable staging directories.
Candidate includes its atomic durable QA claim. No Rust or native benchmark.
"""
import argparse
import hashlib
import json
import math
import platform
import shutil
import sqlite3
import statistics
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
HARNESS = ('benchmark_sql_path.py', 'test_correctness.py', 'check_schema.py')
CHILD = '''import json,sys
from benchmark_sql_path import trial
r=trial(int(sys.argv[1]),int(sys.argv[2]),memory=sys.argv[3]=='memory',include_samples=sys.argv[3]!='memory')
try:
    import resource,platform
    peak=resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
    r['peak_rss_bytes']=int(peak if platform.system()=='Darwin' else peak*1024)
except ImportError:
    r['peak_rss_bytes']=None
print(json.dumps(r))
'''


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def stage(source, destination):
    destination.mkdir()
    queries = Path('crates/harness-adapters/src/sqlite/queries.rs')
    (destination / queries).parent.mkdir(parents=True)
    shutil.copyfile(source / queries, destination / queries)
    shutil.copytree(source / 'migrations', destination / 'migrations')
    (destination / 'scripts').mkdir()
    for name in HARNESS:
        shutil.copyfile(ROOT / 'scripts' / name, destination / 'scripts' / name)
    return {'queries': sha(source / queries), 'migrations': {p.name: sha(p) for p in sorted((source / 'migrations').glob('*.sql'))}}


def execute(staged, workers, operations, memory=False):
    result = subprocess.run([sys.executable, '-c', CHILD, str(workers), str(operations), 'memory' if memory else 'timed'], cwd=staged / 'scripts', capture_output=True, text=True, timeout=120)
    if result.returncode:
        raise RuntimeError(result.stderr)
    return json.loads(result.stdout)


def summarize(rows):
    samples = sorted(v for row in rows for v in row['latencies_ms'])
    def pct(fraction):
        return samples[max(0, math.ceil(fraction * len(samples)) - 1)]
    return {'ops_sec': statistics.median(row['ops_sec'] for row in rows),
            'p50_ms': pct(.5), 'p95_ms': pct(.95), 'p99_ms': pct(.99),
            'sample_count': len(samples), 'trial_p99_min_ms': min(row['p99_ms'] for row in rows),
            'trial_p99_max_ms': max(row['p99_ms'] for row in rows)}


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--baseline-root', type=Path, required=True)
    p.add_argument('--previous-root', type=Path)
    p.add_argument('--workers', type=int, choices=(1, 4), required=True)
    p.add_argument('--operations', type=int, default=200)
    p.add_argument('--trials', type=int, default=5)
    p.add_argument('--output', type=Path, required=True)
    a = p.parse_args()
    if a.operations < 200 or a.trials < 5:
        p.error('at least 200 operations and 5 trials per configuration required')
    sources = {'baseline': a.baseline_root.resolve()}
    if a.previous_root:
        sources['previous'] = a.previous_root.resolve()
    sources['candidate'] = ROOT
    labels = list(sources)
    output = {'scope': 'SQLite-only; same accepted-run workload; candidate includes atomic QA reservation + claim; not Rust/full-path',
              'platform': platform.platform(), 'python': platform.python_version(), 'sqlite': sqlite3.sqlite_version,
              'workers': a.workers, 'operations_per_trial': a.operations, 'trials_per_configuration': a.trials,
              'harness_sha256': {n: sha(ROOT / 'scripts' / n) for n in (*HARNESS, Path(__file__).name)},
              'sources': {}, 'order': [], 'trials': {label: [] for label in labels}, 'summaries': {}, 'memory': {}, 'deltas': {}}
    with tempfile.TemporaryDirectory() as temp:
        roots = {label: Path(temp) / label for label in labels}
        for label in labels:
            output['sources'][label] = stage(sources[label], roots[label])
        for turn in range(a.trials):
            offset = turn % len(labels)
            order = labels[offset:] + labels[:offset]
            if turn % 2:
                order.reverse()
            for label in order:
                row = execute(roots[label], a.workers, a.operations)
                output['trials'][label].append(row)
                output['order'].append({'trial': turn + 1, 'label': label})
                print(f'{a.workers}W trial {turn+1} {label}: {row["ops_sec"]:.2f} ops/s', flush=True)
        for label in labels:
            output['summaries'][label] = summarize(output['trials'][label])
            if a.workers == 1:
                output['memory'][label] = execute(roots[label], 1, a.operations, True)
    for reference in labels[:-1]:
        before, after = output['summaries'][reference], output['summaries']['candidate']
        deltas = {metric: 100 * (after[metric] / before[metric] - 1) for metric in ('ops_sec','p50_ms','p95_ms','p99_ms')}
        if a.workers == 1:
            before, after = output['memory'][reference], output['memory']['candidate']
            for metric in ('python_tracemalloc_peak_bytes', 'peak_rss_bytes'):
                deltas[metric] = 100 * (after[metric] / before[metric] - 1) if before[metric] and after[metric] is not None else None
        output['deltas'][reference] = {'metrics': deltas, 'over_threshold': [metric for metric, delta in deltas.items() if delta is not None and ((metric == 'ops_sec' and delta < -3) or (metric != 'ops_sec' and delta > 3))]}
    output['full_path_gate'] = 'not_run'
    output['partial_zero_regression_passed'] = not any(v['over_threshold'] for v in output['deltas'].values())
    a.output.parent.mkdir(parents=True, exist_ok=True)
    a.output.write_text(json.dumps(output, indent=2) + '\n', encoding='utf-8')
    print(json.dumps({'summaries': output['summaries'], 'deltas': output['deltas'], 'partial_zero_regression_passed': output['partial_zero_regression_passed']}, indent=2), flush=True)

if __name__ == '__main__':
    main()
