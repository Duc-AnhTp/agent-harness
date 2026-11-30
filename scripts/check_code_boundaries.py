"""Guard deliberately narrow Rust port and module boundaries (textual, not semantic).

The exact capability membership is a reviewed contract, not a line-count rule.
Keep behavior, compiler, Clippy and native fault gates separate. A deliberate
contract change requires updating its caller, review rationale and regression.
"""
from pathlib import Path
import argparse
import hashlib
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
APP = 'crates/harness-application/src/'
SQLITE = 'crates/harness-adapters/src/sqlite/'
PORTS = {
    'persistence.rs': {
        'RunReader': {'load_run'},
        'RunDetailReader': {'load_contract', 'load_attempt_lease', 'inspect_dispatch',
                            'load_verification_lease', 'inspect_verification_dispatch'},
        'RunRegistrationStore': {'create_run'},
        'BuilderStore': {'claim_dispatch', 'record_failure'},
        'BuilderLifecycleStore': {'begin_attempt', 'freeze_candidate'},
        'VerificationStore': {'claim_verification_dispatch', 'interrupt_verification'},
        'VerificationLifecycleStore': {'begin_verification', 'abandon_unclaimed_verification',
                                       'commit_verification'},
        'RetryStore': {'acknowledge_retry'},
    },
    'maintenance.rs': {
        'MaintenanceStore': {'settle_synthetic_terminal_usage'},
        'BuilderAbandonmentStore': {'abandon_unclaimed_builder'},
    },
    'native_journal.rs': {
        'NativeDispatchJournal': {'prepare_native', 'claim_native'},
        'NativeOperationReader': {'load_native', 'list_native'},
        'NativeObservationWriter': {'observe_native'},
        'ContinuationStore': {'issue_continuation', 'claim_continuation'},
    },
    'native_process.rs': {
        'ProcessSupervisor': {'capability', 'start'},
        'ProcessInventory': {'inspect', 'inspect_tree'},
    },
    'native_run/stages.rs': {
        'NativeBuilderStage': {'prepare_builder', 'collect_builder'},
        'NativeCheckerStage': {'prepare_checker', 'collect_checker'},
        'ProcessReceiptCodec': {'encode_receipt'},
    },
}
# A reviewed port signature/default-body change requires explicit architecture review.
# Normalization ignores whitespace and full-line comments. This is a drift alarm,
# not Rust parsing, semantic verification, or a malicious-code security boundary.
PORT_CONTRACT_SHA256 = {
    'RunReader': '854b71fac908a372f084e6ce09ad34242ee8f99ab9b3375c601e48da6f132c51',
    'RunDetailReader': 'ae8244316def5e11d0478924b71b537c1366946cff731f4e13a3fae8c6e7b9e2',
    'RunRegistrationStore': '3bcf073fa8616030c79a8551b8feb22da91326f1cb4eb383144c060554c01107',
    'BuilderStore': '7f761b7618ae7f240907f1a6edcbb1d10c0f85a1fbb09aed76d1c534531a2f61',
    'BuilderLifecycleStore': '5180b29b6a748cd27ff98f1b24c3208a4198304791aa9403413fcecb81861986',
    'VerificationStore': 'a7dbdb572e3f62a27400a25d0d6593b3bc242978f14c04206af6f18850c69a25',
    'VerificationLifecycleStore': 'f89f573d063977fe3386e9ec4e7b29adff93ff1490281e6befdd95808779edf4',
    'RetryStore': 'b448cd2c607f29c50decba98663f3b6d9d1b0a8dd893a7c1f3ac1c3d9cef6207',
    'MaintenanceStore': 'ac7cb08838588466e265790f0b8937fc7db22ad0f4d9702c298dea9f67c5d811',
    'BuilderAbandonmentStore': '23ab013eb81cb57f31445f089056ee652912c3ef3bc9d0e57e7d0e3fb2a3be5d',
    'NativeDispatchJournal': '345fe27ea9708f8d4ed30504866e1de06c23c6ca221b4d2041a4893d34be573c',
    'NativeOperationReader': 'df117e4ca1a7e5048ff1b11bc84461b56f6fc8b2acbabff256044548ea206401',
    'NativeObservationWriter': '1214441f66b364c3f5d9f95969a906f90342c1a5ed61a177604bc937f6fcaa7c',
    'ContinuationStore': 'faa39bbaaa9eca89a847aec5cc81175fc019c653b998bcd9c7bdc9ce1bd6fba2',
    'ProcessSupervisor': '50a5385954aaa88fcbe55982ac0a15c91fed3f120bbb85646d57824094d704bf',
    'ProcessInventory': '5a7b3c3dc4c42b59b9301a7014ee78875479542a9fb1a8d7ceeb89f50f44090a',
    'NativeBuilderStage': '97467fedd5d7c5936e1c33974ec81ef6f4bd35b5bd869e255dec6cf9a4e7e3ff',
    'NativeCheckerStage': '5df3404ba1566dbb34f770295718c862ae1d6055fdb578f16e2ebf1f3da51d5f',
    'ProcessReceiptCodec': 'bfbe0e32570fd23d0b80512486f7936f4e311e2f7d26743a165e9b36ffcdd293',
}
# Append-only migration bytes. New migrations require a reviewed entry; never
# regenerate old hashes merely to make a failing gate green.
MIGRATION_SHA256 = {
    'migrations/0001_foundation.sql': 'bb3d272fd049053a21824beb18b7c6952311203ac2a387dd47fea1b9679201bf',
    'migrations/0002_correctness.sql': '5caf314ffe28ad0a626159e774607f04e39c72714eb9bb8ac4a337f2afdb1256',
    'migrations/0003_rejection_guard.sql': '42f450d4a7154f7a2f51fe4e04583e083153caab9e87cc5b6c017de8888fbea1',
    'migrations/0004_verification_dispatch.sql': '6afa05b90664a399c475d1a9a283439fb6792c448186e23f6f795d22f81f909b',
    'migrations/0005_maintenance.sql': 'cc9d7f8f5e10fe45c23917334f19ed79f42df7c58664d6a1f5216443ace8aeaf',
    'migrations/0006_accounting_invariants.sql': '01f7df768bceb33a8e6f51f633b3499c9b69db9bbaf9597c5ca10cd705518707',
    'migrations/0007_native_journal.sql': 'face47d260706b62ccbe6094653cfbc6b1a9c35774eb4f73e734a1b44fe2d329',
    'migrations/0008_native_lifecycle_guards.sql': '81ce752176e2c65791bd9116fb59b76b8b041f2b8e0260b43462e5cdb657dcb1',
    'migrations/0009_trusted_plan_registry.sql': 'a776f43d49fc16b7119b941952686858c0e9b9b5e2946ef1cd5d689e4d305447',
}
CORE_SOURCES = ('crates/harness-domain/src', 'crates/harness-application/src')
STATE_STORE_CALLERS = {'persistence.rs', 'run_executor.rs'}
SQLITE_OWNERS = {
    'connection.rs': {'connect', 'connect_read_only', 'connect_existing', 'configure_writer', 'db'},
    'schema.rs': {'ensure_schema', 'migrate_schema', 'validate_schema_history',
                  'validate_foreign_keys', 'require_current_schema'},
    'policy.rs': {'install_policy', 'current_policy'},
    'journal.rs': {'append_event'},
    'projection.rs': {'run_view', 'assert_lease'},
}
REQUIRED_FILES = {APP + p for p in PORTS} | {SQLITE + p for p in SQLITE_OWNERS} | {
    APP + 'native_run.rs', APP + 'native_run/driver.rs', APP + 'native_recovery.rs',
    APP + 'native_process/identity.rs', APP + 'execution.rs', APP + 'run_executor.rs',
    SQLITE + 'mod.rs', 'apps/harness-cli/src/native.rs', 'apps/harness-cli/src/main.rs',
    'apps/harness-cli/src/native_controller.rs', 'docs/ENGINEERING_PRINCIPLES.md',
    'configs/architecture_rubric.json', 'docs/ARCHITECTURE_RUBRIC.md',
    SQLITE + 'native.rs', SQLITE + 'native/observations.rs',
    SQLITE + 'native/receipt.rs', SQLITE + 'native/metering.rs',
    'AGENTS.md', 'CLAUDE.md', '.github/pull_request_template.md', '.github/workflows/ci.yml',
    '.gitattributes',
} | set(MIGRATION_SHA256)


class BoundaryError(ValueError):
    pass


def require(condition, message):
    if not condition:
        raise BoundaryError(message)


def block(text, declaration):
    """Read a conventional rustfmt top-level declaration with an unindented end.

    Reject missing/duplicate or inline definitions of guarded declarations.
    This intentionally is not a general Rust lexer; cargo is the syntax gate.
    """
    pattern = rf'(?m)^\s*{declaration}[^\n]*\{{\s*\n'
    matches = list(re.finditer(pattern, text))
    require(len(matches) == 1, f'missing/duplicate guarded declaration: {declaration}')
    tail = text[matches[0].end():]
    end = re.search(r'(?m)^}\s*$', tail)
    require(end is not None, f'unterminated guarded declaration: {declaration}')
    return tail[:end.start()]


def methods(body):
    return re.findall(r'(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+(\w+)\s*\(', body)


def canonical(text):
    return re.sub(r'\s+', '', '\n'.join(line for line in text.splitlines()
                                       if not line.lstrip().startswith('//')))


def contract_digest(text):
    return hashlib.sha256(canonical(text).encode()).hexdigest()


def require_ports(source, expected):
    for trait, allowed in expected.items():
        require(re.search(rf'(?m)^pub trait {trait}: Send \+ Sync \{{\s*$', source),
                f'{trait}: unexpected supertrait or declaration')
        body = block(source, rf'pub trait {trait}\b')
        found = methods(body)
        require(len(found) == len(allowed) and set(found) == allowed,
                f'{trait}: expected {sorted(allowed)}, found {sorted(found)}')
        require(contract_digest(body) == PORT_CONTRACT_SHA256[trait],
                f'{trait}: reviewed signature/default-body contract drift')


def require_fields(source, struct, expected, *, private=False):
    body = block(source, rf'pub struct {struct}\b')
    visibility = '' if private else r'pub\s+'
    fields = re.findall(r'(?m)^\s*' + visibility + r'(\w+)\s*:\s*([^,\n]+),', body)
    declared = re.findall(r'(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?(\w+)\s*:', body)
    require(len(declared) == len(fields), f'{struct}: unexpected field visibility')
    require(len(fields) == len(expected) and dict(fields) == expected,
            f'{struct}: capability fields differ from reviewed composition')
    # Reject inline extra fields that the line-oriented field scan could miss.
    expected_body = ''.join(('' if private else 'pub ') + name + ':' + typ + ','
                            for name, typ in expected.items())
    require(canonical(body) == canonical(expected_body),
            f'{struct}: capability fields differ from reviewed composition')


def reject_names(text, names, label):
    # Drop full-line comments only; this is deliberately a conservative textual
    # guard on small authority-facing files, not a broad semantic policy scan.
    code = '\n'.join(line for line in text.splitlines() if not line.lstrip().startswith('//'))
    for name in names:
        require(not re.search(r'\b' + re.escape(name) + r'\b', code),
                f'{label}: unexpected capability {name}')


def check_core_sources(root):
    # This is a focused sentinel for accidental direct std I/O, not a lexer or
    # compiler. Paths/Instant/atomic cancellation in application are allowed.
    for directory in CORE_SOURCES:
        folder = root / directory
        require(folder.is_dir(), f'missing core source directory: {directory}')
        paths = sorted(folder.rglob('*.rs'))
        require(paths, f'empty core source directory: {directory}')
        modules = 'fs|io|net|process|env|os|thread'
        if directory.endswith('harness-domain/src'):
            modules += '|time'
        direct = rf'\bstd\s*::\s*(?:{modules})\b'
        grouped = rf'\bstd\s*::\s*\{{[^;]*?\b(?:{modules})\b'
        for path in paths:
            code = '\n'.join(line for line in path.read_text(encoding='utf-8').splitlines()
                             if not line.lstrip().startswith('//'))
            require(not (re.search(direct, code) or re.search(grouped, code)),
                    f'{path.relative_to(root)}: direct std I/O or platform coupling in core')
            if directory.endswith('harness-application/src') and path.relative_to(folder).as_posix() not in STATE_STORE_CALLERS:
                reject_names(code, {'StateStore'}, str(path.relative_to(root)))
            if directory.endswith('harness-application/src') and path.relative_to(folder).as_posix() not in {'persistence.rs', 'native_run.rs'}:
                reject_names(code, {'NativeWorkflowStore'}, str(path.relative_to(root)))


def check_governance(root, files):
    actual = {p.relative_to(root).as_posix() for p in (root / 'migrations').glob('*.sql')}
    require(actual == set(MIGRATION_SHA256), 'migration inventory differs from reviewed history')
    for path, expected in MIGRATION_SHA256.items():
        require(hashlib.sha256((root / path).read_bytes()).hexdigest() == expected,
                f'{path}: historical migration bytes changed')
    require('/migrations/*.sql text eol=lf' in files['.gitattributes'].splitlines(),
            'migration LF checkout policy missing')
    workflow = files['.github/workflows/ci.yml']
    require('  architecture:\n' in workflow and '    needs: architecture\n' in workflow,
            'independent architecture job or core dependency missing')
    architecture = workflow.split('  architecture:\n', 1)[1].split('  core:\n', 1)[0]
    require(not re.search(r'(?m)^\s*if:', architecture), 'architecture job must not be conditional')
    for script in ('check_structure.py', 'check_code_boundaries.py', 'test_code_boundaries.py', 'test_architecture.py',
                   'check_architecture_rubric.py', 'test_architecture_rubric.py'):
        require(f'run: python scripts/{script}' in architecture,
                f'architecture workflow does not run {script}')
    require('continue-on-error:' not in workflow, 'CI must not allow failures')
    template = files['.github/pull_request_template.md']
    for principle in ('KISS', 'YAGNI', 'Rule of Three', 'SoC', 'SRP', 'High Cohesion / Low Coupling',
                      'Composition', 'DIP', 'CQS', 'Fail Fast', 'POLA'):
        require(f'- [ ] {principle}:' in template, f'PR review missing {principle}')


def check(root=ROOT):
    root = Path(root)
    files = {name: (root / name).read_text(encoding='utf-8') for name in REQUIRED_FILES}
    check_governance(root, files)
    check_core_sources(root)
    for path, expected in PORTS.items():
        require_ports(files[APP + path], expected)
    persistence = files[APP + 'persistence.rs']
    require('pubtraitNativeWorkflowStore:RunReader+RunRegistrationStore+BuilderLifecycleStore+VerificationLifecycleStore{}' in canonical(persistence),
            'NativeWorkflowStore must remain a seven-method composition')
    require('pubtraitStateStore:NativeWorkflowStore+BuilderStore+VerificationStore{}' in canonical(persistence),
            'StateStore must remain a method-free fresh-run composition, without RetryStore')
    driver = files[APP + 'native_run/driver.rs']
    require_fields(driver, 'NativeExecutionDriver', {
        'dispatch': "&'a dyn NativeDispatchJournal", 'observations': "&'a dyn NativeObservationWriter",
        'supervisor': "&'a dyn ProcessSupervisor", 'receipt_codec': "&'a dyn ProcessReceiptCodec",
        'checkpoints': "&'a dyn NativeCheckpoints",
    }, private=True)
    reject_names(driver, {'StateStore', 'RetryStore', 'ContinuationStore', 'NativeOperationReader',
                          'create_run', 'freeze_candidate', 'commit_verification',
                          'begin_attempt', 'begin_verification', 'acknowledge_retry'}, 'native execution driver')
    coordinator = files[APP + 'native_run.rs']
    require_fields(coordinator, 'NativeRunExecutor', {
        'store': "&'a dyn NativeWorkflowStore", 'maintenance': "&'a dyn crate::maintenance::BuilderAbandonmentStore",
        'policies': "&'a dyn PolicyRepository", 'builder': "&'a dyn NativeBuilderStage",
        'checker': "&'a dyn NativeCheckerStage", 'execution': "NativeExecutionDriver<'a>",
    })
    reject_names(coordinator, {'NativeJournal', 'NativeStages', 'NativeDispatchPermit', 'MaintenanceStore', 'RunDetailReader',
                               'prepare_native', 'observe_native', 'claim_native'}, 'native coordinator')
    recovery = files[APP + 'native_recovery.rs']
    require_fields(recovery, 'NativeInventoryReader', {
        'reader': "&'a dyn NativeOperationReader", 'inventory': "&'a dyn ProcessInventory",
    })
    require_fields(recovery, 'NativeReconciler', {
        'inspection': "NativeInventoryReader<'a>", 'observations': "&'a dyn NativeObservationWriter",
        'hasher': "&'a dyn NativeInventoryHasher",
    })
    reject_names(recovery, {'StateStore', 'NativeDispatchJournal', 'NativeDispatchPermit',
                            'ProcessSupervisor', 'ContinuationStore', 'SpawnRequest',
                            'prepare_native', 'claim_native'}, 'native recovery')
    inspect = block(recovery, r"impl NativeInventoryReader<'_>")
    reject_names(inspect, {'NativeObservationWriter', 'observe_native', 'reconcile_stopped'}, 'read-only inventory')
    require('journal: &dyn NativeDispatchJournal,' in files[APP + 'native_journal.rs'],
            'native permit minting must depend on dispatch journal only')
    require('store: &(impl BuilderStore + ?Sized),' in files[APP + 'execution.rs'],
            'builder permit minting must use BuilderStore')
    require(files[APP + 'run_executor.rs'].count('store: &(impl VerificationStore + ?Sized),') == 1
            and files[APP + 'run_executor.rs'].count('store: &(impl VerificationLifecycleStore + ?Sized),') == 1,
            'verification permit minting must use the appropriate claim or reserve port')
    for path in (APP + 'native_journal.rs', APP + 'native_run/stages.rs'):
        reject_names(files[path], {'NativeJournal', 'NativeStages'}, path)
    root_mod = files[SQLITE + 'mod.rs']
    for name, owned in SQLITE_OWNERS.items():
        require(f'mod {Path(name).stem};' in root_mod, f'SQLite module not wired: {name}')
        require(owned <= set(methods(files[SQLITE + name])), f'SQLite owner missing behavior: {name}')
        require(not (owned & set(methods(root_mod))), f'SQLite behavior moved back into facade: {name}')
    require('pub use identity::{identity_text, parse_process_identity, ProcessIdentity};' in files[APP + 'native_process.rs'],
            'process identity codec must be owned by the process contract')
    cli = files['apps/harness-cli/src/native.rs']
    require('let inspector = NativeInventoryReader {' in cli and 'inspector.inspect(' in cli,
            'native status must compose the read-only inspection use case')
    # A query gets neither a writer handle nor migration authority. The checks
    # are focused drift alarms; the Rust/SQLite behavioral tests are independent.
    main = files['apps/harness-cli/src/main.rs']
    status = main.split('Command::Status { database, run } => {', 1)[1].split('Command::Migrate', 1)[0]
    query = block(cli, r'async fn inspect\b')
    for label, body in (('status', status), ('native inspect', query)):
        require('RunId::new(run)?' in body and 'SqliteStore::open_read_only(' in body
                and body.index('RunId::new(run)?') < body.index('SqliteStore::open_read_only('),
                f'{label}: validate ID before read-only open')
        require('SqliteStore::open(' not in body and 'migrate_existing' not in body,
                f'{label}: query cannot open a writer or migrate')
    backup = cli.split('NativeCommand::Backup { database, output } => {', 1)[1].split('async fn fixture', 1)[0]
    require('SqliteStore::backup_existing(' in backup and 'SqliteStore::open(' not in backup,
            'native backup: source must not open a writer or migrate')
    read = block(files[SQLITE + 'connection.rs'], r'pub\(super\) fn connect_read_only\b')
    require('OpenFlags::SQLITE_OPEN_READ_ONLY' in read and '"query_only", true' in read,
            'query connection requires read-only flags and query_only')
    reject_names(read, {'SQLITE_OPEN_READ_WRITE', 'SQLITE_OPEN_CREATE', 'configure_writer', 'journal_mode'}, 'query connection')
    require('require_current_schema(&mut connection)?;' in root_mod and 'connect_read_only(path.as_ref())?' in root_mod,
            'query handle must validate existing current schema')
    schema_read = block(files[SQLITE + 'schema.rs'], r'pub\(super\) fn require_current_schema\b')
    reject_names(schema_read, {'migrate_schema', 'ensure_schema', 'execute_batch', 'pragma_update'}, 'query schema validation')
    require('reconciler.reconcile_run(&principal, &run).await?' in cli,
            'CLI must delegate reconciliation transition to application')
    reject_names(cli, {'observe_native', 'NativeObservationWriter'}, 'CLI native command')
    receipt = files[SQLITE + 'native/receipt.rs']
    reject_names(receipt, {'Connection', 'Transaction', 'execute', 'query_row'}, 'pure receipt validation')
    require('fn validate_exit_receipt(' in receipt and 'fn record_terminal_usage(' in files[SQLITE + 'native/metering.rs'],
            'native receipt and metering ownership missing')
    require('use super::receipt::{observation_payload, validate_exit_receipt};' in files[SQLITE + 'native/observations.rs'],
            'observation transaction must delegate receipt validation')
    controller = files['apps/harness-cli/src/native_controller.rs']
    require('async fn status(store: &impl RunReader,' in controller
            and 'async fn inventory(store: &impl NativeOperationReader,' in controller,
            'controller queries must use reader contracts')
    for name in ('AGENTS.md', 'CLAUDE.md'):
        require('docs/ENGINEERING_PRINCIPLES.md' in files[name], f'{name}: canonical principles link missing')
        require('docs/ARCHITECTURE_RUBRIC.md' in files[name], f'{name}: canonical rubric link missing')
    require('docs/ARCHITECTURE_RUBRIC.md' in files['.github/pull_request_template.md'],
            'PR review rubric evidence missing')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, default=ROOT)
    args = parser.parse_args()
    try:
        check(args.root)
    except (BoundaryError, OSError, ValueError) as error:
        print(f'FAIL: {error}', file=sys.stderr)
        return 1
    print('PASS: reviewed port contracts, restricted core IO/callers, CQS queries, execution driver, SQLite ownership, migration bytes and review wiring (textual)')
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
