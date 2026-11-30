"""Regressions for source-binding and retention of native CI receipts."""
from pathlib import Path
import argparse
import os
import time
from tempfile import TemporaryDirectory
from unittest.mock import patch
import contextlib
import io
import json
import subprocess
import sys
import re
import signal
import unittest

import ci
import check_native_capability as capability
import verify_native_run as oracle


class CIEvidenceTests(unittest.TestCase):
    def test_required_capability_unavailable_is_not_passed(self):
        report = json.dumps({'schema_version': 1, 'status': 'unavailable', 'required_capability': 'controller'})
        self.assertEqual(ci.gate_status('native_controller_conformance', 125, report), 'unavailable')
        self.assertEqual(ci.gate_status('tests', 125, report), 'failed')
        self.assertEqual(ci.gate_status('native_live_capability', 125, report), 'failed')
        self.assertEqual(ci.gate_status('native_controller_conformance', 125, 'not JSON'), 'failed')
        self.assertEqual(ci.gate_status('native_controller_conformance', 1, report), 'failed')
        self.assertEqual(ci.gate_status('build', 125, '', available=False), 'unavailable')

    def test_source_binding_tracks_execution_instructions_and_native_plan(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / 'planning').mkdir()
            (root / 'docs').mkdir()
            (root / '.audit').mkdir()
            (root / 'planning/native_e2e_work_items.json').write_text('{"a":1}\n')
            (root / 'AGENTS.md').write_text('no untrusted dispatch\n')
            (root / 'CLAUDE.md').write_text('obey AGENTS\n')
            (root / 'docs/ENGINEERING_PRINCIPLES.md').write_text('strict boundary\n')
            with patch.object(ci, 'ROOT', root):
                baseline = ci.source_binding()
                paths = {entry['path'] for entry in baseline['files']}
                self.assertTrue({'planning/native_e2e_work_items.json', 'AGENTS.md', 'CLAUDE.md', 'docs/ENGINEERING_PRINCIPLES.md'} <= paths)
                self.assertEqual(baseline['sha256'], oracle.source_binding(root)['sha256'])
                (root / 'docs/ENGINEERING_PRINCIPLES.md').write_text('changed boundary\n')
                self.assertNotEqual(baseline['sha256'], ci.source_binding()['sha256'])
                self.assertEqual(ci.source_binding()['sha256'], oracle.source_binding(root)['sha256'])
                (root / 'docs/ENGINEERING_PRINCIPLES.md').write_text('strict boundary\n')
                (root / 'AGENTS.md').write_text('changed auth instructions\n')
                self.assertNotEqual(baseline['sha256'], ci.source_binding()['sha256'])
                (root / 'AGENTS.md').write_text('no untrusted dispatch\n')
                (root / 'planning/native_e2e_work_items.json').write_text('{"a":2}\n')
                self.assertNotEqual(baseline['sha256'], ci.source_binding()['sha256'])
                # Prose/status and generated receipts must not invalidate a source test.
                (root / 'planning/native_e2e_work_items.json').write_text('{"a":1}\n')
                (root / 'docs/ROADMAP.md').write_text('plan updated\n')
                (root / '.audit/receipt.txt').write_text('observed\n')
                self.assertEqual(baseline['sha256'], ci.source_binding()['sha256'])

    def test_binding_tracks_build_configuration_and_governance(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            with patch.object(ci, 'ROOT', root):
                baseline = ci.source_binding()['sha256']
                for name in ('.cargo/config.toml', '.gitattributes', 'rust-toolchain', 'build.rs',
                             'docs/ADR.md', 'docs/ARCHITECTURE.md', 'docs/ARCHITECTURE_RUBRIC.md',
                             'configs/architecture_rubric.json', '.github/pull_request_template.md'):
                    with self.subTest(name=name):
                        path = root / name
                        path.parent.mkdir(parents=True, exist_ok=True)
                        path.write_text('input\n', encoding='utf-8')
                        self.assertNotEqual(baseline, ci.source_binding()['sha256'])
                        self.assertEqual(ci.source_binding()['sha256'], oracle.source_binding(root)['sha256'])
                        path.unlink()
                        self.assertEqual(baseline, ci.source_binding()['sha256'])

    def test_native_gate_never_runs_leftover_binary_without_build(self):
        with TemporaryDirectory() as temporary:
            binary = Path(temporary) / 'harness'
            binary.write_bytes(b'old binary')
            with patch.object(ci, 'run_command') as invoke:
                code, _, available = ci.run_gate('native_fault_matrix', ['old'], {}, native_binary=binary)
                invoke.assert_not_called()
            self.assertEqual(code, 125)
            self.assertFalse(available)

    def test_success_requires_cargo_executable_artifact(self):
        with TemporaryDirectory() as temporary:
            binary = Path(temporary) / 'harness'
            binary.write_bytes(b'test executable')
            self.assertIsNone(ci.native_build_identity('Finished', binary))
            artifact = {'reason': 'compiler-artifact', 'target': {'name': 'harness', 'kind': ['bin']},
                        'executable': str(binary)}
            report = ci.native_build_identity(json.dumps(artifact), binary)
            self.assertEqual(report['sha256'], ci.file_sha256(binary))
            artifact['executable'] = str(binary.with_name('other'))
            self.assertIsNone(ci.native_build_identity(json.dumps(artifact), binary))

    def test_changed_attested_binary_cannot_start_native_gate(self):
        with TemporaryDirectory() as temporary:
            binary = Path(temporary) / 'harness'
            binary.write_bytes(b'initial')
            build_identity = {'path': str(binary), 'sha256': ci.file_sha256(binary)}
            binary.write_bytes(b'changed')
            with patch.object(ci, 'run_command') as invoke:
                code, _, _ = ci.run_gate('native_fault_matrix', ['bad'], {}, native_binary=binary,
                                         build_identity=build_identity)
                invoke.assert_not_called()
            self.assertEqual(code, 1)

    def test_attested_binary_path_cannot_be_substituted_with_identical_bytes(self):
        with TemporaryDirectory() as temporary:
            binary = Path(temporary) / 'harness'
            other = binary.with_name('other')
            binary.write_bytes(b'identical')
            other.write_bytes(b'identical')
            identity = {'path': str(binary.resolve()), 'sha256': ci.file_sha256(binary)}
            with patch.object(ci, 'run_command') as invoke:
                code, _, available = ci.run_gate('native_fault_matrix', ['bad'], {}, native_binary=other,
                                                  build_identity=identity)
                invoke.assert_not_called()
            self.assertEqual(code, 1)
            self.assertTrue(available)

    def probe_report(self):
        return {'schema_version': 1, 'controlled_fixture': {'available': True},
                'controller': {'available': True}, 'restricted': {'available': False},
                'live_execution_enabled': False}

    def invoke_capability(self, report, required, conformance=None):
        args = ['check_native_capability.py', '--binary', 'mock', '--require', required]
        results = [subprocess.CompletedProcess([], 0, json.dumps(report))]
        if conformance is not None:
            args.append('--test-controller')
            results.append(subprocess.CompletedProcess([], 0, conformance))
        with patch.object(sys, 'argv', args), patch.object(capability.subprocess, 'run', side_effect=results), contextlib.redirect_stdout(io.StringIO()) as output:
            code = capability.main()
        return code, json.loads(output.getvalue())

    def test_capability_invalid_boolean_is_failed_not_available(self):
        for bad in ('false', 1, None, []):
            report = self.probe_report()
            report['controlled_fixture']['available'] = bad
            code, result = self.invoke_capability(report, 'fixture')
            self.assertEqual((code, result['status']), (1, 'failed'))

    def test_restricted_capability_requires_both_containment_flags(self):
        report = self.probe_report()
        report['restricted'] = {'available': True, 'protects_control_state': True,
                                'contains_descendants': False}
        code, result = self.invoke_capability(report, 'isolation')
        self.assertEqual((code, result['status']), (1, 'failed'))
        report['restricted']['contains_descendants'] = True
        code, result = self.invoke_capability(report, 'isolation')
        self.assertEqual((code, result['status']), (0, 'passed'))

    def test_native_gate_rechecks_binary_after_execution(self):
        with TemporaryDirectory() as temporary:
            binary = Path(temporary) / 'harness'
            binary.write_bytes(b'before')
            identity = {'path': str(binary.resolve()), 'sha256': ci.file_sha256(binary)}
            def replace(*args, **kwargs):
                binary.write_bytes(b'after')
                return subprocess.CompletedProcess([], 0, 'mock success')
            with patch.object(ci, 'run_command', side_effect=replace):
                code, output, available = ci.run_gate('native_fault_matrix', ['mock'], {}, native_binary=binary,
                                                        build_identity=identity)
            self.assertEqual((code, available), (1, True))
            self.assertIn('invalidated', output)

    def test_capability_false_remains_unavailable(self):
        code, result = self.invoke_capability(self.probe_report(), 'isolation')
        self.assertEqual((code, result['status']), (125, 'unavailable'))
        code, result = self.invoke_capability(self.probe_report(), 'fixture')
        self.assertEqual((code, result['status']), (0, 'passed'))

    def test_controller_zero_or_incomplete_test_cases_cannot_pass(self):
        names = sorted(capability.CONTROLLER_CASES)
        def test_output(cases):
            return '\n'.join([*(f'test {name} ... ok' for name in cases),
                              f'test result: ok. {len(cases)} passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.00s'])
        for cases in ([], names[:-1], [*names, names[0]]):
            code, result = self.invoke_capability(self.probe_report(), 'controller', test_output(cases))
            self.assertEqual((code, result['status']), (1, 'failed'))
        code, result = self.invoke_capability(self.probe_report(), 'controller', test_output(names))
        self.assertEqual((code, result['status']), (0, 'passed'))

    def test_timeout_retains_partial_output_and_stays_failure(self):
        failure = subprocess.TimeoutExpired(['mock'], 1, output=b'partial before timeout\n')
        with patch.object(ci, 'run_command', side_effect=failure):
            code, output, available = ci.run_gate('structure', ['mock'], {})
        self.assertEqual((code, available), (124, True))
        self.assertIn('partial before timeout', output)

    def test_wrong_or_missing_toolchain_stops_rust_gates_before_execution(self):
        channel = ci.pinned_toolchain(ci.ROOT)
        for rustc, cargo, expected in ((None, None, (125, False)),
                ('rustc 1.99.0', 'cargo 1.100.0', (1, True)),
                ('rustc 1.100.0-nightly', 'cargo 1.100.0', (1, True)),
                ('rustc 1.100.0', 'cargo 1.99.0', (1, True))):
            problem = ci.toolchain_failure(channel, rustc, cargo)
            with patch.object(ci, 'run_command') as invoke:
                code, _, available = ci.run_gate('build', ['mock'], {}, rust_preflight=problem)
                invoke.assert_not_called()
            self.assertEqual((code, available), expected)
        self.assertIsNone(ci.toolchain_failure(channel, 'rustc 1.100.0 (test)', 'cargo 1.100.0 (test)'))

    def test_gate_plan_is_ordered_and_does_not_mutate_environment(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            output = root / 'receipts'
            original_env = {'CARGO_TARGET_DIR': 'custom-target'}
            args = argparse.Namespace(native_only=False, with_native_fixtures=True,
                                      with_native=False, with_supply_chain=True,
                                      supply_chain_only=False, offline=True, codex=None)
            commands, binary, environment = ci.plan_gates(
                args, output, root=root, environment=original_env, platform_name='linux')
            names = [name for name, _ in commands]
            self.assertEqual(len(names), 34)  # source_unchanged is recorded by runner
            self.assertEqual(len(names), len(set(names)))
            self.assertEqual(names[:4], ['build', 'format', 'clippy', 'tests'])
            self.assertEqual(names[-5:], ['native_fixture_capability', 'native_oracle_negative',
                                          'native_fault_matrix', 'native_controller_conformance', 'supply_chain'])
            self.assertIn('native_guardian_component', names)
            self.assertEqual(binary, root / 'custom-target/debug/harness')
            self.assertIn('--message-format=json-render-diagnostics', commands[0][1])
            self.assertEqual(environment['CARGO_TARGET_DIR'], str(root / 'custom-target'))
            self.assertEqual(environment['CARGO_NET_OFFLINE'], 'true')
            self.assertEqual(original_env, {'CARGO_TARGET_DIR': 'custom-target'})
            self.assertFalse(output.exists())
            args.native_only = True
            args.with_supply_chain = False
            commands, _, _ = ci.plan_gates(args, output, root=root,
                                           environment=original_env, platform_name='linux')
            self.assertEqual([name for name, _ in commands], ['build', 'native_guardian_component',
                             'native_fixture_capability', 'native_oracle_negative',
                             'native_fault_matrix', 'native_controller_conformance'])
            args.with_native = True
            commands, binary, _ = ci.plan_gates(args, output, root=root,
                                                environment=original_env, platform_name='win32')
            self.assertEqual(binary.name, 'harness.exe')
            self.assertNotIn('native_guardian_component', dict(commands))
            self.assertEqual([name for name, _ in commands][-2:],
                             ['native_isolation_capability', 'native_live_capability'])
            args.native_only = args.with_native = args.with_native_fixtures = False
            args.supply_chain_only = True
            commands, binary, _ = ci.plan_gates(args, output, root=root,
                                                environment=original_env, platform_name='darwin')
            self.assertEqual(commands, [('supply_chain', ['cargo', 'deny', '--locked', '--offline', 'check'])])
            self.assertIsNone(binary)
            self.assertFalse(output.exists())

    @unittest.skipUnless(os.name == 'posix', 'POSIX owned group cleanup only')
    def test_timeout_stops_gate_descendants_and_preserves_partial_output(self):
        with TemporaryDirectory() as temporary:
            marker = Path(temporary) / 'late'
            child = "import pathlib,sys,time;time.sleep(2);pathlib.Path(sys.argv[1]).write_text('late')"
            parent = ("import subprocess,sys,time;"
                      "subprocess.Popen([sys.executable,'-I','-S','-c',sys.argv[1],sys.argv[2]]);"
                      "print('child spawned',flush=True);time.sleep(30)")
            command = [sys.executable, '-I', '-S', '-c', parent, child, str(marker)]
            with self.assertRaises(subprocess.TimeoutExpired) as caught:
                ci.run_command(command, dict(os.environ), timeout=1)
            partial = caught.exception.output or b''
            if isinstance(partial, bytes):
                partial = partial.decode('utf-8', errors='replace')
            self.assertIn('child spawned', partial)
            self.assertNotIn('cleanup not confirmed', partial)
            time.sleep(2)
            self.assertFalse(marker.exists(), 'descendant executed after gate timeout')

    @unittest.skipUnless(os.name == 'posix', 'POSIX owned group cleanup only')
    def test_timeout_cleans_group_even_when_leader_exited_with_inherited_pipe(self):
        with TemporaryDirectory() as temporary:
            marker = Path(temporary) / 'late'
            child = "import pathlib,sys,time;time.sleep(2);pathlib.Path(sys.argv[1]).write_text('late')"
            parent = ("import subprocess,sys;"
                      "subprocess.Popen([sys.executable,'-I','-S','-c',sys.argv[1],sys.argv[2]]);"
                      "print('leader exiting',flush=True)")
            command = [sys.executable, '-I', '-S', '-c', parent, child, str(marker)]
            with self.assertRaises(subprocess.TimeoutExpired) as caught:
                ci.run_command(command, dict(os.environ), timeout=1)
            partial = caught.exception.output or b''
            if isinstance(partial, bytes):
                partial = partial.decode('utf-8', errors='replace')
            self.assertIn('leader exiting', partial)
            self.assertNotIn('cleanup not confirmed', partial)
            time.sleep(2)
            self.assertFalse(marker.exists(), 'orphan executed after gate timeout')

    @unittest.skipUnless(os.name == 'posix', 'POSIX cancellation only')
    def test_sigterm_unwinds_active_owned_gate(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            ready, late = root / 'ready', root / 'late'
            worker = ("import pathlib,sys,time;pathlib.Path(sys.argv[1]).touch();"
                      "time.sleep(2);pathlib.Path(sys.argv[2]).touch()")
            runner = ("import os,signal,sys;sys.path.insert(0,sys.argv[1]);import ci;"
                      "signal.signal(signal.SIGTERM,ci.terminate_ci);"
                      "ci.run_command([sys.executable,'-I','-S','-c',*sys.argv[2:]],dict(os.environ))")
            process = subprocess.Popen([sys.executable, '-I', '-S', '-c', runner,
                                        str(ci.ROOT / 'scripts'), worker, str(ready), str(late)],
                                       stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
            try:
                deadline = time.monotonic() + 4
                while not ready.exists() and time.monotonic() < deadline:
                    time.sleep(.01)
                self.assertTrue(ready.exists(), 'owned gate never started')
                process.terminate()
                output, _ = process.communicate(timeout=5)
                self.assertEqual(process.returncode, 128 + signal.SIGTERM, output)
                time.sleep(2)
                self.assertFalse(late.exists(), 'owned gate executed after normal CI cancellation')
            finally:
                if process.poll() is None:
                    process.terminate()
                    process.wait(timeout=5)
                if process.stdout is not None:
                    process.stdout.close()

    @unittest.skipUnless(os.name == 'posix', 'POSIX cleanup failure evidence only')
    def test_cleanup_failure_does_not_erase_timeout_output(self):
        failure = subprocess.TimeoutExpired(['mock'], 1, output=b'partial\n')
        with patch.object(ci.subprocess, 'Popen') as launch, patch.object(ci.os, 'killpg', side_effect=PermissionError('denied')):
            process = launch.return_value
            process.returncode = None
            process.communicate.side_effect = failure
            with self.assertRaises(subprocess.TimeoutExpired) as caught:
                ci.run_command(['mock'], {}, timeout=1)
            self.assertIn('partial', caught.exception.output)
            self.assertIn('cleanup not confirmed', caught.exception.output)
            process.kill.assert_called_once()
            process.wait.assert_called_once_with(timeout=5)

    def test_invalid_toolchain_pin_precedes_receipt_creation(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / 'rust-toolchain.toml').write_text('[toolchain]\nchannel = "nightly"\n')
            output = root / 'receipt'
            with patch.object(ci, 'ROOT', root), patch.object(sys, 'argv', ['ci.py', '--output-dir', str(output)]), contextlib.redirect_stderr(io.StringIO()):
                with self.assertRaises(SystemExit) as caught:
                    ci.main()
            self.assertEqual(caught.exception.code, 2)
            self.assertFalse(output.exists())

    def test_non_posix_keeps_existing_direct_child_execution(self):
        result = subprocess.CompletedProcess(['mock'], 7, 'failure')
        with patch.object(ci.os, 'name', 'nt'), patch.object(ci.subprocess, 'run', return_value=result) as invoke:
            self.assertIs(ci.run_command(['mock'], {}, timeout=1), result)
        self.assertEqual(invoke.call_args.kwargs['timeout'], 1)
        self.assertNotIn('start_new_session', invoke.call_args.kwargs)

    @unittest.skipUnless(os.name == 'posix', 'POSIX child status ownership only')
    def test_sigchld_ignore_cannot_create_false_success_or_spawn(self):
        with TemporaryDirectory() as temporary:
            marker = Path(temporary) / 'effect'
            script = "import pathlib,sys;pathlib.Path(sys.argv[1]).touch();raise SystemExit(7)"
            previous = signal.signal(signal.SIGCHLD, signal.SIG_IGN)
            try:
                code, output, available = ci.run_gate('structure', [sys.executable, '-I', '-S', '-c', script, str(marker)], dict(os.environ))
            finally:
                signal.signal(signal.SIGCHLD, previous)
            self.assertEqual((code, available), (1, True))
            self.assertIn('SIGCHLD', output)
            self.assertFalse(marker.exists())
            code, _, _ = ci.run_gate('structure', [sys.executable, '-I', '-S', '-c', script, str(marker)], dict(os.environ))
            self.assertEqual(code, 7)
            self.assertTrue(marker.exists())

    def test_existing_receipts_are_not_overwritten(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary) / 'receipt'
            ci.fresh_output(root)
            evidence = root / 'results.json'
            evidence.write_text('prior failure')
            with self.assertRaisesRegex(ValueError, 'must not exist'):
                ci.fresh_output(root)
            self.assertEqual(evidence.read_text(), 'prior failure')

    def test_all_ci_artifact_uses_are_commit_pinned(self):
        workflow = (ci.ROOT / '.github/workflows/ci.yml').read_text(encoding='utf-8')
        uses = re.findall(r'^\s*(?:-\s*)?uses:\s*([^\s#]+)', workflow, flags=re.M)
        self.assertGreaterEqual(len(uses), 4)
        for action in uses:
            self.assertRegex(action, r'^[^@\s]+@[a-f0-9]{40}$')

    def test_matrix_and_supply_chain_receipts_retained_on_failure(self):
        workflow = (ci.ROOT / '.github/workflows/ci.yml').read_text(encoding='utf-8')
        self.assertIn('name: core-${{ matrix.os }}-${{ github.sha }}-${{ github.run_attempt }}', workflow)
        self.assertIn('name: supply-chain-${{ github.sha }}-${{ github.run_attempt }}', workflow)
        self.assertEqual(workflow.count('uses: actions/upload-artifact@'), 2)
        self.assertEqual(len(re.findall(r'if: always\(\)\n\s*uses: actions/upload-artifact@', workflow)), 2)
        core = workflow.split('\n  core:\n', 1)[1].split('\n  supply-chain:\n', 1)[0]
        supply = workflow.split('\n  supply-chain:\n', 1)[1].split('\n  required:\n', 1)[0]
        for job, prefix in ((core, 'ci'), (supply, 'supply')):
            self.assertIn(f'RECEIPTS=$RUNNER_TEMP/harness-{prefix}-$GITHUB_RUN_ID-$GITHUB_RUN_ATTEMPT', job)
            self.assertIn(f'path: ${{{{ runner.temp }}}}/harness-{prefix}-${{{{ github.run_id }}}}-${{{{ github.run_attempt }}}}/', job)
            self.assertIn('if-no-files-found: error', job)
            self.assertRegex(job, r'if: always\(\)\n\s*uses: actions/upload-artifact@')
        self.assertIn('needs: architecture', core)
        self.assertIn('fail-fast: false', core)
        self.assertIn('os: [ubuntu-24.04, windows-2025, macos-15]', core)
        self.assertIn('args=(--output-dir "$RECEIPTS")', core)
        self.assertRegex(core, r'if \[\[ "\$RUNNER_OS" == Linux \]\]; then\n\s+if \[\[ "\$EXTENDED_NATIVE" == true \]\]; then\n\s+args\+=\(--with-native\)\n\s+else\n\s+args\+=\(--with-native-fixtures\)\n\s+fi\n\s+fi')
        self.assertIn('python scripts/ci.py "${args[@]}"', core)
        self.assertIn('python scripts/ci.py --output-dir "$RECEIPTS" --supply-chain-only', supply)

    def test_required_ci_cannot_succeed_on_failed_or_missing_dependencies(self):
        workflow = (ci.ROOT / '.github/workflows/ci.yml').read_text(encoding='utf-8')
        required = workflow.split('\n  required:\n', 1)[1]
        self.assertIn('name: Required CI', required)
        self.assertIn('if: always()', required)
        self.assertIn('needs: [architecture, core, supply-chain]', required)
        for variable, job in (('ARCHITECTURE', 'architecture'), ('CORE', 'core'), ('SUPPLY', 'supply-chain')):
            self.assertIn(f'{variable}: ${{{{ needs.{job}.result }}}}', required)
        self.assertEqual(required.count('run: |'), 1)
        self.assertTrue(required.rstrip().endswith(
            '[[ "$ARCHITECTURE" == success && "$CORE" == success && "$SUPPLY" == success ]]'))
        self.assertNotIn('continue-on-error:', required)


if __name__ == '__main__':
    unittest.main(verbosity=2)
