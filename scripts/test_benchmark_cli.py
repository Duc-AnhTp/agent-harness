"""Benchmark contract tests; the entry point also runs the snapshot oracle component suite."""
import contextlib
import copy
import io
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import benchmark_compare_cli as benchmark
import benchmark_native as native


def accepted_result(database):
    return {
        "schema_version": 2, "synthetic": True, "persistence": "sqlite_wal", "database": str(database),
        "run_id": "run-1", "status": "accepted", "accepted": True, "revision": 5, "events": 7,
        "evidence": 1, "decisions": 1, "charged_tokens": 120, "token_limit": 1000, "monetary_cost": None,
    }


def synthetic_comparison(root):
    # Not observed performance. Exact deterministic inputs for verifier tests.
    for name in ('Cargo.toml', 'Cargo.lock'):
        (root / name).write_text('test build input')
    source = benchmark.source_identity(root)
    report = {'schema_version': 1, 'complete': True, 'baseline_note': 'synthetic test data',
              'build_profile_declared': 'release', 'threshold_percent': 3.0,
              'harness_sha256': benchmark.sha(Path(benchmark.__file__)),
              'inputs': {label: {'binary_sha256': 'a' * 64, 'source': source} for label in ('baseline', 'candidate')},
              'operations_per_trial': 200, 'trials_per_version_per_worker': 6,
              'order': [], 'trials': {}, 'summaries': {}, 'comparisons': {},
              'measured_zero_regression_passed': True}
    for workers in (1, 4):
        rows = {'baseline': [], 'candidate': []}
        for i in range(6):
            for label in (('baseline', 'candidate') if i % 2 == 0 else ('candidate', 'baseline')):
                report['order'].append({'workers': workers, 'pair': i + 1, 'label': label})
                rows[label].append({'workers': workers, 'operations': 200, 'seconds': 2.0, 'ops_sec': 100.0,
                    'p50_ms': 10.0, 'p95_ms': 10.0, 'p99_ms': 10.0,
                    'samples': [{'run_id': str(j), 'latency_ms': 10.0, 'demo_ms': 6.0, 'reopen_ms': 4.0} for j in range(200)],
                    'resources': {'peak_child_rss_bytes': 1000},
                    'postconditions': 'accepted/accounting/reopen/identity/integrity/foreign_keys passed'})
        summaries = {label: benchmark.summarize(trials) for label, trials in rows.items()}
        report['trials'][str(workers)] = rows
        report['summaries'][str(workers)] = summaries
        report['comparisons'][str(workers)] = benchmark.compare(summaries['baseline'], summaries['candidate'])
    return report


class BenchmarkOracleTests(unittest.TestCase):
    def test_nonzero_subprocess_never_becomes_a_sample(self):
        with self.assertRaisesRegex(benchmark.BenchmarkError, "exited 7"):
            benchmark.invoke(Path(sys.executable), ["-c", "import sys; sys.exit(7)"], "test")

    def test_successful_exit_with_invalid_json_is_rejected(self):
        with self.assertRaisesRegex(benchmark.BenchmarkError, "invalid JSON"):
            benchmark.invoke(Path(sys.executable), ["-c", "print('not JSON')"], "test")

    def test_timeout_invalidates_operation(self):
        with patch.object(benchmark.subprocess, "run", side_effect=subprocess.TimeoutExpired("probe", 60)):
            with self.assertRaisesRegex(benchmark.BenchmarkError, "TimeoutExpired"):
                benchmark.invoke(Path("binary"), [], "test")

    def test_wrong_acceptance_or_charge_or_durability_is_rejected(self):
        database = Path("/example/db.sqlite3")
        for field, value in (("accepted", False), ("charged_tokens", 0), ("synthetic", False),
                             ("persistence", "memory"), ("evidence", 0), ("events", True)):
            with self.subTest(field=field):
                result = accepted_result(database)
                result[field] = value
                with patch.object(benchmark, "invoke", return_value=result):
                    with self.assertRaises(benchmark.BenchmarkError):
                        benchmark.accepted(Path("binary"), database)

    def test_reopen_mismatch_is_rejected(self):
        database = Path("/example/db.sqlite3")
        first = accepted_result(database)
        reopened = dict(first, events=first["events"] + 1)
        with patch.object(benchmark, "invoke", side_effect=[first, reopened]):
            with self.assertRaisesRegex(benchmark.BenchmarkError, "reopen mismatch"):
                benchmark.accepted(Path("binary"), database)

    def test_missing_fields_are_rejected(self):
        result = accepted_result(Path("db"))
        del result["charged_tokens"]
        with self.assertRaisesRegex(benchmark.BenchmarkError, "missing required"):
            benchmark.validate_accepted(result, Path("db"))

    def test_rss_and_latency_regression_are_not_hidden_by_faster_throughput(self):
        before = {"ops_sec": 100.0, "p50_ms": 1.0, "p95_ms": 2.0, "p99_ms": 3.0, "median_peak_child_rss_bytes": 1000}
        after = dict(before, ops_sec=200.0, p99_ms=3.1, median_peak_child_rss_bytes=1040)
        result = benchmark.compare(before, after)
        self.assertFalse(result["measured_metrics_passed"])
        self.assertEqual(result["over_threshold"], ["p99_ms", "median_peak_child_rss_bytes"])

    def test_three_percent_boundary_and_missing_memory_remain_explicit(self):
        before = {"ops_sec": 100.0, "p50_ms": 1.0, "p95_ms": 1.0, "p99_ms": 1.0, "median_peak_child_rss_bytes": None}
        self.assertTrue(benchmark.compare(before, dict(before, ops_sec=97.0, p99_ms=1.03))["measured_metrics_passed"])
        self.assertFalse(benchmark.compare(before, dict(before, ops_sec=96.9))["measured_metrics_passed"])

    def test_missing_candidate_rss_cannot_pass_critical_gate(self):
        before = {'ops_sec': 100, 'p50_ms': 1, 'p95_ms': 1, 'p99_ms': 1, 'median_peak_child_rss_bytes': 1000}
        result = benchmark.compare(before, dict(before, median_peak_child_rss_bytes=None))
        self.assertTrue(result['measured_metrics_passed'])
        self.assertFalse(result['critical_metrics_passed'])
        self.assertEqual(result['missing_metrics'], ['median_peak_child_rss_bytes'])

    def test_invalid_raw_rss_cannot_be_hidden_by_median(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            report = synthetic_comparison(root)
            for bad in (-1, 0, True, 1.5, float('nan'), '1000', None):
                with self.subTest(bad=bad):
                    modified = copy.deepcopy(report)
                    modified['trials']['1']['candidate'][0]['resources']['peak_child_rss_bytes'] = bad
                    self.assertEqual(benchmark.verify_report(modified, root)['status'], 'unverified')
            modified = copy.deepcopy(report)
            modified['trials']['1']['candidate'][0]['resources'] = None
            self.assertIsNone(benchmark.summarize(modified['trials']['1']['candidate'])['median_peak_child_rss_bytes'])
            self.assertEqual(benchmark.verify_report(modified, root)['status'], 'unverified')

    def test_invalid_metric_is_not_a_performance_sample(self):
        before = {'ops_sec': 100, 'p50_ms': 1, 'p95_ms': 1, 'p99_ms': 1, 'median_peak_child_rss_bytes': 1000}
        for bad in (True, 0, float('nan'), float('inf'), -1):
            with self.subTest(bad=bad), self.assertRaises(benchmark.BenchmarkError):
                benchmark.compare(before, dict(before, p50_ms=bad))

    def test_embedded_python_and_fixture_assets_bind_build_identity(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            synthetic_comparison(root)
            for name in ('crates/a/src/guardian.py', 'fixtures/example.json'):
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text('before')
                before = benchmark.source_identity(root)
                path.write_text('after')
                self.assertNotEqual(before, benchmark.source_identity(root))

    def test_retained_raw_samples_are_recomputed(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            report = synthetic_comparison(root)
            self.assertEqual(benchmark.verify_report(report, root)['status'], 'passed')
            for change in (
                lambda r: r['trials']['1']['candidate'][0]['samples'].pop(),
                lambda r: r['trials']['4']['candidate'][0]['samples'][0].update(latency_ms=100),
                lambda r: r['summaries']['1']['candidate'].update(ops_sec=200),
                lambda r: r['order'].pop(),
                lambda r: r.update(measured_zero_regression_passed=False),
            ):
                bad = copy.deepcopy(report)
                change(bad)
                self.assertEqual(benchmark.verify_report(bad, root)['status'], 'unverified')
            (root / 'Cargo.toml').write_text('changed')
            self.assertEqual(benchmark.verify_report(report, root)['status'], 'unverified')

    def test_failed_raw_comparison_cannot_be_passed_by_claim(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            report = synthetic_comparison(root)
            for trial in report['trials']['1']['candidate']:
                trial['seconds'] = 3.0
                trial['ops_sec'] = 200 / 3.0
            summaries = {label: benchmark.summarize(trials) for label, trials in report['trials']['1'].items()}
            report['summaries']['1'] = summaries
            report['comparisons']['1'] = benchmark.compare(summaries['baseline'], summaries['candidate'])
            self.assertEqual(benchmark.verify_report(report, root)['status'], 'unverified')
            report['measured_zero_regression_passed'] = False
            self.assertEqual(benchmark.verify_report(report, root)['status'], 'failed')

    def test_undersized_or_unbalanced_trial_set_is_rejected(self):
        args = ["--baseline-binary", "before", "--baseline-root", ".", "--candidate-binary", "after",
                "--candidate-root", ".", "--baseline-note", "repaired comparator", "--output", "report.json"]
        for extra in (["--operations", "199"], ["--trials", "5"], ["--trials", "7"]):
            with self.subTest(extra=extra), contextlib.redirect_stderr(io.StringIO()):
                with self.assertRaises(SystemExit) as error:
                    benchmark.options([*args, *extra])
                self.assertEqual(error.exception.code, 2)

    def test_existing_receipt_is_preserved_and_new_failed_run_is_incomplete(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "report.json"
            output.write_text('{"complete":true,"measured_zero_regression_passed":true}')
            args = ["--baseline-binary", str(Path(directory) / "missing"), "--baseline-root", directory,
                    "--candidate-binary", str(Path(directory) / "also-missing"), "--candidate-root", directory,
                    "--baseline-note", "missing comparator", "--output", str(output)]
            with contextlib.redirect_stderr(io.StringIO()):
                self.assertEqual(benchmark.main(args), 2)
            self.assertEqual(json.loads(output.read_text()), {"complete": True, "measured_zero_regression_passed": True})
            fresh = output.with_name("new-report.json")
            args[-1] = str(fresh)
            with contextlib.redirect_stderr(io.StringIO()):
                self.assertEqual(benchmark.main(args), 2)
            report = json.loads(fresh.read_text())
            self.assertFalse(report["complete"])
            self.assertFalse(report["measured_zero_regression_passed"])
            self.assertIn("failure", report)


class NativeBenchmarkContractTests(unittest.TestCase):
    """Test the measurement contract without substituting for a Rust run."""

    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name).resolve()
        self.database = self.root / 'fixture' / 'state.sqlite3'
        self.run_id = 'native-test'
        self.cli = {'schema_version': 1, 'profile': 'controlled-native-fixture',
                    'run_id': self.run_id, 'database': str(self.database),
                    'live_engine': False, 'security_isolation': False, 'accepted': True,
                    'native_complete': True, 'state': 'Accepted', 'charged_tokens': 0}
        self.oracle = {'schema_version': 1, 'verified': True, 'expected': 'accepted',
                       'actual': 'accepted', 'run_state': 'accepted', 'run_id': self.run_id,
                       'database': str(self.database), 'migration_source_verified': True,
                       'accounting': {'charged_tokens': 0}}

    def assess(self, cli=None, oracle=None, **overrides):
        params = dict(run_id=self.run_id, database=self.database, exit_code=0,
                      oracle_exit_code=0, timed_out=False)
        params.update(overrides)
        return native.assess_operation(json.dumps(self.cli if cli is None else cli).encode(),
                                       json.dumps(self.oracle if oracle is None else oracle).encode(), **params)

    def test_matching_fixture_and_oracle_are_verified(self):
        result = self.assess()
        self.assertTrue(result['verified'])
        self.assertTrue(result['accepted'])
        self.assertFalse(result['false_completion'])
        self.assertEqual(result['validation_errors'], [])

    def test_zero_exit_does_not_replace_cli_acceptance(self):
        for field, value in [('accepted', False), ('accepted', 'true'), ('native_complete', False),
                             ('state', 'Failed'), ('charged_tokens', True), ('charged_tokens', 99)]:
            with self.subTest(field=field, value=value):
                self.assertFalse(self.assess(cli=dict(self.cli, **{field: value}))['verified'])

    def test_reports_must_match_identity_and_scope(self):
        for field, value in [('run_id', 'other'), ('database', 'other.sqlite3'), ('schema_version', True)]:
            with self.subTest(field=field):
                self.assertFalse(self.assess(cli=dict(self.cli, **{field: value}))['verified'])
                self.assertFalse(self.assess(oracle=dict(self.oracle, **{field: value}))['verified'])
        for field, value in [('profile', 'live'), ('live_engine', True), ('security_isolation', True)]:
            with self.subTest(field=field):
                self.assertFalse(self.assess(cli=dict(self.cli, **{field: value}))['verified'])

    def test_oracle_must_confirm_acceptance_migration_and_accounting(self):
        for field, value in [('verified', False), ('actual', 'rejected'), ('expected', 'incomplete'),
                             ('run_state', 'running'), ('migration_source_verified', False),
                             ('migration_source_verified', 'true'), ('accounting', {'charged_tokens': 1}),
                             ('accounting', {'charged_tokens': False}), ('accounting', None)]:
            with self.subTest(field=field, value=value):
                verdict = self.assess(oracle=dict(self.oracle, **{field: value}))
                self.assertFalse(verdict['verified'])
                self.assertTrue(verdict['false_completion'])

    def test_invalid_reports_and_timeout_never_verify(self):
        for bad in (b'not json', b'[]', b'null', b'\xff', b'{"accepted":false,"accepted":true}'):
            with self.subTest(bad=bad):
                params = dict(run_id=self.run_id, database=self.database, exit_code=0,
                              oracle_exit_code=0, timed_out=False)
                verdict = native.assess_operation(bad, json.dumps(self.oracle).encode(), **params)
                self.assertFalse(verdict['verified'])
                self.assertIsNone(verdict['false_completion'])
                verdict = native.assess_operation(json.dumps(self.cli).encode(), bad, **params)
                self.assertFalse(verdict['verified'])
        self.assertFalse(self.assess(timed_out=True)['verified'])
        self.assertFalse(self.assess(exit_code=7)['verified'])
        self.assertFalse(self.assess(oracle_exit_code=124)['verified'])

    def test_measurement_passes_source_root_and_retains_oracle_bytes(self):
        script = Path(native.__file__).with_name('verify_native_run.py').resolve()
        cli_bytes = json.dumps(self.cli).encode()
        oracle_bytes = json.dumps(self.oracle).encode()
        with (patch.object(native.subprocess, 'Popen') as popen,
              patch.object(native.subprocess, 'run') as invoke,
              patch.object(native, 'process_tree_rss', return_value=1024)):
            process = popen.return_value
            process.communicate.return_value = (cli_bytes, b'fixture stderr')
            process.returncode = 0
            invoke.return_value = subprocess.CompletedProcess([], 0, oracle_bytes, b'oracle stderr')
            result = native.measure_operation(Path('synthetic-binary'), self.database.parent, self.run_id, script)
        self.assertTrue(native.operation_verified(result))
        self.assertEqual(invoke.call_args.args[0][-2:], ['--source-root', str(script.parents[1])])
        self.assertEqual(result['oracle_stdout_sha256'], native.sha(self.root / (self.run_id + '.oracle.json')))
        self.assertEqual(result['oracle_stderr_sha256'], native.sha(self.root / (self.run_id + '.oracle.stderr.txt')))

    def test_timeout_retains_partial_oracle_log_and_blocks_success(self):
        script = Path(native.__file__).with_name('verify_native_run.py').resolve()
        with (patch.object(native.subprocess, 'Popen') as popen,
              patch.object(native.subprocess, 'run', side_effect=subprocess.TimeoutExpired(
                  'oracle', 15, output=b'partial stdout', stderr=b'partial stderr')),
              patch.object(native, 'process_tree_rss', return_value=1024)):
            process = popen.return_value
            process.communicate.side_effect = [subprocess.TimeoutExpired('fixture', 45),
                                                (json.dumps(self.cli).encode(), b'')]
            process.returncode = 0  # Exit raced with timeout; still invalid.
            result = native.measure_operation(Path('synthetic-binary'), self.database.parent, self.run_id, script)
        self.assertTrue(result['timed_out'])
        self.assertEqual(result['oracle_exit_code'], 124)
        self.assertFalse(native.operation_verified(result))
        self.assertEqual((self.root / (self.run_id + '.oracle.json')).read_bytes(), b'partial stdout')
        self.assertEqual((self.root / (self.run_id + '.oracle.stderr.txt')).read_bytes(), b'partial stderr')

    def test_second_timeout_keeps_fixture_bytes_and_reports_cleanup_failure(self):
        script = Path(native.__file__).with_name('verify_native_run.py').resolve()
        with (patch.object(native.subprocess, 'Popen') as popen,
              patch.object(native.subprocess, 'run') as invoke,
              patch.object(native, 'process_tree_rss', return_value=1024)):
            process = popen.return_value
            process.communicate.side_effect = [
                subprocess.TimeoutExpired('fixture', 45, output=b'partial'),
                subprocess.TimeoutExpired('fixture', 5, output=b'partial extended', stderr=b'error')]
            process.wait.side_effect = subprocess.TimeoutExpired('fixture', 5)
            process.returncode = None
            invoke.return_value = subprocess.CompletedProcess([], 1, b'{}', b'')
            result = native.measure_operation(Path('synthetic-binary'), self.database.parent, self.run_id, script)
        self.assertFalse(native.operation_verified(result))
        self.assertTrue(result['timed_out'])
        self.assertEqual(result['fixture_cleanup_error'], 'TimeoutExpired')
        self.assertEqual((self.root / (self.run_id + '.stdout.json')).read_bytes(), b'partial extended')
        self.assertEqual((self.root / (self.run_id + '.stderr.txt')).read_bytes(), b'error')

    def test_aggregate_rejects_inconsistent_reports_including_warmup(self):
        # Real aggregation with synthetic operation results. This is not a
        # native performance run; no harness binary is executed.
        for invalid_warmup_only in (False, True):
            output = self.root / ('warmup' if invalid_warmup_only else 'all-invalid')
            def fake_operation(binary, directory, run_id, script):
                valid = invalid_warmup_only and '-t0-' not in run_id
                return dict(run_id=run_id, elapsed_ms=1, exit_code=0, oracle_exit_code=0,
                            accepted=valid, verified=valid, timed_out=False, false_completion=False,
                            charged_tokens=0 if valid else 99, sampled_tree_rss_peak_bytes=1024,
                            validation_errors=[] if valid else ['synthetic_inconsistent_report'])
            args = ['benchmark_native.py', '--binary', sys.executable, '--output-dir', str(output),
                    '--trials', '2', '--operations', '4']
            with (patch.object(native, 'operation', side_effect=fake_operation),
                  patch.object(sys, 'argv', args), contextlib.redirect_stdout(io.StringIO())):
                self.assertEqual(native.main(), 1)
            report = json.loads((output / 'results.json').read_text())
            self.assertFalse(report['all_fixture_operations_verified'])
            self.assertFalse(report['production_benchmark_passed'])
            self.assertEqual([row['errors'] for row in report['summaries']], [0, 0] if invalid_warmup_only else [8, 8])
            self.assertEqual([row['warmup_errors'] for row in report['summaries']], [4, 4])
            self.assertEqual(len(json.loads((output / 'raw_trials.json').read_text())), 6)


if __name__ == "__main__":
    import test_native_snapshot
    import test_native_history

    loader = unittest.defaultTestLoader
    suite = unittest.TestSuite((loader.loadTestsFromModule(sys.modules[__name__]),
                                loader.loadTestsFromModule(test_native_snapshot),
                                loader.loadTestsFromModule(test_native_history)))
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    raise SystemExit(0 if result.wasSuccessful() else 1)
