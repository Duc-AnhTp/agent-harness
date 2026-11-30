"""Focused negative tests for the architectural capability guard."""
from pathlib import Path
from tempfile import TemporaryDirectory
import shutil
import unittest

import check_code_boundaries as guard


class CodeBoundaryTests(unittest.TestCase):
    def setUp(self):
        self.temporary = TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        files = set(guard.REQUIRED_FILES)
        for directory in guard.CORE_SOURCES:
            files.update(path.relative_to(guard.ROOT).as_posix()
                         for path in (guard.ROOT / directory).rglob('*.rs'))
        for name in files:
            target = self.root / name
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(guard.ROOT / name, target)

    def reject(self, path, old, new, error):
        target = self.root / path
        text = target.read_text(encoding='utf-8')
        self.assertIn(old, text)
        target.write_text(text.replace(old, new, 1), encoding='utf-8')
        with self.assertRaisesRegex(guard.BoundaryError, error):
            guard.check(self.root)

    def test_current_boundaries(self):
        guard.check(self.root)

    def test_run_reader_cannot_gain_command(self):
        self.reject(guard.APP + 'persistence.rs', 'pub trait RunReader: Send + Sync {',
                    'pub trait RunReader: Send + Sync {\n    fn create_run(&self);', 'RunReader: expected')

    def test_reader_cannot_inherit_command_capability(self):
        self.reject(guard.APP + 'persistence.rs', 'pub trait RunReader: Send + Sync {',
                    'pub trait RunReader: Send + Sync + BuilderStore {', 'RunReader: unexpected supertrait')

    def test_retry_not_in_fresh_run_composition(self):
        self.reject(guard.APP + 'persistence.rs', '+ VerificationStore {}',
                    '+ VerificationStore + RetryStore {}', 'StateStore must remain')

    def test_native_reader_cannot_claim(self):
        self.reject(guard.APP + 'native_journal.rs', 'pub trait NativeOperationReader: Send + Sync {',
                    'pub trait NativeOperationReader: Send + Sync {\n    fn claim_native(&self);', 'NativeOperationReader: expected')

    def test_inventory_cannot_spawn(self):
        self.reject(guard.APP + 'native_process.rs', 'pub trait ProcessInventory: Send + Sync {',
                    'pub trait ProcessInventory: Send + Sync {\n    fn start(&self);', 'ProcessInventory: expected')

    def test_builder_cannot_collect_checker(self):
        self.reject(guard.APP + 'native_run/stages.rs', 'pub trait NativeBuilderStage: Send + Sync {',
                    'pub trait NativeBuilderStage: Send + Sync {\n    fn collect_checker(&self);', 'NativeBuilderStage: expected')

    def test_receipt_codec_cannot_regain_separate_encoding(self):
        self.reject(guard.APP + 'native_run/stages.rs', 'pub trait ProcessReceiptCodec: Send + Sync {',
                    'pub trait ProcessReceiptCodec: Send + Sync {\n    fn receipt_bytes(&self, receipt: &ProcessReceipt) -> Result<Vec<u8>, StoreError>;',
                    'ProcessReceiptCodec: expected')

    def test_driver_cannot_receive_retry(self):
        self.reject(guard.APP + 'native_run/driver.rs', '    checkpoints: ',
                    '    retry: &\'a dyn RetryStore,\n    checkpoints: ', 'NativeExecutionDriver: capability fields')

    def test_driver_cannot_commit_decision(self):
        self.reject(guard.APP + 'native_run/driver.rs', 'let role = owner.role();',
                    'self.commit_verification();\n        let role = owner.role();', 'native execution driver: unexpected capability commit_verification')

    def test_recovery_cannot_receive_supervisor(self):
        self.reject(guard.APP + 'native_recovery.rs', 'pub inventory: &\'a dyn ProcessInventory,',
                    'pub inventory: &\'a dyn ProcessSupervisor,', 'NativeInventoryReader: capability fields')

    def test_read_only_inventory_cannot_receive_writer(self):
        self.reject(guard.APP + 'native_recovery.rs', 'pub struct NativeInventoryReader<\'a> {',
                    'pub struct NativeInventoryReader<\'a> {\n    pub writer: &\'a dyn NativeObservationWriter,', 'NativeInventoryReader: capability fields')

    def test_coordinator_cannot_hold_dispatch_permit(self):
        self.reject(guard.APP + 'native_run.rs', 'use crate::native_journal::NativeOwner;',
                    'use crate::native_journal::{NativeOwner, NativeDispatchPermit};', 'native coordinator: unexpected capability NativeDispatchPermit')

    def test_schema_cannot_return_to_sqlite_facade(self):
        self.reject(guard.SQLITE + 'mod.rs', 'mod schema;', 'mod schema;\nfn ensure_schema() {}',
                    'SQLite behavior moved back into facade')

    def test_missing_governance_reference(self):
        self.reject('CLAUDE.md', 'docs/ENGINEERING_PRINCIPLES.md', 'docs/other.md',
                    'CLAUDE.md: canonical principles link missing')


    def test_inline_method_cannot_bypass_membership(self):
        self.reject(guard.APP + 'native_journal.rs',
                    "    ) -> BoxFuture<'_, Result<NativeOperationView, StoreError>>;\n    fn list_native(",
                    "    ) -> BoxFuture<'_, Result<NativeOperationView, StoreError>>; fn hidden_command(&self);\n    fn list_native(",
                    'NativeOperationReader: reviewed signature')

    def test_query_cannot_return_dispatch_authority(self):
        self.reject(guard.APP + 'native_journal.rs',
                    "    ) -> BoxFuture<'_, Result<NativeOperationView, StoreError>>;\n    fn list_native(",
                    "    ) -> BoxFuture<'_, Result<NativeDispatchPermit, StoreError>>;\n    fn list_native(",
                    'NativeOperationReader: reviewed signature')

    def test_inventory_default_cannot_claim_stopped(self):
        self.reject(guard.APP + 'native_process.rs', 'ProcessTreeObservation::Unknown\n    }',
                    'ProcessTreeObservation::Stopped\n    }', 'ProcessInventory: reviewed signature')

    def test_inline_writer_field_cannot_bypass_read_only_inventory(self):
        self.reject(guard.APP + 'native_recovery.rs', "pub inventory: &'a dyn ProcessInventory,",
                    "pub inventory: &'a dyn ProcessInventory, pub writer: &'a dyn NativeObservationWriter,",
                    'NativeInventoryReader: capability fields')

    def test_aggregate_port_cannot_spread_to_other_core_caller(self):
        self.reject(guard.APP + 'authorization.rs', 'use harness_domain',
                    'use crate::persistence::StateStore;\nuse harness_domain', 'unexpected capability StateStore')

    def test_direct_std_io_in_domain_is_rejected(self):
        self.reject('crates/harness-domain/src/lib.rs', 'mod acceptance;',
                    'pub fn forbidden() { let _ = std::fs::read("ignored"); }\nmod acceptance;',
                    'direct std I/O')

    def test_grouped_std_io_in_application_is_rejected(self):
        self.reject(guard.APP + 'authorization.rs', 'use harness_domain',
                    'use std :: {fs as filesystem};\nuse harness_domain', 'direct std I/O')

    def test_historical_migration_cannot_be_rewritten(self):
        self.reject('migrations/0001_foundation.sql', '', '-- unauthorized edit\n',
                    'historical migration bytes changed')

    def test_unreviewed_migration_cannot_be_added(self):
        (self.root / 'migrations/0009_unreviewed.sql').write_text('SELECT 1;\n')
        with self.assertRaisesRegex(guard.BoundaryError, 'migration inventory'):
            guard.check(self.root)

    def test_migration_checkout_eol_is_required(self):
        self.reject('.gitattributes', '/migrations/*.sql text eol=lf',
                    '/migrations/*.sql text eol=crlf', 'migration LF')

    def test_ci_must_run_guard_before_core(self):
        self.reject('.github/workflows/ci.yml', '    needs: architecture',
                    '    needs: []', 'independent architecture job')

    def test_ci_guard_must_not_be_removed(self):
        self.reject('.github/workflows/ci.yml', 'run: python scripts/check_code_boundaries.py',
                    'run: echo skipped', 'does not run check_code_boundaries.py')

    def test_architecture_job_must_not_be_skipped(self):
        self.reject('.github/workflows/ci.yml', '  architecture:\n',
                    '  architecture:\n    if: false\n', 'must not be conditional')

    def test_ci_failure_cannot_be_ignored(self):
        self.reject('.github/workflows/ci.yml', '  architecture:\n',
                    '  architecture:\n    continue-on-error: true\n', 'CI must not allow failures')

    def test_review_must_include_every_principle(self):
        self.reject('.github/pull_request_template.md', '- [ ] POLA:', '- [ ] optional:', 'PR review missing POLA')

    def test_native_workflow_cannot_gain_legacy_failure_commands(self):
        self.reject(guard.APP + 'persistence.rs',
                    'RunReader + RunRegistrationStore + BuilderLifecycleStore + VerificationLifecycleStore\n{',
                    'RunReader + RunRegistrationStore + BuilderLifecycleStore + VerificationLifecycleStore + BuilderStore\n{',
                    'NativeWorkflowStore must remain')

    def test_native_coordinator_cannot_receive_synthetic_maintenance(self):
        self.reject(guard.APP + 'native_run.rs', 'maintenance::BuilderAbandonmentStore',
                    'maintenance::MaintenanceStore', 'NativeRunExecutor: capability fields')

    def test_status_cannot_open_writer(self):
        self.reject('apps/harness-cli/src/main.rs', 'SqliteStore::open_read_only(&database)',
                    'SqliteStore::open(&database)', 'status: validate ID before read-only open')

    def test_inspect_cannot_validate_after_open(self):
        self.reject('apps/harness-cli/src/native.rs',
                    '    let run = RunId::new(run)?;\n    let store = SqliteStore::open_read_only(database)?;',
                    '    let store = SqliteStore::open_read_only(database)?;\n    let run = RunId::new(run)?;',
                    'native inspect: validate ID before read-only open')

    def test_backup_cannot_open_writer(self):
        self.reject('apps/harness-cli/src/native.rs', 'SqliteStore::backup_existing(database, output.clone()).await?',
                    'SqliteStore::open(&database)?.backup_to(output.clone()).await?',
                    'native backup: source must not open a writer')

    def test_query_handle_cannot_create_database(self):
        self.reject(guard.SQLITE + 'connection.rs', 'OpenFlags::SQLITE_OPEN_READ_ONLY)',
                    'OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_CREATE)',
                    'query connection: unexpected capability SQLITE_OPEN_CREATE')

    def test_query_schema_cannot_migrate(self):
        self.reject(guard.SQLITE + 'schema.rs',
                    'pub(super) fn require_current_schema(connection: &mut Connection) -> Result<(), StoreError> {',
                    'pub(super) fn require_current_schema(connection: &mut Connection) -> Result<(), StoreError> {\n    ensure_schema(connection)?;',
                    'query schema validation: unexpected capability ensure_schema')

    def test_receipt_validation_cannot_query_database(self):
        self.reject(guard.SQLITE + 'native/receipt.rs', 'pub(super) fn observation_payload(',
                    'fn hidden(c: &Connection) {}\npub(super) fn observation_payload(',
                    'pure receipt validation: unexpected capability Connection')

    def test_controller_query_cannot_gain_writer(self):
        self.reject('apps/harness-cli/src/native_controller.rs', 'async fn status(store: &impl RunReader,',
                    'async fn status(store: &SqliteStore,', 'controller queries must use reader contracts')

    def test_workflow_composition_cannot_spread(self):
        self.reject(guard.APP + 'authorization.rs', 'use harness_domain',
                    'use crate::persistence::NativeWorkflowStore;\nuse harness_domain',
                    'unexpected capability NativeWorkflowStore')

    def test_agent_cannot_omit_review_rubric(self):
        self.reject('CLAUDE.md', 'docs/ARCHITECTURE_RUBRIC.md', 'docs/other.md',
                    'canonical rubric link missing')


if __name__ == '__main__':
    unittest.main(verbosity=2)
