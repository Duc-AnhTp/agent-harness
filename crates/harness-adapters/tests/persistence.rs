use harness_adapters::records::digest_bytes;
use harness_adapters::sqlite::SqliteStore;
use harness_adapters::synthetic::{self, Scenario};
use harness_application::authorization::{AuthenticatedPrincipal, Authorizer, ExecutionBoundary};
use harness_application::persistence::{
    AttemptLease,
    BuilderLifecycleStore, BuilderStore,
    DispatchStatus,
    PersistedRunState,
    RetryStore,
    RunDetailReader, RunReader,
    RunRegistrationStore,
    StoreError,
    VerificationLease,
    VerificationRequest,
    VerificationStart,
    VerificationLifecycleStore, VerificationStore,
};
use harness_application::verification::{CollectedEvidence, VerificationCommit};
use harness_domain::*;
use rusqlite::Connection;
use tempfile::TempDir;

struct Fixture {
    directory: TempDir,
    store: SqliteStore,
    scope: ExecutionScope,
    contract: AcceptanceContract,
}
impl Fixture {
    async fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let store = SqliteStore::open(directory.path().join("state.db")).unwrap();
        store.install_policy(synthetic::policy()).await.unwrap();
        let scope = synthetic::scope("run-1", "attempt-1").unwrap();
        let contract = synthetic::contract().unwrap();
        store
            .create_run(
                &AuthenticatedPrincipal::local_owner(PrincipalId::new("local-owner").unwrap()),
                synthetic::registration(&scope, contract.clone()),
            )
            .await
            .unwrap();
        Self {
            directory,
            store,
            scope,
            contract,
        }
    }
    fn reopen(&self) -> SqliteStore {
        SqliteStore::open(self.directory.path().join("state.db")).unwrap()
    }
    fn connection(&self) -> Connection {
        let c = Connection::open(self.directory.path().join("state.db")).unwrap();
        c.pragma_update(None, "foreign_keys", true).unwrap();
        c
    }
    async fn grant(
        &self,
        scope: ExecutionScope,
    ) -> harness_application::authorization::AuthorizedAttempt {
        Authorizer::new(&self.store)
            .authorize_attempt(
                &AuthenticatedPrincipal::local_owner(PrincipalId::new("local-owner").unwrap()),
                scope,
                EngineId::new("synthetic").unwrap(),
                500,
                ExecutionBoundary::Synthetic,
            )
            .await
            .unwrap()
    }
    async fn begin(&self) -> AttemptLease {
        self.store
            .begin_attempt(self.grant(self.scope.clone()).await, 0, 1)
            .await
            .unwrap()
    }
    async fn claim(&self, lease: &AttemptLease) {
        use harness_application::authorization::PolicyRepository;
        use harness_application::execution::SessionScope;
        let policy = self
            .store
            .current_policy(lease.scope().project_id())
            .await
            .unwrap();
        let binding = SessionScope {
            engine_id: EngineId::new("synthetic").unwrap(),
            engine_version: "fixture".into(),
            auth_profile: "fixture".into(),
            project_id: lease.scope().project_id().clone(),
            workspace_id: "fixture".into(),
            role: harness_domain::policy::Role::Builder,
            policy_digest: policy.digest,
        };
        self.store.claim_dispatch(lease, &binding).await.unwrap();
    }
    async fn freeze(&self) -> (VerificationLease, Candidate) {
        let lease = self.begin().await;
        self.claim(&lease).await;
        let (candidate, manifest) = synthetic::candidate(&self.scope, &self.contract).unwrap();
        let view = self
            .store
            .freeze_candidate(lease, candidate.clone(), manifest, Some(100))
            .await
            .unwrap();
        let qa = self.qa(&candidate, view.revision, "first").await;
        (qa, candidate)
    }
    async fn reserve_qa(
        &self,
        candidate: &Candidate,
        revision: u64,
        suffix: &str,
    ) -> VerificationLease {
        let id = format!("{}:qa:{suffix}", candidate.id());
        self.store
            .begin_verification(
                &AuthenticatedPrincipal::local_owner(PrincipalId::new("local-owner").unwrap()),
                candidate.scope().run_id(),
                revision,
                VerificationRequest {
                    id: VerificationId::new(&id).unwrap(),
                    candidate_id: candidate.id().clone(),
                    verifier_execution_id: InvocationId::new(format!("{id}:execution")).unwrap(),
                    verifier_profile: "synthetic".into(),
                    reserved_tokens: 20,
                },
                VerificationStart::ReserveOnly,
            )
            .await
            .unwrap()
    }
    async fn qa(&self, candidate: &Candidate, revision: u64, suffix: &str) -> VerificationLease {
        let lease = self.reserve_qa(candidate, revision, suffix).await;
        self.store
            .claim_verification_dispatch(
                &AuthenticatedPrincipal::local_owner(PrincipalId::new("local-owner").unwrap()),
                &lease,
                candidate,
                &self.contract,
            )
            .await
            .unwrap();
        lease
    }
    fn count(&self, table: &str) -> i64 {
        // Fixed table names in this test, never user input.
        self.connection()
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    }
}

#[tokio::test]
async fn acceptance_evidence_events_and_budget_survive_reopen() {
    let f = Fixture::new().await;
    let (lease, candidate) = f.freeze().await;
    let commit =
        synthetic::verification(&candidate, &f.contract, lease.provenance(), Scenario::Pass)
            .unwrap();
    f.store
        .commit_verification(lease, commit, Some(20))
        .await
        .unwrap();
    let reopened = f.reopen();
    let view = reopened.load_run(f.scope.run_id()).await.unwrap();
    assert_eq!(view.state, PersistedRunState::Accepted);
    assert_eq!(
        (
            view.revision,
            view.event_count,
            view.evidence_count,
            view.decision_count
        ),
        (4, 7, 1, 1)
    );
    assert_eq!(view.charged_tokens, 120);
    assert_eq!(
        reopened.load_contract(f.scope.run_id()).await.unwrap(),
        f.contract
    );
}

#[tokio::test]
async fn intent_transaction_failure_prevents_reservation_or_running_state() {
    let f = Fixture::new().await;
    f.connection().execute_batch("CREATE TRIGGER inject_intent_failure BEFORE INSERT ON events WHEN NEW.event_type='attempt_reserved' BEGIN SELECT RAISE(ABORT,'injected'); END;").unwrap();
    assert!(f
        .store
        .begin_attempt(f.grant(f.scope.clone()).await, 0, 1)
        .await
        .is_err());
    let view = f.reopen().load_run(f.scope.run_id()).await.unwrap();
    assert_eq!(view.state, PersistedRunState::Ready);
    assert_eq!(view.revision, 0);
    assert_eq!(view.event_count, 1);
    assert_eq!(f.count("attempts"), 0);
    assert_eq!(f.count("budget_reservations"), 0);
}

#[tokio::test]
async fn final_transaction_failure_rolls_back_evidence_decision_budget_and_event() {
    let f = Fixture::new().await;
    let (lease, candidate) = f.freeze().await;
    f.connection().execute_batch("CREATE TRIGGER inject_final_failure BEFORE INSERT ON events WHEN NEW.event_type='acceptance_decided' BEGIN SELECT RAISE(ABORT,'injected'); END;").unwrap();
    let commit =
        synthetic::verification(&candidate, &f.contract, lease.provenance(), Scenario::Pass)
            .unwrap();
    assert!(f
        .store
        .commit_verification(lease, commit, Some(20))
        .await
        .is_err());
    let view = f.reopen().load_run(f.scope.run_id()).await.unwrap();
    assert_eq!(view.state, PersistedRunState::AwaitingVerification);
    assert_eq!(
        (view.revision, view.event_count, view.charged_tokens),
        (3, 6, 120)
    );
    for table in [
        "artifacts",
        "invocations",
        "evidence",
        "acceptance_decisions",
    ] {
        assert_eq!(f.count(table), 0, "{table}");
    }
}

#[tokio::test]
async fn unknown_outcome_retains_budget_and_rejects_fresh_attempt_after_restart() {
    let f = Fixture::new().await;
    let lease = f.begin().await;
    f.store
        .record_failure(
            lease,
            Failure::new(
                FailureCause::Infrastructure,
                EffectCertainty::Unknown,
                "lost response",
            ),
            Some(120),
        )
        .await
        .unwrap();
    let reopened = f.reopen();
    let view = reopened.load_run(f.scope.run_id()).await.unwrap();
    assert_eq!(view.state, PersistedRunState::OutcomeUnknown);
    assert_eq!(view.charged_tokens, 500);
    let scope = synthetic::scope("run-1", "attempt-2").unwrap();
    assert_eq!(
        reopened
            .begin_attempt(f.grant(scope).await, view.revision, view.fence)
            .await
            .unwrap_err(),
        StoreError::Conflict
    );
    assert_eq!(f.count("attempts"), 1);
}

#[tokio::test]
async fn safe_auth_failure_blocks_instead_of_triggering_product_repair() {
    let f = Fixture::new().await;
    let lease = f.begin().await;
    let view = f
        .store
        .record_failure(
            lease,
            Failure::new(
                FailureCause::Authentication,
                EffectCertainty::NoEffect,
                "login expired",
            ),
            None,
        )
        .await
        .unwrap();
    assert_eq!(view.state, PersistedRunState::Blocked);
    assert_eq!(view.charged_tokens, 500);
}

#[tokio::test]
async fn policy_change_between_authorize_and_dispatch_invalidates_grant() {
    let f = Fixture::new().await;
    let grant = f.grant(f.scope.clone()).await;
    let mut policy = synthetic::policy();
    policy.revision = 2;
    policy.require_sandbox = true;
    f.store.install_policy(policy).await.unwrap();
    assert_eq!(
        f.store.begin_attempt(grant, 0, 1).await.unwrap_err(),
        StoreError::AuthorizationChanged
    );
    assert_eq!(f.count("attempts"), 0);
    assert_eq!(f.count("budget_reservations"), 0);
}

#[tokio::test]
async fn concurrent_attempt_claims_have_one_owner_and_one_reservation() {
    let f = Fixture::new().await;
    let store2 = f.reopen();
    let first = f.grant(f.scope.clone()).await;
    let second = f
        .grant(synthetic::scope("run-1", "attempt-2").unwrap())
        .await;
    let (a, b) = tokio::join!(
        f.store.begin_attempt(first, 0, 1),
        store2.begin_attempt(second, 0, 1)
    );
    assert_eq!(usize::from(a.is_ok()) + usize::from(b.is_ok()), 1);
    assert_eq!(f.count("attempts"), 1);
    assert_eq!(f.count("budget_reservations"), 1);
}

#[tokio::test]
async fn candidate_contract_identity_and_bytes_are_checked_before_mutation() {
    let f = Fixture::new().await;
    let lease = f.begin().await;
    f.claim(&lease).await;
    let (candidate, bytes) = synthetic::candidate(&f.scope, &f.contract).unwrap();
    let wrong = Candidate::new(
        candidate.id().clone(),
        candidate.scope().clone(),
        candidate.manifest_digest().clone(),
        ContractId::new("another-contract").unwrap(),
        f.contract.version(),
        f.contract.digest().clone(),
    )
    .unwrap();
    assert!(f
        .store
        .freeze_candidate(lease.clone(), wrong, bytes.clone(), Some(100))
        .await
        .is_err());
    assert!(f
        .store
        .freeze_candidate(lease, candidate, b"{}".to_vec(), Some(100))
        .await
        .is_err());
    assert_eq!(
        f.store.load_run(f.scope.run_id()).await.unwrap().state,
        PersistedRunState::Running
    );
    assert_eq!(f.count("candidates"), 0);
}

#[tokio::test]
async fn forged_receipt_is_rehashed_before_acceptance() {
    let f = Fixture::new().await;
    let (lease, candidate) = f.freeze().await;
    let r = f.contract.requirements().next().unwrap();
    let actual = b"abc".to_vec();
    let fake_digest = digest_bytes(b"xyz").unwrap();
    let invocation = TrustedInvocation::completed(
        InvocationId::new("invocation").unwrap(),
        candidate.clone(),
        r.criterion_id().clone(),
        r.checker().clone(),
        ObservedResult::ExitCode(0),
        r.coverage().clone(),
        fake_digest.clone(),
    )
    .with_verification(lease.provenance().clone());
    let raw = RawEvidence {
        id: EvidenceId::new("evidence").unwrap(),
        scope: f.scope.clone(),
        invocation_id: invocation.id().clone(),
        candidate_id: candidate.id().clone(),
        candidate_digest: candidate.manifest_digest().clone(),
        contract_id: f.contract.id().clone(),
        contract_version: f.contract.version(),
        contract_digest: f.contract.digest().clone(),
        criterion_id: r.criterion_id().clone(),
        checker: r.checker().clone(),
        observed: ObservedResult::ExitCode(0),
        coverage: r.coverage().clone(),
        artifact_digest: fake_digest.clone(),
    };
    let collected = CollectedEvidence::ingest(
        raw,
        invocation,
        ArtifactReceipt::new(fake_digest, 3),
        actual,
        &candidate,
        &f.contract,
    )
    .unwrap();
    let commit = VerificationCommit::evaluate(
        DecisionId::new("decision").unwrap(),
        lease.provenance().clone(),
        f.contract.clone(),
        candidate,
        vec![collected],
    );
    assert!(f
        .store
        .commit_verification(lease, commit, Some(20))
        .await
        .is_err());
    assert_eq!(f.count("acceptance_decisions"), 0);
}

#[tokio::test]
async fn budget_overrun_blocks_next_attempt_and_does_not_reset_on_reopen() {
    let f = Fixture::new().await;
    let (lease, candidate) = f.freeze().await;
    let view = f
        .store
        .commit_verification(
            lease.clone(),
            synthetic::verification(&candidate, &f.contract, lease.provenance(), Scenario::Fail)
                .unwrap(),
            Some(700),
        )
        .await
        .unwrap();
    assert_eq!(view.state, PersistedRunState::NeedsRepair);
    assert_eq!(view.charged_tokens, 800);
    let reopened = f.reopen();
    let grant = f
        .grant(synthetic::scope("run-1", "attempt-2").unwrap())
        .await;
    assert_eq!(
        reopened
            .begin_attempt(grant, view.revision, view.fence)
            .await
            .unwrap_err(),
        StoreError::BudgetExceeded
    );
    assert_eq!(f.count("attempts"), 1);
}

#[tokio::test]
async fn repair_adds_history_instead_of_overwriting_accepted_or_failed_decisions() {
    let f = Fixture::new().await;
    let (lease, candidate) = f.freeze().await;
    let view = f
        .store
        .commit_verification(
            lease.clone(),
            synthetic::verification(&candidate, &f.contract, lease.provenance(), Scenario::Fail)
                .unwrap(),
            Some(20),
        )
        .await
        .unwrap();
    let scope = synthetic::scope("run-1", "attempt-2").unwrap();
    let lease = f
        .store
        .begin_attempt(f.grant(scope.clone()).await, view.revision, view.fence)
        .await
        .unwrap();
    f.claim(&lease).await;
    let (candidate, manifest) = synthetic::candidate(&scope, &f.contract).unwrap();
    let frozen = f
        .store
        .freeze_candidate(lease, candidate.clone(), manifest, Some(80))
        .await
        .unwrap();
    let lease = f.qa(&candidate, frozen.revision, "first").await;
    let view = f
        .store
        .commit_verification(
            lease.clone(),
            synthetic::verification(&candidate, &f.contract, lease.provenance(), Scenario::Pass)
                .unwrap(),
            Some(20),
        )
        .await
        .unwrap();
    assert_eq!(view.state, PersistedRunState::Accepted);
    assert_eq!(
        (
            view.decision_count,
            view.evidence_count,
            view.charged_tokens
        ),
        (2, 2, 220)
    );
    assert_eq!(f.count("attempts"), 2);
    assert!(f
        .store
        .begin_attempt(
            f.grant(synthetic::scope("run-1", "attempt-3").unwrap())
                .await,
            view.revision,
            view.fence
        )
        .await
        .is_err());
}

#[tokio::test]
async fn task_revision_cannot_be_replaced_by_reusing_identity() {
    let f = Fixture::new().await;
    let scope = synthetic::scope("run-2", "attempt-2").unwrap();
    let mut registration = synthetic::registration(&scope, f.contract.clone());
    registration.title = "changed definition".into();
    assert_eq!(
        f.store
            .create_run(
                &AuthenticatedPrincipal::local_owner(PrincipalId::new("local-owner").unwrap()),
                registration
            )
            .await
            .unwrap_err(),
        StoreError::Conflict
    );
    assert_eq!(f.count("runs"), 1);
}

#[tokio::test]
async fn incomplete_verification_blocks_without_blind_product_repair() {
    let f = Fixture::new().await;
    let (lease, candidate) = f.freeze().await;
    let view = f
        .store
        .commit_verification(
            lease.clone(),
            synthetic::verification(
                &candidate,
                &f.contract,
                lease.provenance(),
                Scenario::Missing,
            )
            .unwrap(),
            None,
        )
        .await
        .unwrap();
    assert_eq!(view.state, PersistedRunState::Blocked);
    assert_eq!(view.charged_tokens, 120);
    assert_eq!(view.decision_count, 0);
    let next = f.qa(&candidate, view.revision, "retry").await;
    let commit =
        synthetic::verification(&candidate, &f.contract, next.provenance(), Scenario::Pass)
            .unwrap();
    let accepted = f
        .store
        .commit_verification(next, commit, Some(20))
        .await
        .unwrap();
    assert_eq!(accepted.state, PersistedRunState::Accepted);
    assert_eq!(accepted.decision_count, 1);
    assert_eq!(accepted.charged_tokens, 140);
    assert_eq!(f.count("verification_runs"), 2);
}

#[tokio::test]
async fn stale_owner_cannot_mutate_current_attempt_even_with_current_revision_and_fence() {
    let f = Fixture::new().await;
    let first = f.begin().await;
    let failed = f
        .store
        .record_failure(
            first.clone(),
            Failure::new(
                FailureCause::Product,
                EffectCertainty::Confirmed,
                "fixture defect",
            ),
            Some(1),
        )
        .await
        .unwrap();
    let next_scope = synthetic::scope("run-1", "attempt-2").unwrap();
    let next = f
        .store
        .begin_attempt(
            f.grant(next_scope.clone()).await,
            failed.revision,
            failed.fence,
        )
        .await
        .unwrap();
    assert_eq!(next.fence(), first.fence() + 1);
    let reopened = f.reopen();
    assert!(reopened.load_attempt_lease(&f.scope).await.is_err());
    let restored = reopened.load_attempt_lease(&next_scope).await.unwrap();
    assert_eq!(restored.fence(), next.fence());
    let forged = AttemptLease::from_store(f.scope.clone(), restored.revision(), restored.fence());
    assert!(reopened
        .record_failure(
            forged,
            Failure::new(
                FailureCause::Product,
                EffectCertainty::Confirmed,
                "stale result"
            ),
            Some(0)
        )
        .await
        .is_err());
    let view = reopened.load_run(f.scope.run_id()).await.unwrap();
    assert_eq!(view.state, PersistedRunState::Running);
    assert_eq!(view.charged_tokens, 501);
}

#[tokio::test]
async fn durable_dispatch_claim_and_scoped_usage_survive_restart() {
    use harness_adapters::engine_protocol::AccountingScope;
    use harness_application::authorization::PolicyRepository;
    use harness_application::execution::{SessionScope, UsageMode, UsageSample};
    use harness_domain::policy::Role;
    let f = Fixture::new().await;
    let lease = f.begin().await;
    let policy = f.store.current_policy(f.scope.project_id()).await.unwrap();
    let engine = EngineId::new("synthetic").unwrap();
    let binding = SessionScope {
        engine_id: engine.clone(),
        engine_version: "fixture".into(),
        auth_profile: "account".into(),
        project_id: f.scope.project_id().clone(),
        workspace_id: "fixture".into(),
        role: Role::Builder,
        policy_digest: policy.digest,
    };
    assert_eq!(
        f.store.inspect_dispatch(&lease).await.unwrap(),
        DispatchStatus::Reserved
    );
    f.store.claim_dispatch(&lease, &binding).await.unwrap();
    let scope = AccountingScope {
        engine_id: engine,
        auth_profile: "account".into(),
        project_id: f.scope.project_id().clone(),
    };
    f.store
        .bind_usage_session(
            &lease,
            scope.clone(),
            "session".into(),
            0,
            UsageMode::SessionCumulative,
            true,
        )
        .await
        .unwrap();
    let sample = UsageSample {
        event_key: "one".into(),
        session_id: "session".into(),
        epoch: 0,
        mode: UsageMode::SessionCumulative,
        input_tokens: Some(10),
        output_tokens: Some(2),
    };
    assert_eq!(
        f.store
            .record_usage(&lease, scope.clone(), sample.clone())
            .await
            .unwrap()
            .input_tokens,
        Some(10)
    );
    let reopened = f.reopen();
    let lease = reopened.load_attempt_lease(&f.scope).await.unwrap();
    assert_eq!(
        reopened.inspect_dispatch(&lease).await.unwrap(),
        DispatchStatus::Claimed
    );
    assert!(reopened.claim_dispatch(&lease, &binding).await.is_err());
    reopened
        .bind_usage_session(
            &lease,
            scope.clone(),
            "session".into(),
            0,
            UsageMode::SessionCumulative,
            false,
        )
        .await
        .unwrap();
    assert!(
        reopened
            .record_usage(&lease, scope.clone(), sample.clone())
            .await
            .unwrap()
            .duplicate
    );
    let next = UsageSample {
        event_key: "two".into(),
        input_tokens: Some(12),
        output_tokens: Some(3),
        ..sample
    };
    let delta = reopened.record_usage(&lease, scope, next).await.unwrap();
    assert_eq!(
        (delta.input_tokens, delta.output_tokens),
        (Some(2), Some(1))
    );
    let (candidate, manifest) = synthetic::candidate(&f.scope, &f.contract).unwrap();
    let view = reopened
        .freeze_candidate(lease, candidate, manifest, Some(15))
        .await
        .unwrap();
    assert_eq!(view.charged_tokens, 15);
}

#[tokio::test]
async fn verification_lease_reload_does_not_authorize_replaying_previous_qa() {
    let f = Fixture::new().await;
    let (first, candidate) = f.freeze().await;
    let stale =
        synthetic::verification(&candidate, &f.contract, first.provenance(), Scenario::Pass)
            .unwrap();
    let first_id = first.id().clone();
    let incomplete = f
        .store
        .interrupt_verification(
            first,
            Failure::new(
                FailureCause::Infrastructure,
                EffectCertainty::NoEffect,
                "checker unavailable",
            ),
            Some(0),
        )
        .await
        .unwrap();
    let next = f.qa(&candidate, incomplete.revision, "second").await;
    let reopened = f.reopen();
    assert!(reopened
        .load_verification_lease(f.scope.run_id(), &first_id)
        .await
        .is_err());
    let restored = reopened
        .load_verification_lease(f.scope.run_id(), next.id())
        .await
        .unwrap();
    assert!(reopened
        .commit_verification(restored.clone(), stale, Some(1))
        .await
        .is_err());
    let valid = synthetic::verification(
        &candidate,
        &f.contract,
        restored.provenance(),
        Scenario::Pass,
    )
    .unwrap();
    assert_eq!(
        reopened
            .commit_verification(restored, valid, Some(2))
            .await
            .unwrap()
            .state,
        PersistedRunState::Accepted
    );
}

#[tokio::test]
async fn verification_claim_is_authorized_durable_and_one_time() {
    let f = Fixture::new().await;
    let builder = f.begin().await;
    f.claim(&builder).await;
    let (candidate, manifest) = synthetic::candidate(&f.scope, &f.contract).unwrap();
    let frozen = f
        .store
        .freeze_candidate(builder, candidate.clone(), manifest, Some(100))
        .await
        .unwrap();
    let lease = f.reserve_qa(&candidate, frozen.revision, "unclaimed").await;
    let owner = AuthenticatedPrincipal::local_owner(PrincipalId::new("local-owner").unwrap());
    let outsider = AuthenticatedPrincipal::local_owner(PrincipalId::new("outsider").unwrap());
    assert_eq!(
        f.store.inspect_verification_dispatch(&lease).await.unwrap(),
        DispatchStatus::Reserved
    );
    let commit =
        synthetic::verification(&candidate, &f.contract, lease.provenance(), Scenario::Pass)
            .unwrap();
    assert!(f
        .store
        .commit_verification(lease.clone(), commit, Some(20))
        .await
        .is_err());
    assert_eq!(f.count("acceptance_decisions"), 0);
    assert!(f
        .store
        .claim_verification_dispatch(&outsider, &lease, &candidate, &f.contract)
        .await
        .is_err());
    assert_eq!(f.count("verification_dispatch_claims"), 0);
    let wrong_manifest = Candidate::new(
        candidate.id().clone(),
        candidate.scope().clone(),
        digest_bytes(b"different candidate").unwrap(),
        candidate.contract_id().clone(),
        candidate.contract_version(),
        candidate.contract_digest().clone(),
    )
    .unwrap();
    assert!(f
        .store
        .claim_verification_dispatch(&owner, &lease, &wrong_manifest, &f.contract)
        .await
        .is_err());
    assert_eq!(f.count("verification_dispatch_claims"), 0);
    f.store
        .claim_verification_dispatch(&owner, &lease, &candidate, &f.contract)
        .await
        .unwrap();
    let reopened = f.reopen();
    let restored = reopened
        .load_verification_lease(f.scope.run_id(), lease.id())
        .await
        .unwrap();
    assert_eq!(
        reopened
            .inspect_verification_dispatch(&restored)
            .await
            .unwrap(),
        DispatchStatus::Claimed
    );
    assert!(reopened
        .claim_verification_dispatch(&owner, &restored, &candidate, &f.contract)
        .await
        .is_err());
    assert!(reopened
        .abandon_unclaimed_verification(&owner, restored.clone(), "no dispatch".into())
        .await
        .is_err());
    let commit = synthetic::verification(
        &candidate,
        &f.contract,
        restored.provenance(),
        Scenario::Pass,
    )
    .unwrap();
    assert_eq!(
        reopened
            .commit_verification(restored, commit, Some(20))
            .await
            .unwrap()
            .state,
        PersistedRunState::Accepted
    );
}

#[tokio::test]
async fn unclaimed_verification_can_be_abandoned_and_retried_without_repair() {
    let f = Fixture::new().await;
    let builder = f.begin().await;
    f.claim(&builder).await;
    let (candidate, manifest) = synthetic::candidate(&f.scope, &f.contract).unwrap();
    let frozen = f
        .store
        .freeze_candidate(builder, candidate.clone(), manifest, Some(100))
        .await
        .unwrap();
    let lease = f.reserve_qa(&candidate, frozen.revision, "unclaimed").await;
    let owner = AuthenticatedPrincipal::local_owner(PrincipalId::new("local-owner").unwrap());
    let outsider = AuthenticatedPrincipal::local_owner(PrincipalId::new("outsider").unwrap());
    assert!(f
        .store
        .abandon_unclaimed_verification(&outsider, lease.clone(), "no effect".into())
        .await
        .is_err());
    let blocked = f
        .store
        .abandon_unclaimed_verification(&owner, lease.clone(), "cancelled before dispatch".into())
        .await
        .unwrap();
    assert_eq!(blocked.state, PersistedRunState::Blocked);
    assert_eq!(blocked.charged_tokens, 100);
    assert!(f
        .store
        .claim_verification_dispatch(&owner, &lease, &candidate, &f.contract)
        .await
        .is_err());
    let retry = f
        .qa(&candidate, blocked.revision, "retry-after-abandon")
        .await;
    let commit =
        synthetic::verification(&candidate, &f.contract, retry.provenance(), Scenario::Pass)
            .unwrap();
    let accepted = f
        .store
        .commit_verification(retry, commit, Some(20))
        .await
        .unwrap();
    assert_eq!(accepted.state, PersistedRunState::Accepted);
    assert_eq!(accepted.charged_tokens, 120);
    assert_eq!(f.count("attempts"), 1);
    assert_eq!(f.count("verification_abandonments"), 1);
}

#[tokio::test]
async fn immediate_verification_reservation_and_claim_are_atomic() {
    let f = Fixture::new().await;
    let builder = f.begin().await;
    f.claim(&builder).await;
    let (candidate, manifest) = synthetic::candidate(&f.scope, &f.contract).unwrap();
    let frozen = f
        .store
        .freeze_candidate(builder, candidate.clone(), manifest, Some(100))
        .await
        .unwrap();
    let owner = AuthenticatedPrincipal::local_owner(PrincipalId::new("local-owner").unwrap());
    let request = VerificationRequest {
        id: VerificationId::new("immediate-qa").unwrap(),
        candidate_id: candidate.id().clone(),
        verifier_execution_id: InvocationId::new("immediate-qa:exec").unwrap(),
        verifier_profile: "synthetic".into(),
        reserved_tokens: 20,
    };
    f.connection().execute_batch("CREATE TRIGGER inject_qa_claim_failure BEFORE INSERT ON events WHEN NEW.event_type='verification_reserved_and_claimed' BEGIN SELECT RAISE(ABORT,'injected'); END;").unwrap();
    assert!(f
        .store
        .begin_verification(
            &owner,
            f.scope.run_id(),
            frozen.revision,
            request.clone(),
            VerificationStart::Claim {
                candidate: &candidate,
                contract: &f.contract
            }
        )
        .await
        .is_err());
    assert_eq!(f.count("verification_runs"), 0);
    assert_eq!(f.count("verification_dispatch_claims"), 0);
    let restored = f.store.load_run(f.scope.run_id()).await.unwrap();
    assert_eq!(
        (
            restored.revision,
            restored.event_count,
            restored.charged_tokens
        ),
        (frozen.revision, frozen.event_count, frozen.charged_tokens)
    );
    f.connection()
        .execute_batch("DROP TRIGGER inject_qa_claim_failure")
        .unwrap();
    let qa = f
        .store
        .begin_verification(
            &owner,
            f.scope.run_id(),
            frozen.revision,
            request,
            VerificationStart::Claim {
                candidate: &candidate,
                contract: &f.contract,
            },
        )
        .await
        .unwrap();
    assert_eq!(
        f.reopen().inspect_verification_dispatch(&qa).await.unwrap(),
        DispatchStatus::Claimed
    );
}

#[tokio::test]
async fn unclaimed_builder_can_be_abandoned_after_lost_ack_without_reusing_epoch() {
    use harness_application::maintenance::BuilderAbandonmentStore;
    let f = Fixture::new().await;
    let old = f.begin().await;
    let reopened = f.reopen();
    let lease = reopened.load_attempt_lease(&f.scope).await.unwrap();
    let owner = AuthenticatedPrincipal::local_owner(PrincipalId::new("local-owner").unwrap());
    let outsider = AuthenticatedPrincipal::local_owner(PrincipalId::new("outsider").unwrap());
    assert_eq!(
        reopened.inspect_dispatch(&lease).await.unwrap(),
        DispatchStatus::Reserved
    );
    assert!(matches!(
        reopened
            .abandon_unclaimed_builder(&outsider, lease.clone(), "not authorized".into())
            .await,
        Err(StoreError::AuthorizationDenied(_))
    ));
    let blocked = reopened
        .abandon_unclaimed_builder(&owner, lease, "lost reservation response; no claim".into())
        .await
        .unwrap();
    assert_eq!(blocked.state, PersistedRunState::Blocked);
    assert_eq!(blocked.charged_tokens, 0);
    assert_eq!(blocked.fence, old.fence());
    assert_eq!(f.count("builder_abandonments"), 1);
    assert!(reopened.inspect_dispatch(&old).await.is_err());
    let ready = reopened
        .acknowledge_retry(
            &owner,
            f.scope.run_id(),
            blocked.revision,
            "reservation recovered".into(),
        )
        .await
        .unwrap();
    let successor = synthetic::scope("run-1", "attempt-2").unwrap();
    let next = reopened
        .begin_attempt(f.grant(successor).await, ready.revision, ready.fence)
        .await
        .unwrap();
    assert_eq!(next.fence(), old.fence() + 1);
    assert_eq!(f.count("attempts"), 2);
}

#[tokio::test]
async fn claimed_builder_cannot_use_preclaim_recovery() {
    use harness_application::maintenance::BuilderAbandonmentStore;
    let f = Fixture::new().await;
    let lease = f.begin().await;
    f.claim(&lease).await;
    let owner = AuthenticatedPrincipal::local_owner(PrincipalId::new("local-owner").unwrap());
    assert!(f
        .reopen()
        .abandon_unclaimed_builder(&owner, lease, "cannot prove process stopped".into())
        .await
        .is_err());
    let restored = f.store.load_run(f.scope.run_id()).await.unwrap();
    assert_eq!(restored.state, PersistedRunState::Running);
    assert_eq!(restored.charged_tokens, 500);
    assert_eq!(f.count("builder_abandonments"), 0);
}

#[tokio::test]
async fn terminal_synthetic_qa_usage_attestation_keeps_acceptance_history() {
    use harness_application::maintenance::{
        MaintenanceStore, SyntheticUsageAttestation, SyntheticUsageTarget,
    };
    let f = Fixture::new().await;
    let (lease, candidate) = f.freeze().await;
    let id = lease.id().clone();
    let commit =
        synthetic::verification(&candidate, &f.contract, lease.provenance(), Scenario::Pass)
            .unwrap();
    let accepted = f
        .store
        .commit_verification(lease, commit, None)
        .await
        .unwrap();
    assert_eq!(accepted.state, PersistedRunState::Accepted);
    assert_eq!(accepted.charged_tokens, 120);
    let owner = AuthenticatedPrincipal::local_owner(PrincipalId::new("local-owner").unwrap());
    let outsider = AuthenticatedPrincipal::local_owner(PrincipalId::new("outsider").unwrap());
    let receipt = SyntheticUsageAttestation {
        target: SyntheticUsageTarget::Verification(id),
        final_tokens: 4,
        reason: "fixture counter recovered".into(),
    };
    let reopened = f.reopen();
    assert!(reopened
        .settle_synthetic_terminal_usage(
            &outsider,
            f.scope.run_id(),
            accepted.revision,
            receipt.clone()
        )
        .await
        .is_err());
    let settled = reopened
        .settle_synthetic_terminal_usage(
            &owner,
            f.scope.run_id(),
            accepted.revision,
            receipt.clone(),
        )
        .await
        .unwrap();
    assert_eq!(settled.state, PersistedRunState::Accepted);
    assert_eq!(settled.charged_tokens, 104);
    assert_eq!(settled.decision_count, accepted.decision_count);
    assert_eq!(settled.evidence_count, accepted.evidence_count);
    assert_eq!(settled.revision, accepted.revision + 1);
    assert!(reopened
        .settle_synthetic_terminal_usage(&owner, f.scope.run_id(), settled.revision, receipt)
        .await
        .is_err());
    assert_eq!(
        f.reopen()
            .load_run(f.scope.run_id())
            .await
            .unwrap()
            .charged_tokens,
        104
    );
    assert_eq!(f.count("synthetic_usage_settlements"), 1);
}
