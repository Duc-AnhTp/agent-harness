"""The same core gates run locally and on the native CI matrix.

Writes observed command outputs and exit codes. It never labels unavailable
remote CI or live-engine execution as passed.
"""
from pathlib import Path
import argparse
import datetime
import hashlib
import json
import os
import platform
import signal
import subprocess
import sys
import time
import tomllib

ROOT = Path(__file__).resolve().parents[1]


def source_binding(root=None):
    """Bind verification to executable/config/test inputs, not mutable receipts."""
    root = ROOT if root is None else Path(root).resolve()
    directories = ('crates', 'apps', 'scripts', 'migrations', 'configs', 'workflows',
                   'fixtures', 'examples', 'references', 'planning', '.github', '.cargo')
    names = ('Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', 'rustfmt.toml',
             'deny.toml', 'THIRD_PARTY_NOTICES.md', 'LICENSE', 'NOTICE',
             'AGENTS.md', 'CLAUDE.md', 'docs/ENGINEERING_PRINCIPLES.md',
             'docs/ADR.md', 'docs/ARCHITECTURE.md', 'docs/ARCHITECTURE_RUBRIC.md', '.gitattributes', 'rust-toolchain', 'build.rs')
    paths = {root / name for name in names if (root / name).is_file()}
    for name in directories:
        paths.update(path for path in (root / name).rglob('*')
                     if path.is_file() and '__pycache__' not in path.parts
                     and path.suffix != '.pyc')
    rows = [{'path': path.relative_to(root).as_posix(),
             'sha256': hashlib.sha256(path.read_bytes()).hexdigest()}
            for path in sorted(paths, key=lambda p: p.relative_to(root).as_posix())]
    digest = hashlib.sha256(json.dumps(rows, sort_keys=True, separators=(',', ':')).encode()).hexdigest()
    return {'sha256': digest, 'files': rows,
            'scope': 'source, tests, build configuration, execution instructions, architecture/ADR/principles, native plan, manifests, migrations, fixtures, tooling and dependency notices; excludes status and receipts'}


def version(command):
    try:
        return subprocess.check_output(command, cwd=ROOT, text=True, stderr=subprocess.DEVNULL, timeout=30).strip()
    except (OSError, subprocess.SubprocessError):
        return None


def advisory_snapshots():
    """Identify the standard cargo-deny advisory cache used by this project."""
    cargo_directory = Path(os.environ.get('CARGO_HOME', str(Path.home() / '.cargo')))
    database_root = cargo_directory / 'advisory-dbs'
    return [{'cache': path.name,
             'commit': version(['git', '-C', str(path), 'rev-parse', 'HEAD']),
             'commit_time': version(['git', '-C', str(path), 'log', '-1', '--format=%cI']),
             'worktree_status': version(['git', '-C', str(path), 'status', '--porcelain'])}
            for path in sorted(database_root.glob('*')) if path.is_dir()]


CAPABILITY_GATES = {
    'native_fixture_capability': 'fixture',
    'native_controller_conformance': 'controller',
    'native_isolation_capability': 'isolation',
    'native_live_capability': 'live',
}


def gate_status(name, exit_code, output, available=True):
    if not available:
        return 'unavailable'
    if exit_code == 0:
        return 'passed'
    if exit_code == 125 and name in CAPABILITY_GATES:
        try:
            report = json.loads(output)
            if (report.get('schema_version') == 1 and report.get('status') == 'unavailable'
                    and report.get('required_capability') == CAPABILITY_GATES[name]):
                return 'unavailable'
        except (ValueError, AttributeError):
            pass
    return 'failed'


NATIVE_BINARY_GATES = frozenset((*CAPABILITY_GATES, 'native_oracle_negative', 'native_fault_matrix'))
RUST_GATES = NATIVE_BINARY_GATES | frozenset((
    'build', 'format', 'clippy', 'tests', 'contract', 'engines',
    'third_party_notices', 'supply_chain',
))


def pinned_toolchain(root):
    with (root / 'rust-toolchain.toml').open('rb') as stream:
        channel = tomllib.load(stream)['toolchain']['channel']
    if not isinstance(channel, str) or len(channel.split('.')) != 3 or not all(
            part.isascii() and part.isdecimal() for part in channel.split('.')):
        raise ValueError('rust-toolchain.toml must pin an exact release')
    return channel


def toolchain_failure(channel, rustc, cargo):
    if rustc is None or cargo is None:
        return 125, f'Pinned toolchain {channel} unavailable: rustc={rustc!r}, cargo={cargo!r}', False
    for name, observed in (('rustc', rustc), ('cargo', cargo)):
        if not isinstance(observed, str) or observed.split()[:2] != [name, channel]:
            return 1, f'Pinned toolchain mismatch: expected {name} {channel}, got {observed!r}', True
    return None



def file_sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def write_json(path, value):
    pending = path.with_name(path.name + '.pending')
    pending.write_text(json.dumps(value, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    pending.replace(path)


def fresh_output(path):
    try:
        path.mkdir(parents=True, exist_ok=False)
    except FileExistsError as error:
        raise ValueError('CI output directory must not exist; preserve prior receipts and use a new run directory') from error


def native_build_identity(output, binary):
    """Cargo must identify the exact executable from this successful build."""
    matches = []
    for line in output.splitlines():
        try:
            event = json.loads(line)
        except ValueError:
            continue
        if not isinstance(event, dict) or event.get('reason') != 'compiler-artifact':
            continue
        target = event.get('target', {})
        executable = event.get('executable')
        if target.get('name') == 'harness' and 'bin' in target.get('kind', []) and executable:
            matches.append(Path(executable).resolve())
    if matches != [binary.resolve()] or not binary.is_file():
        return None
    return {'path': str(binary.resolve()), 'sha256': file_sha256(binary)}


def matches_native_binary(binary, identity):
    try:
        return (binary is not None and str(binary.resolve()) == identity['path']
                and binary.is_file() and file_sha256(binary) == identity['sha256'])
    except (OSError, RuntimeError):
        return False


def run_command(command, command_env, *, timeout=900):
    """Run a gate; on POSIX abort its owned group, not just its leader.

    This is CI cleanup for ordinary descendants, not a security sandbox. A
    descendant that deliberately starts another session is outside this scope.
    Windows retains subprocess.run's direct-child timeout semantics.
    """
    options = dict(cwd=ROOT, env=command_env, text=True, encoding='utf-8',
                   errors='replace', stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    if os.name != 'posix':
        return subprocess.run(command, timeout=timeout, **options)
    # A SIGCHLD ignore/custom reaper can discard status and invalidate PID
    # ownership. Library callers must not let another handler reap our child.
    if signal.getsignal(signal.SIGCHLD) != signal.SIG_DFL:
        raise OSError('CI requires default SIGCHLD for owned child status')
    process = subprocess.Popen(command, start_new_session=True, **options)
    try:
        output, _ = process.communicate(timeout=timeout)
        return subprocess.CompletedProcess(command, process.returncode, output)
    except BaseException as error:
        # communicate has not reaped a timed-out leader. Its unreaped PID
        # pins the group identity. Never signal a group after reaping it.
        try:
            if process.returncode is None:
                try:
                    os.killpg(process.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                except OSError as kill_error:
                    # Try to reap our direct child even if group cleanup fails.
                    process.kill()
                    process.wait(timeout=5)
                    raise kill_error
            process.wait(timeout=5)
        except (OSError, subprocess.SubprocessError) as cleanup_error:
            if isinstance(error, subprocess.TimeoutExpired):
                partial = error.output or b''
                if isinstance(partial, bytes):
                    partial = partial.decode('utf-8', errors='replace')
                error.output = partial + f'\nCI cleanup not confirmed: {cleanup_error}'
            else:
                error.add_note(f'CI cleanup not confirmed: {cleanup_error}')
        raise
    finally:
        # Do not communicate again after a timeout: an escaped descendant
        # could keep the inherited output pipe open indefinitely.
        if process.stdout is not None:
            process.stdout.close()


def run_gate(name, command, command_env, *, native_binary=None, build_identity=None,
             cargo_available=True, rust_preflight=None):
    """Execute only gates whose actual build dependency is available."""
    if name in RUST_GATES and rust_preflight is not None:
        return rust_preflight
    if name in NATIVE_BINARY_GATES:
        if build_identity is None:
            return 125, 'Native gate blocked: no executable attested by a successful build in this run', False
        if not matches_native_binary(native_binary, build_identity):
            return 1, 'Native gate blocked: attested executable path or bytes differ', True
    try:
        if name == 'third_party_notices' and not cargo_available:
            raise FileNotFoundError('Cargo unavailable: locked dependency metadata not checked')
        result = run_command(command, command_env)
        code, output = result.returncode, result.stdout
    except FileNotFoundError as error:
        return 125, str(error), False
    except OSError as error:
        return 1, str(error), True
    except subprocess.TimeoutExpired as error:
        partial = error.output or ''
        if isinstance(partial, bytes):
            partial = partial.decode('utf-8', errors='replace')
        return 124, partial + '\nCI timeout: ' + str(error), True
    if name in NATIVE_BINARY_GATES and not matches_native_binary(native_binary, build_identity):
        return 1, output + '\nNative gate invalidated: executable changed during execution', True
    return code, output, True


def gate_record(output, name, command, code, text, status, elapsed):
    data = text.encode('utf-8')
    log = output / f'{name}.txt'
    log.write_bytes(data)
    return {'name': name, 'command': command, 'exit_code': code, 'status': status,
            'elapsed_seconds': elapsed, 'log': log.name, 'log_bytes': len(data),
            'log_sha256': hashlib.sha256(data).hexdigest()}


def plan_gates(args, output, *, root, environment, platform_name):
    """Construct the ordered gate plan without creating receipts or running commands."""
    commands = [
        ("build", ["cargo", "build", "--workspace", "--locked"]),
        ("format", ["cargo", "fmt", "--all", "--", "--check"]),
        ("clippy", ["cargo", "clippy", "--workspace", "--all-targets", "--locked", "--", "-D", "warnings"]),
        ("tests", ["cargo", "test", "--workspace", "--locked"]),
        ("structure", [sys.executable, "scripts/check_structure.py"]),
        ("code_boundaries", [sys.executable, "scripts/check_code_boundaries.py"]),
        ("code_boundaries_negative", [sys.executable, "scripts/test_code_boundaries.py"]),
        ("rubric_definition", [sys.executable, "scripts/check_architecture_rubric.py"]),
        ("rubric_negative", [sys.executable, "scripts/test_architecture_rubric.py"]),
        ("sqlite_query_contract", [sys.executable, "scripts/test_sqlite_query_contract.py"]),
        ("native_plan", [sys.executable, "scripts/check_native_plan.py"]),
        ("native_plan_negative", [sys.executable, "scripts/test_native_plan.py"]),
        ("ci_evidence_negative", [sys.executable, "scripts/test_ci_evidence.py"]),
        ("architecture_negative", [sys.executable, "scripts/test_architecture.py"]),
        ("schema_v1", [sys.executable, "scripts/check_schema.py"]),
        ("correctness_v2", [sys.executable, "scripts/test_correctness.py"]),
        ("audit_runtime_v3", [sys.executable, "scripts/test_audit_runtime.py"]),
        ("verification_dispatch_v4", [sys.executable, "scripts/test_verification_dispatch.py"]),
        ("maintenance_v5", [sys.executable, "scripts/test_maintenance.py"]),
        ("accounting_v6", [sys.executable, "scripts/test_accounting_invariants.py"]),
        ("native_lifecycle_v8", [sys.executable, "scripts/test_native_lifecycle_guards.py"]),
        ("native_fault_plan", [sys.executable, "scripts/test_native_fault_plan.py"]),
        ("release_version", [sys.executable, "scripts/check_release_version.py"]),
        ("release_version_negative", [sys.executable, "scripts/test_release_version.py"]),
        ("benchmark_oracles", [sys.executable, "scripts/test_benchmark_cli.py"]),
        ("contract", ["cargo", "run", "-p", "harness-cli", "--locked", "--", "check-contract", "examples/contract.json"]),
        ("engines", ["cargo", "run", "-p", "harness-cli", "--locked", "--", "engines"]),
        ("third_party_notices", [sys.executable, "scripts/third_party_notices.py", "--check"]),
    ]
    if args.native_only:
        commands = commands[:1]
    if platform_name.startswith('linux'):
        commands.append(("native_guardian_component", [sys.executable, "scripts/test_native_guardian.py"]))
    native_binary = None
    if args.with_native or args.with_native_fixtures:
        target = (root / Path(environment.get('CARGO_TARGET_DIR', 'target'))).resolve()
        native_binary = target / 'debug' / ('harness.exe' if platform_name == 'win32' else 'harness')
        binary = str(native_binary)
        commands[0][1].append('--message-format=json-render-diagnostics')
        capability = [sys.executable, 'scripts/check_native_capability.py', '--binary', binary]
        if args.codex:
            capability.extend(['--codex', str(args.codex.resolve())])
        commands.extend([
            ('native_fixture_capability', [*capability, '--require', 'fixture']),
            ('native_oracle_negative', [sys.executable, 'scripts/test_native_oracle.py', '--binary', binary,
                                        '--output-dir', str(output / 'native-oracle')]),
            ('native_fault_matrix', [sys.executable, 'scripts/run_native_fault_matrix.py', '--binary', binary,
                                     '--output-dir', str(output / 'native-faults')]),
            ('native_controller_conformance', [*capability, '--require', 'controller', '--test-controller']),
        ])
        if args.with_native:
            commands.extend([
                ('native_isolation_capability', [*capability, '--require', 'isolation']),
                ('native_live_capability', [*capability, '--require', 'live']),
            ])
    command_env = dict(environment)
    if native_binary is not None:
        command_env['CARGO_TARGET_DIR'] = str(target)
    if args.offline:
        command_env['CARGO_NET_OFFLINE'] = 'true'
    if args.supply_chain_only:
        commands = []
    if args.with_supply_chain or args.supply_chain_only:
        commands.append(("supply_chain", ["cargo", "deny", "--locked", *(["--offline"] if args.offline else []), "check"]))
    return commands, native_binary, command_env


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--output-dir", help="New directory for receipts; defaults to a unique .audit/ci-* path")
    parser.add_argument("--with-supply-chain", action="store_true")
    parser.add_argument("--supply-chain-only", action="store_true", help="Emit the same source-bound receipt for the separate supply-chain job")
    parser.add_argument("--offline", action="store_true", help="Use cached crates/advisories and record that no advisory refresh was performed")
    parser.add_argument('--with-native-fixtures', action='store_true',
                        help='Require Linux fixture, independent oracle, fault matrix and real local-controller transport')
    parser.add_argument('--with-native', action='store_true',
                        help='Also require restricted isolation and live-engine capability; unavailable is not success')
    parser.add_argument('--native-only', action='store_true',
                        help='Build and run only the explicitly requested native gates')
    parser.add_argument('--codex', type=Path, help='Installed Codex executable for read-only version/help probe')
    args = parser.parse_args()
    if args.native_only and not (args.with_native or args.with_native_fixtures):
        parser.error('--native-only requires --with-native or --with-native-fixtures')
    if args.supply_chain_only and (args.with_supply_chain or args.with_native or args.with_native_fixtures or args.native_only):
        parser.error('--supply-chain-only cannot be combined with core/native modes')
    supply_chain = args.with_supply_chain or args.supply_chain_only
    default_output = ROOT / '.audit' / ('ci-' + datetime.datetime.now(datetime.timezone.utc).strftime('%Y%m%dT%H%M%S%fZ'))
    output = Path(args.output_dir or default_output).resolve()
    commands, native_binary, command_env = plan_gates(
        args, output, root=ROOT, environment=os.environ, platform_name=sys.platform)
    try:
        channel = pinned_toolchain(ROOT)
        fresh_output(output)
    except (OSError, ValueError, KeyError) as error:
        parser.error(str(error))
    results = []
    binding_before = source_binding()
    write_json(output / 'source_before.json', binding_before)
    git_status = version(["git", "status", "--porcelain", "--untracked-files=normal"])
    report = {
        "schema_version":2,
        "stage":"Architecture excellence candidate; no release acceptance",
        "requested_gates":[name for name, _ in commands] + ["source_unchanged"],
        "native_binary":None,
        "source_before_sha256":binding_before['sha256'],
        "source_after_sha256":None,
        "offline":args.offline,
        "advisory_freshness":("cached_snapshot_no_refresh" if args.offline else "fetch_requested_by_cargo_deny") if supply_chain else "not_requested",
        "advisory_snapshots_before":advisory_snapshots() if supply_chain else [],
        "cargo_deny":version(['cargo','deny','--version']) if supply_chain else None,
        "commit":os.getenv("GITHUB_SHA") or version(["git","rev-parse","HEAD"]),
        "git_worktree_dirty_before_run":None if git_status is None else bool(git_status),
        "github_run_id":os.getenv("GITHUB_RUN_ID"),
        "github_run_attempt":os.getenv("GITHUB_RUN_ATTEMPT"),
        "recorded_at":datetime.datetime.now(datetime.timezone(datetime.timedelta(hours=7))).isoformat(),
        "platform":platform.platform(),
        "toolchain_channel":channel,
        "rustc":version(["rustc","--version"]),
        "cargo":version(["cargo","--version"]),
        "remote_ci":"not_observed_by_this_script",
        "live_engine_conformance":"not_run",
        "native_gate_scope":("required_fixture_controller_isolation_live" if args.with_native else
                             "required_fixture_and_controller" if args.with_native_fixtures else "not_requested"),
        "production_accepted":False,
        "os_scope":"only the platform recorded by this run; no inference to other OSes",
        "running_gate":None,
        "complete":False,
        "all_requested_gates_passed":False,
        "checks":results,
    }
    rust_preflight = toolchain_failure(channel, report['rustc'], report['cargo'])
    receipt = output / 'results.json'
    write_json(receipt, report)
    for name, command in commands:
        report['running_gate'] = name
        write_json(receipt, report)
        print(f"RUNNING {name}", flush=True)
        started = time.monotonic()
        code, text, available = run_gate(
            name, command, command_env, native_binary=native_binary,
            build_identity=report['native_binary'], cargo_available=report['cargo'] is not None,
            rust_preflight=rust_preflight,
        )
        if name == 'build' and code == 0 and native_binary is not None:
            report['native_binary'] = native_build_identity(text, native_binary)
            if report['native_binary'] is None:
                code = 1
                text += '\nCargo did not attest the expected native executable; native gates are blocked'
        results.append(gate_record(output, name, command, code, text,
                                   gate_status(name, code, text, available),
                                   round(time.monotonic() - started, 3)))
        report['running_gate'] = None
        write_json(receipt, report)
        print(f"{results[-1]['status'].upper()} {name} ({results[-1]['elapsed_seconds']}s)", flush=True)
    binding_after = source_binding()
    report['advisory_snapshots_after'] = advisory_snapshots() if supply_chain else []
    write_json(output / 'source_after.json', binding_after)
    report['source_after_sha256'] = binding_after['sha256']
    stable = binding_before['sha256'] == binding_after['sha256']
    results.append(gate_record(output, 'source_unchanged', ['internal', 'sha256_before_after'],
                               0 if stable else 1,
                               'PASS: verification inputs unchanged\n' if stable else 'FAIL: verification inputs changed during gates; rerun required\n',
                               'passed' if stable else 'failed', 0))
    print(f'{"PASSED" if stable else "FAILED"} source_unchanged', flush=True)
    print(f"Receipt: {receipt}", flush=True)
    report["complete"] = True
    report["recorded_at"] = datetime.datetime.now(datetime.timezone(datetime.timedelta(hours=7))).isoformat()
    report["all_requested_gates_passed"] = all(r["exit_code"]==0 for r in results)
    write_json(receipt, report)
    return 0 if report["all_requested_gates_passed"] else 1


def terminate_ci(signum, _frame):
    # A normal CI cancellation must unwind the owned gate. SIGKILL or host
    # death cannot run this handler; incomplete receipts remain non-accepting.
    raise SystemExit(128 + signum)


if __name__ == "__main__":
    if os.name == 'posix':
        signal.signal(signal.SIGCHLD, signal.SIG_DFL)
        signal.signal(signal.SIGTERM, terminate_ci)
    raise SystemExit(main())
