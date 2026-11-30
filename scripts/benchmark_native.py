"""Measure real native fixture processes with an independent database/bytes oracle.

This is a reproducible measurement, not live-engine or production certification.
Every trial is retained. Sampled process-tree RSS is not an allocator profile or
an exact peak. No historical native comparator exists in the G0 baseline.
"""
from pathlib import Path
import argparse
import concurrent.futures
import hashlib
import json
import math
import os
import platform
import statistics
import subprocess
import sys
import threading
import time

from ci import source_binding


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def process_tree_rss(pid):
    pending, seen, total = [pid], set(), 0
    while pending:
        current = pending.pop()
        if current in seen:
            continue
        seen.add(current)
        try:
            status = Path(f'/proc/{current}/status').read_text()
            total += next((int(row.split()[1]) * 1024 for row in status.splitlines()
                           if row.startswith('VmRSS:')), 0)
            # Child processes may be parented to any supervisor worker thread.
            for task in Path(f'/proc/{current}/task').iterdir():
                try:
                    pending.extend(map(int, (task / 'children').read_text().split()))
                except (OSError, ValueError):
                    pass
        except (OSError, ValueError):
            pass
    return total


def percentile(values, fraction):
    return sorted(values)[max(0, math.ceil(len(values) * fraction) - 1)]


def report_object(data):
    """Decode one structured observation; malformed output is not evidence."""
    def unique(pairs):
        result = {}
        for key, value in pairs:
            if key in result:
                raise ValueError('duplicate report key')
            result[key] = value
        return result

    try:
        report = json.loads(data, object_pairs_hook=unique)
    except (ValueError, TypeError):
        return None
    return report if isinstance(report, dict) else None


def assess_operation(stdout, oracle_stdout, *, run_id, database, exit_code,
                     oracle_exit_code, timed_out):
    """Cross-check public reports, not a second implementation of the oracle.

    Exit codes are transport evidence. Acceptance needs the CLI declaration,
    independent decision, exact scope, migration binding and accounting agreement.
    A false_completion here means an uncorroborated declaration, not proof of
    a product defect when the verifier itself is unavailable.
    """
    cli = report_object(stdout)
    oracle = report_object(oracle_stdout)
    errors = []
    if timed_out:
        errors.append('fixture_timeout')
    if exit_code != 0:
        errors.append('fixture_exit')
    if oracle_exit_code != 0:
        errors.append('oracle_exit')
    accepted = cli is not None and cli.get('accepted') is True
    charged = cli.get('charged_tokens') if cli is not None else None
    if cli is None:
        errors.append('invalid_fixture_report')
    else:
        if (type(cli.get('schema_version')) is not int or cli['schema_version'] != 1
                or cli.get('profile') != 'controlled-native-fixture'
                or cli.get('run_id') != run_id or cli.get('database') != str(database)
                or cli.get('live_engine') is not False or cli.get('security_isolation') is not False):
            errors.append('fixture_scope_mismatch')
        if not accepted or cli.get('native_complete') is not True or cli.get('state') != 'Accepted':
            errors.append('fixture_acceptance_missing')
        if type(charged) is not int or charged != 0:
            errors.append('fixture_accounting_mismatch')
    if oracle is None:
        errors.append('invalid_oracle_report')
    else:
        if (type(oracle.get('schema_version')) is not int or oracle['schema_version'] != 1
                or oracle.get('run_id') != run_id or oracle.get('database') != str(database)):
            errors.append('oracle_scope_mismatch')
        if (oracle.get('verified') is not True or oracle.get('expected') != 'accepted'
                or oracle.get('actual') != 'accepted' or oracle.get('run_state') != 'accepted'):
            errors.append('oracle_acceptance_missing')
        if oracle.get('migration_source_verified') is not True:
            errors.append('oracle_migration_source_unverified')
        accounting = oracle.get('accounting')
        observed = accounting.get('charged_tokens') if isinstance(accounting, dict) else None
        if type(observed) is not int or observed != 0 or observed != charged:
            errors.append('oracle_accounting_mismatch')
    verified = not errors
    return {'accepted': accepted, 'verified': verified, 'charged_tokens': charged,
            'false_completion': None if cli is None else accepted and not verified,
            'validation_errors': errors}


def measure_operation(binary, directory, run_id, verify_script):
    started = time.perf_counter_ns()
    process = subprocess.Popen([str(binary), 'native', 'fixture', '--root', str(directory),
                                '--run', run_id], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    done, samples = threading.Event(), []

    def sample():
        while not done.is_set():
            samples.append(process_tree_rss(process.pid))
            done.wait(.005)

    monitor = threading.Thread(target=sample, daemon=True)
    monitor.start()
    timed_out = False
    cleanup_error = None
    try:
        stdout, stderr = process.communicate(timeout=45)
    except subprocess.TimeoutExpired as initial:
        timed_out = True
        stdout, stderr = initial.output or b'', initial.stderr or b''
        try:
            process.kill()  # Only the direct fixture controller; not a sandbox.
            stdout, stderr = process.communicate(timeout=5)
        except (subprocess.TimeoutExpired, OSError) as error:
            # A surviving descendant may hold the pipes. Keep partial bytes,
            # bound cleanup, and never turn a timeout into a valid sample.
            if isinstance(error, subprocess.TimeoutExpired):
                stdout, stderr = error.output or stdout, error.stderr or stderr
            for stream in (process.stdout, process.stderr):
                stream.close()
            try:
                process.wait(timeout=5)
            except (OSError, subprocess.TimeoutExpired) as wait_error:
                cleanup_error = type(wait_error).__name__
    finally:
        done.set()
        monitor.join(timeout=1)
    elapsed = (time.perf_counter_ns() - started) / 1e6
    (directory.parent / f'{run_id}.stdout.json').write_bytes(stdout)
    (directory.parent / f'{run_id}.stderr.txt').write_bytes(stderr)
    database = directory / 'state.sqlite3'
    oracle_command = [sys.executable, str(verify_script), '--database', str(database),
                      '--run', run_id, '--candidate-root', str(directory / 'execution/candidate'),
                      '--expect', 'accepted', '--source-root', str(verify_script.parents[1])]
    try:
        oracle = subprocess.run(oracle_command, capture_output=True, timeout=15)
        oracle_stdout, oracle_stderr, oracle_code = oracle.stdout, oracle.stderr, oracle.returncode
    except subprocess.TimeoutExpired as error:
        oracle_stdout, oracle_stderr, oracle_code = error.output or b'', error.stderr or b'', 124
    (directory.parent / f'{run_id}.oracle.json').write_bytes(oracle_stdout)
    (directory.parent / f'{run_id}.oracle.stderr.txt').write_bytes(oracle_stderr)
    verdict = assess_operation(stdout, oracle_stdout, run_id=run_id, database=database,
                               exit_code=process.returncode, oracle_exit_code=oracle_code,
                               timed_out=timed_out)
    return {'run_id': run_id, 'elapsed_ms': elapsed, 'exit_code': process.returncode,
            'oracle_exit_code': oracle_code, 'timed_out': timed_out,
            'fixture_cleanup_error': cleanup_error, **verdict,
            'sampled_tree_rss_peak_bytes': max(samples, default=0) or None, 'rss_samples': len(samples),
            'stdout_sha256': hashlib.sha256(stdout).hexdigest(),
            'stderr_sha256': hashlib.sha256(stderr).hexdigest(),
            'oracle_stdout_sha256': hashlib.sha256(oracle_stdout).hexdigest(),
            'oracle_stderr_sha256': hashlib.sha256(oracle_stderr).hexdigest(),
            'oracle_command': oracle_command}


def operation(binary, directory, run_id, verify_script):
    try:
        result = measure_operation(binary, directory, run_id, verify_script)
    except (OSError, subprocess.SubprocessError, ValueError) as error:
        # A failed measurement is retained and fails the run; it is never replaced
        # by a new successful sample or converted into a zero latency.
        result = {'run_id': run_id, 'elapsed_ms': None, 'exit_code': None,
                  'oracle_exit_code': None, 'accepted': False, 'verified': False,
                  'false_completion': None, 'charged_tokens': None,
                  'sampled_tree_rss_peak_bytes': None,
                  'error': {'type': type(error).__name__, 'message': str(error)}}
    (directory.parent / f'{run_id}.measurement.json').write_text(json.dumps(result, indent=2) + '\n')
    return result


def operation_verified(item):
    # Use the same postcondition for per-worker errors and the overall gate.
    return (item.get('verified') is True and item.get('accepted') is True
            and type(item.get('exit_code')) is int and item['exit_code'] == 0
            and type(item.get('oracle_exit_code')) is int and item['oracle_exit_code'] == 0
            and item.get('timed_out') is False and item.get('false_completion') is False
            and item.get('validation_errors') == []
            and type(item.get('charged_tokens')) is int and item['charged_tokens'] == 0)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, required=True)
    parser.add_argument('--output-dir', type=Path, required=True)
    parser.add_argument('--trials', type=int, default=4)
    parser.add_argument('--operations', type=int, default=8)
    args = parser.parse_args()
    if not 2 <= args.trials <= 20 or not 4 <= args.operations <= 100:
        parser.error('trials must be 2..20, operations 4..100')
    binary = args.binary.resolve(strict=True)
    output = args.output_dir.resolve()
    output.mkdir(parents=True, exist_ok=False)
    verify_script = Path(__file__).with_name('verify_native_run.py').resolve(strict=True)
    binding_before = source_binding()
    (output / 'source-before.json').write_text(json.dumps(binding_before, indent=2) + '\n')
    plan = {'schema_version': 2, 'profile': 'controlled-native-fixture',
            'binary': str(binary), 'binary_sha256': sha(binary),
            'harness_sha256': sha(__file__), 'oracle_sha256': sha(verify_script),
            'source_before_sha256': binding_before['sha256'],
            'workers': [1, 4], 'trials_per_worker': args.trials,
            'operations_per_trial': args.operations, 'warmup_trials_per_worker': 1,
            'all_raw_trials_retained': True, 'no_optional_extension': True,
            'platform': platform.platform(), 'cpu_count': os.cpu_count(),
            'rss_sampling_interval_seconds': .005,
            'native_regression_comparator': None, 'non_regression_3_percent': 'unavailable_no_native_baseline',
            'rust_allocator_profile': 'unavailable_no_allocator_profiler',
            'live_engine_cost': 'not_measured', 'monetary_cost': None}
    (output / 'plan.json').write_text(json.dumps(plan, indent=2) + '\n')
    raw, summaries = [], []
    for workers in plan['workers']:
        measured = []
        for trial in range(args.trials + 1):
            directory = output / f'workers-{workers}-trial-{trial}'
            directory.mkdir()
            started = time.perf_counter()
            with concurrent.futures.ThreadPoolExecutor(max_workers=workers) as pool:
                futures = [pool.submit(operation, binary, directory / f'operation-{n}',
                                       f'native-w{workers}-t{trial}-n{n}', verify_script)
                           for n in range(args.operations)]
                observations = [future.result() for future in futures]
            seconds = time.perf_counter() - started
            row = {'workers': workers, 'trial': trial, 'warmup': trial == 0,
                   'seconds_including_oracle': seconds,
                   'ops_sec_including_oracle': args.operations / seconds,
                   'observations': observations}
            raw.append(row)
            (output / 'raw_trials.json').write_text(json.dumps(raw, indent=2) + '\n')
            if trial:
                measured.append(row)
        observations = [item for trial in measured for item in trial['observations']]
        latencies = [item['elapsed_ms'] for item in observations if item['elapsed_ms'] is not None]
        rss_peaks = [item['sampled_tree_rss_peak_bytes'] for item in observations if item['sampled_tree_rss_peak_bytes'] is not None]
        declared = sum(item['accepted'] for item in observations)
        false = sum(item['false_completion'] is True for item in observations)
        z = 1.959963984540054
        if declared:
            rate = false / declared
            denominator = 1 + z * z / declared
            center = (rate + z * z / (2 * declared)) / denominator
            radius = z * math.sqrt(rate * (1 - rate) / declared + z * z / (4 * declared * declared)) / denominator
            interval = [max(0, center - radius), min(1, center + radius)]
        else:
            interval = None
        summaries.append({'workers': workers, 'measured_operations': len(observations),
                          'median_ops_sec_including_oracle': statistics.median(row['ops_sec_including_oracle'] for row in measured),
                          'latency_sample_count': len(latencies),
                          'p50_ms': percentile(latencies, .5) if latencies else None,
                          'p95_ms': percentile(latencies, .95) if latencies else None,
                          'p99_ms': percentile(latencies, .99) if latencies else None,
                          'maximum_sampled_per_operation_tree_rss_bytes': max(rss_peaks, default=None),
                          'errors': sum(not operation_verified(item) for item in observations),
                          'warmup_errors': sum(not operation_verified(item) for trial in raw
                                               if trial['workers'] == workers and trial['warmup']
                                               for item in trial['observations']),
                          'accepted_declarations': declared,
                          'observed_false_completions': false,
                          'false_completion_outcomes_unknown': sum(item['false_completion'] is None for item in observations),
                          'nominal_binomial_95pct_wilson_interval': interval})
    binding_after = source_binding()
    (output / 'source-after.json').write_text(json.dumps(binding_after, indent=2) + '\n')
    stable = (sha(binary) == plan['binary_sha256'] and sha(verify_script) == plan['oracle_sha256']
              and sha(__file__) == plan['harness_sha256'] and binding_before['sha256'] == binding_after['sha256'])
    passed = stable and all(operation_verified(item)
                            for trial in raw for item in trial['observations'])
    result = {'plan': plan, 'source_and_binary_unchanged': stable, 'summaries': summaries,
              'all_fixture_operations_verified': passed, 'production_benchmark_passed': False,
              'limitations': ['fixture has no model inference or monetary billing',
                              'RSS is sampled and can miss short process peaks',
                              'latency covers CLI fixture setup and native work; throughput also includes independent oracle; failed trials are retained and invalidate verification',
                              'no native comparator exists in supplied G0 archive',
                              'Wilson intervals are descriptive; repeated runs of one fixture are correlated and do not cover new tasks',
                              'false completion means a CLI acceptance declaration without matching required evidence, not necessarily a confirmed product defect',
                              'zero observed false completions is not proof of zero future error probability']}
    (output / 'results.json').write_text(json.dumps(result, indent=2) + '\n')
    print(json.dumps(result, indent=2))
    return 0 if passed else 1


if __name__ == '__main__':
    raise SystemExit(main())
