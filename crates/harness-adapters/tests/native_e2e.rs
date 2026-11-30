#![cfg(target_os = "linux")]
//! Real child processes, separate fixture directories and Git bytes. Wrapper
//! faults corrupt the boundary of an actual supervisor; they never manufacture
//! a successful process, checker observation or acceptance result.
use harness_adapters::native_fixture::{self, FixtureScenario, NativeFixture};
use harness_adapters::native_process::NativeProcessSupervisor;
use harness_adapters::records::digest_bytes;
use harness_adapters::{sqlite::SqliteStore, synthetic};
use harness_application::authorization::{
    AuthenticatedPrincipal, ExecutionBoundary, PolicyRepository,
};
use harness_application::execution::BoxFuture;
use harness_application::native_journal::{
    NativeDispatchPermit,
    NativeOperationReader,
    NativeState,
};
use harness_application::native_process::*;
use harness_application::native_run::*;
use harness_application::persistence::{PersistedRunState, RunReader, RunRegistration, StoreError};
use harness_domain::*;
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fixture {
    directory: tempfile::TempDir,
    database: PathBuf,
    execution: PathBuf,
    store: SqliteStore,
    principal: AuthenticatedPrincipal,
    scope: ExecutionScope,
    stages: NativeFixture,
    supervisor: FaultSupervisor,
}
fn git(root: &Path, args: &[&str]) -> String {
    let result = Command::new("/usr/bin/git")
        .arg("-C")
        .arg(root)
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "commit.gpgSign=false",
        ])
        .args(args)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "fixture Git failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap().trim().into()
}
impl Fixture {
    async fn new(scenario: FixtureScenario) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let repository = directory.path().join("repo");
        std::fs::create_dir(&repository).unwrap();
        git(&repository, &["init", "--quiet"]);
        std::fs::write(repository.join("value.txt"), b"base\n").unwrap();
        git(&repository, &["add", "value.txt"]);
        git(
            &repository,
            &[
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=fixture@example.invalid",
                "commit",
                "--quiet",
                "-m",
                "initial fixture",
            ],
        );
        let commit = git(&repository, &["rev-parse", "HEAD"]);
        let database = directory.path().join("state.db");
        let store = SqliteStore::open(&database).unwrap();
        let mut policy = synthetic::policy();
        policy.allowed_engines = vec!["native-fixture".into()];
        store.install_policy(policy).await.unwrap();
        let scope = synthetic::scope("e2e-run", "e2e-attempt").unwrap();
        let policy = store.current_policy(scope.project_id()).await.unwrap();
        let python = std::fs::canonicalize("/usr/bin/python3").unwrap();
        let execution = directory.path().join("execution");
        let stages = NativeFixture::new(
            PathBuf::from("/usr/bin/git"),
            python.clone(),
            repository,
            commit,
            execution.clone(),
            policy.digest,
            scenario,
        );
        let supervisor = FaultSupervisor {
            inner: NativeProcessSupervisor::new()
                .allow_controlled_fixture(&python)
                .unwrap(),
            starts: AtomicUsize::new(0),
            fault: ReceiptFault::None,
        };
        let principal =
            AuthenticatedPrincipal::local_owner(PrincipalId::new("local-owner").unwrap());
        Self {
            directory,
            database,
            execution,
            store,
            principal,
            scope,
            stages,
            supervisor,
        }
    }
    fn command(&self) -> NativeRunCommand {
        NativeRunCommand {
            registration: RunRegistration {
                scope: self.scope.run_scope().clone(),
                title: "Native E2E controlled fixture".into(),
                contract: native_fixture::contract().unwrap(),
            },
            scope: self.scope.clone(),
            engine: EngineId::new("native-fixture").unwrap(),
            boundary: ExecutionBoundary::UserProcess,
            builder_tokens: 100,
            verification_tokens: 10,
            verification_id: VerificationId::new("e2e-verification").unwrap(),
            verifier_execution_id: InvocationId::new("e2e-checker-execution").unwrap(),
            verifier_profile: "native-checker-controlled".into(),
        }
    }
    fn executor<'a>(
        &'a self,
        stages: &'a (impl NativeBuilderStage + NativeCheckerStage + ProcessReceiptCodec),
    ) -> NativeRunExecutor<'a> {
        NativeRunExecutor {
            store: &self.store,
            maintenance: &self.store,
            policies: &self.store,
            builder: stages,
            checker: stages,
            execution: NativeExecutionDriver::new(
                &self.store,
                &self.store,
                &self.supervisor,
                stages,
                &NoNativeFaults,
            ),
        }
    }
    fn db(&self) -> Connection {
        Connection::open(&self.database).unwrap()
    }
    fn scalar(&self, query: &str) -> i64 {
        self.db().query_row(query, [], |r| r.get(0)).unwrap()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReceiptFault {
    None,
    Operation,
    RequestDigest,
    Identity,
    PidNamespace,
    Profile,
    SessionOperation,
}
struct FaultSupervisor {
    inner: NativeProcessSupervisor,
    starts: AtomicUsize,
    fault: ReceiptFault,
}
impl ProcessSupervisor for FaultSupervisor {
    fn capability(&self, profile: IsolationProfile) -> BoxFuture<'_, CapabilityReport> {
        self.inner.capability(profile)
    }
    fn start(
        &self,
        request: SpawnRequest,
        permit: NativeDispatchPermit,
    ) -> BoxFuture<'_, Result<Box<dyn SupervisedProcess>, ProcessError>> {
        self.starts.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            let inner = self.inner.start(request, permit).await?;
            Ok(Box::new(FaultSession {
                inner,
                fault: self.fault,
            }) as Box<dyn SupervisedProcess>)
        })
    }
}

impl ProcessInventory for FaultSupervisor {
    fn inspect(&self, id: &ProcessIdentity) -> ProcessObservation {
        self.inner.inspect(id)
    }
    fn inspect_tree(
        &self,
        id: &ProcessIdentity,
        profile: IsolationProfile,
    ) -> ProcessTreeObservation {
        self.inner.inspect_tree(id, profile)
    }
}
struct FaultSession {
    inner: Box<dyn SupervisedProcess>,
    fault: ReceiptFault,
}
impl SupervisedProcess for FaultSession {
    fn identity(&self) -> &ProcessIdentity {
        self.inner.identity()
    }
    fn operation_id(&self) -> &str {
        if self.fault == ReceiptFault::SessionOperation {
            "other-operation"
        } else {
            self.inner.operation_id()
        }
    }
    fn cancel(&self) {
        self.inner.cancel()
    }
    fn finish(self: Box<Self>) -> BoxFuture<'static, Result<ProcessReceipt, ProcessError>> {
        let Self { inner, fault } = *self;
        Box::pin(async move {
            let mut receipt = inner.finish().await?;
            match fault {
                ReceiptFault::Operation => receipt.operation_id = "wrong-operation".into(),
                ReceiptFault::RequestDigest => {
                    receipt.request_digest = digest_bytes(b"different request").unwrap()
                }
                ReceiptFault::Identity => receipt.identity.start_ticks += 1,
                ReceiptFault::PidNamespace => receipt.identity.pid_namespace += 1,
                ReceiptFault::Profile => receipt.profile = IsolationProfile::Restricted,
                _ => {}
            }
            Ok(receipt)
        })
    }
}

#[tokio::test]
async fn native_pass_binds_real_git_candidate_checker_and_durable_terminal_receipts() {
    let f = Fixture::new(FixtureScenario::Pass).await;
    let result = f
        .executor(&f.stages)
        .run_once(&f.principal, f.command())
        .await
        .unwrap();
    assert!(result.native_complete);
    assert_eq!(result.view.state, PersistedRunState::Accepted);
    assert_eq!(f.supervisor.starts.load(Ordering::SeqCst), 2);
    assert_eq!(result.view.charged_tokens, 0);
    assert_eq!(result.view.decision_count, 1);
    assert_eq!(result.view.evidence_count, 1);
    assert_eq!(
        std::fs::read(f.execution.join("candidate/value.txt")).unwrap(),
        b"42\n"
    );
    assert_eq!(
        std::fs::read_to_string(f.execution.join("builder/effect-count.txt")).unwrap(),
        "1"
    );
    let operations = f.store.list_native(f.scope.run_id()).await.unwrap();
    assert_eq!(operations.len(), 2);
    assert!(operations
        .iter()
        .all(|n| n.state == NativeState::TerminalConfirmed
            && n.usage_complete
            && n.teardown_confirmed));
    assert_ne!(operations[0].owner_id, operations[1].owner_id);
    assert_eq!(f.scalar("SELECT count(*) FROM dispatch_claims"), 1);
    assert_eq!(
        f.scalar("SELECT count(*) FROM verification_dispatch_claims"),
        1
    );
    let reopened = SqliteStore::open(&f.database).unwrap();
    let persisted = reopened.load_run(f.scope.run_id()).await.unwrap();
    assert_eq!(persisted.state, PersistedRunState::Accepted);
    assert_eq!(persisted.decision_count, 1);
    assert!(f
        .executor(&f.stages)
        .run_once(&f.principal, f.command())
        .await
        .is_err());
    assert_eq!(
        f.supervisor.starts.load(Ordering::SeqCst),
        2,
        "replayed command must not rerun either process"
    );
}

#[tokio::test]
async fn builder_exit_zero_does_not_accept_failed_or_missing_candidate_behavior() {
    for scenario in [FixtureScenario::Fail, FixtureScenario::Missing] {
        let f = Fixture::new(scenario).await;
        let result = f
            .executor(&f.stages)
            .run_once(&f.principal, f.command())
            .await
            .unwrap();
        assert!(result.native_complete);
        assert_eq!(result.view.state, PersistedRunState::NeedsRepair);
        assert_eq!(result.view.decision_count, 1);
        assert_eq!(result.view.evidence_count, 1);
        assert_eq!(f.supervisor.starts.load(Ordering::SeqCst), 2);
        assert_eq!(
            f.scalar("SELECT count(*) FROM acceptance_decisions WHERE outcome='accepted'"),
            0
        );
        assert_eq!(f.scalar("SELECT json_extract(o.payload_json,'$.exit_code') FROM native_observations o JOIN native_operations n ON n.operation_id=o.operation_id WHERE n.role='builder' AND o.kind='exited'"),0);
        assert_eq!(
            f.scalar("SELECT count(*) FROM native_operations WHERE state='terminal'"),
            2
        );
    }
}

#[tokio::test]
async fn malformed_real_checker_output_quarantines_without_evidence_or_decision() {
    let f = Fixture::new(FixtureScenario::MalformedChecker).await;
    let result = f
        .executor(&f.stages)
        .run_once(&f.principal, f.command())
        .await
        .unwrap();
    assert!(!result.native_complete);
    assert_ne!(result.view.state, PersistedRunState::Accepted);
    assert_eq!(f.supervisor.starts.load(Ordering::SeqCst), 2);
    assert_eq!(result.view.decision_count, 0);
    assert_eq!(result.view.evidence_count, 0);
    let operations = f.store.list_native(f.scope.run_id()).await.unwrap();
    let qa = operations
        .iter()
        .find(|n| n.role == "verification")
        .unwrap();
    assert_eq!(qa.state, NativeState::OutcomeUnknown);
    assert!(qa.quarantined);
    assert!(!qa.usage_complete);
    assert!(
        NativeDispatchPermit::claim(&f.store, &f.principal, &qa.operation_id)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn authorization_denial_has_no_run_process_or_execution_workspace() {
    let f = Fixture::new(FixtureScenario::Pass).await;
    let wrong = AuthenticatedPrincipal::local_owner(PrincipalId::new("not-owner").unwrap());
    assert!(matches!(
        f.executor(&f.stages).run_once(&wrong, f.command()).await,
        Err(StoreError::AuthorizationDenied(_))
    ));
    assert!(!f.execution.exists());
    assert_eq!(f.supervisor.starts.load(Ordering::SeqCst), 0);
    assert_eq!(f.scalar("SELECT count(*) FROM runs"), 0);
    assert_eq!(f.scalar("SELECT count(*) FROM events"), 0);
    assert_eq!(f.scalar("SELECT count(*) FROM native_operations"), 0);
    let mut excessive = f.command();
    excessive.builder_tokens = 1001;
    assert!(f
        .executor(&f.stages)
        .run_once(&f.principal, excessive)
        .await
        .is_err());
    assert!(!f.execution.exists());
    assert_eq!(f.scalar("SELECT count(*) FROM runs"), 0);
}

#[tokio::test]
async fn native_builder_candidate_cannot_downgrade_to_synthetic_checker() {
    let f = Fixture::new(FixtureScenario::Pass).await;
    let mut command = f.command();
    command.verifier_profile = "synthetic".into();
    assert!(matches!(
        f.executor(&f.stages).run_once(&f.principal, command).await,
        Err(StoreError::AuthorizationDenied(_))
    ));
    assert_eq!(f.supervisor.starts.load(Ordering::SeqCst), 1);
    assert_eq!(f.scalar("SELECT count(*) FROM candidates"), 1);
    assert_eq!(f.scalar("SELECT count(*) FROM verification_runs"), 0);
    assert_eq!(f.scalar("SELECT count(*) FROM acceptance_decisions"), 0);
    assert_eq!(
        f.store.load_run(f.scope.run_id()).await.unwrap().state,
        PersistedRunState::AwaitingVerification
    );
}

#[tokio::test]
async fn corrupt_binding_on_real_supervisor_receipt_never_freezes_or_accepts() {
    for fault in [
        ReceiptFault::Operation,
        ReceiptFault::RequestDigest,
        ReceiptFault::Identity,
        ReceiptFault::PidNamespace,
        ReceiptFault::Profile,
        ReceiptFault::SessionOperation,
    ] {
        let mut f = Fixture::new(FixtureScenario::Pass).await;
        f.supervisor.fault = fault;
        let result = f
            .executor(&f.stages)
            .run_once(&f.principal, f.command())
            .await
            .unwrap();
        assert!(!result.native_complete);
        assert_eq!(f.supervisor.starts.load(Ordering::SeqCst), 1);
        assert_eq!(f.scalar("SELECT count(*) FROM candidates"), 0);
        assert_eq!(f.scalar("SELECT count(*) FROM acceptance_decisions"), 0);
        let operations = f.store.list_native(f.scope.run_id()).await.unwrap();
        assert_eq!(operations.len(), 1);
        assert_eq!(operations[0].state, NativeState::OutcomeUnknown);
        assert!(operations[0].quarantined);
        assert!(
            NativeDispatchPermit::claim(&f.store, &f.principal, &operations[0].operation_id)
                .await
                .is_err()
        );
    }
}

#[derive(Clone, Copy)]
enum StageFault {
    BuilderProfile,
    BuilderPreparation,
    CheckerPreparation,
    CandidateMutation,
}
struct FaultStages {
    inner: NativeFixture,
    fault: StageFault,
}
impl NativeBuilderStage for FaultStages {
    fn prepare_builder(
        &self,
        scope: &ExecutionScope,
        contract: &AcceptanceContract,
    ) -> BoxFuture<'_, Result<NativeExecutionSpec, StoreError>> {
        let scope = scope.clone();
        let contract = contract.clone();
        Box::pin(async move {
            if matches!(self.fault, StageFault::BuilderPreparation) {
                return Err(StoreError::Invalid(
                    "injected builder preparation failure".into(),
                ));
            }
            let mut spec = self.inner.prepare_builder(&scope, &contract).await?;
            if matches!(self.fault, StageFault::BuilderProfile) {
                spec.profile = "restricted-sandbox".into();
            }
            Ok(spec)
        })
    }
    fn collect_builder(
        &self,
        scope: &ExecutionScope,
        contract: &AcceptanceContract,
        receipt: &ProcessReceipt,
    ) -> BoxFuture<'_, Result<NativeBuiltCandidate, StoreError>> {
        self.inner.collect_builder(scope, contract, receipt)
    }
}

impl NativeCheckerStage for FaultStages {
    fn prepare_checker(
        &self,
        candidate: &Candidate,
        contract: &AcceptanceContract,
        provenance: &VerificationProvenance,
    ) -> BoxFuture<'_, Result<NativeExecutionSpec, StoreError>> {
        let candidate = candidate.clone();
        let contract = contract.clone();
        let provenance = provenance.clone();
        Box::pin(async move {
            if matches!(self.fault, StageFault::CheckerPreparation) {
                return Err(StoreError::Invalid(
                    "injected checker preparation failure".into(),
                ));
            }
            let spec = self
                .inner
                .prepare_checker(&candidate, &contract, &provenance)
                .await?;
            if matches!(self.fault, StageFault::CandidateMutation) {
                use std::os::unix::fs::PermissionsExt;
                let target = self.inner.root.join("candidate/value.txt");
                std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o600)).unwrap();
                std::fs::write(target, b"tampered after freeze\n").unwrap();
            }
            Ok(spec)
        })
    }
    fn collect_checker(
        &self,
        candidate: &Candidate,
        contract: &AcceptanceContract,
        provenance: &VerificationProvenance,
        receipt: &ProcessReceipt,
    ) -> BoxFuture<'_, Result<NativeVerifiedCandidate, StoreError>> {
        self.inner
            .collect_checker(candidate, contract, provenance, receipt)
    }
}

impl ProcessReceiptCodec for FaultStages {
    fn encode_receipt(&self, receipt: &ProcessReceipt) -> Result<(Digest, Vec<u8>), StoreError> {
        self.inner.encode_receipt(receipt)
    }
}

#[tokio::test]
async fn malformed_stage_profile_is_denied_before_native_claim_or_spawn() {
    let f = Fixture::new(FixtureScenario::Pass).await;
    let stages = FaultStages {
        inner: f.stages.clone(),
        fault: StageFault::BuilderProfile,
    };
    let result = f
        .executor(&stages)
        .run_once(&f.principal, f.command())
        .await
        .unwrap();
    assert!(!result.native_complete);
    assert_eq!(f.supervisor.starts.load(Ordering::SeqCst), 0);
    assert_eq!(f.scalar("SELECT count(*) FROM native_operations"), 0);
    assert_eq!(f.scalar("SELECT count(*) FROM dispatch_claims"), 0);
    assert_eq!(f.scalar("SELECT count(*) FROM candidates"), 0);
}

#[tokio::test]
async fn preparation_failures_release_only_unclaimed_reservations() {
    for fault in [
        StageFault::BuilderPreparation,
        StageFault::CheckerPreparation,
    ] {
        let f = Fixture::new(FixtureScenario::Pass).await;
        let stages = FaultStages {
            inner: f.stages.clone(),
            fault,
        };
        let result = f
            .executor(&stages)
            .run_once(&f.principal, f.command())
            .await
            .unwrap();
        assert!(!result.native_complete);
        assert_eq!(result.view.state, PersistedRunState::Blocked);
        assert_eq!(result.view.charged_tokens, 0);
        assert_eq!(result.view.decision_count, 0);
        if matches!(fault, StageFault::BuilderPreparation) {
            assert_eq!(f.supervisor.starts.load(Ordering::SeqCst), 0);
            assert!(!f.execution.exists());
            assert_eq!(f.scalar("SELECT count(*) FROM builder_abandonments"), 1);
        } else {
            assert_eq!(f.supervisor.starts.load(Ordering::SeqCst), 1);
            assert_eq!(
                f.scalar("SELECT count(*) FROM verification_abandonments"),
                1
            );
            assert_eq!(
                f.scalar("SELECT count(*) FROM verification_dispatch_claims"),
                0
            );
        }
    }
}

#[tokio::test]
async fn candidate_mutation_after_freeze_is_rejected_by_independent_collector() {
    let f = Fixture::new(FixtureScenario::Pass).await;
    let stages = FaultStages {
        inner: f.stages.clone(),
        fault: StageFault::CandidateMutation,
    };
    let result = f
        .executor(&stages)
        .run_once(&f.principal, f.command())
        .await
        .unwrap();
    assert!(!result.native_complete);
    assert_eq!(result.view.decision_count, 0);
    assert_eq!(result.view.evidence_count, 0);
    assert_eq!(f.supervisor.starts.load(Ordering::SeqCst), 2);
    assert_eq!(f.scalar("SELECT count(*) FROM acceptance_decisions"), 0);
    // The original repository is immutable input to this run.
    assert_eq!(
        std::fs::read(f.directory.path().join("repo/value.txt")).unwrap(),
        b"base\n"
    );
}
