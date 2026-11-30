use harness_adapters::sqlite::SqliteStore;
use harness_adapters::synthetic;
use harness_application::authorization::{AuthenticatedPrincipal, Authorizer, ExecutionBoundary};
use harness_application::persistence::{
    BuilderLifecycleStore, BuilderStore,
    PersistedRunState,
    RunReader,
    RunRegistrationStore,
    VerificationRequest,
    VerificationStart,
    VerificationLifecycleStore, VerificationStore,
};
use harness_domain::{
    EffectCertainty, EngineId, Failure, FailureCause, InvocationId, PrincipalId, VerificationId,
};

#[tokio::test]
async fn verification_port_product_failure_is_journaled_without_blind_repair() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("review.db");
    let store = SqliteStore::open(&path).unwrap();
    store.install_policy(synthetic::policy()).await.unwrap();
    let scope = synthetic::scope("review-run", "review-attempt").unwrap();
    let contract = synthetic::contract().unwrap();
    let view = store
        .create_run(
            &AuthenticatedPrincipal::local_owner(PrincipalId::new("local-owner").unwrap()),
            synthetic::registration(&scope, contract.clone()),
        )
        .await
        .unwrap();
    let grant = Authorizer::new(&store)
        .authorize_attempt(
            &AuthenticatedPrincipal::local_owner(PrincipalId::new("local-owner").unwrap()),
            scope.clone(),
            EngineId::new("synthetic").unwrap(),
            500,
            ExecutionBoundary::Synthetic,
        )
        .await
        .unwrap();
    let lease = store
        .begin_attempt(grant, view.revision, view.fence)
        .await
        .unwrap();
    use harness_application::authorization::PolicyRepository;
    use harness_application::execution::SessionScope;
    let policy = store.current_policy(scope.project_id()).await.unwrap();
    store
        .claim_dispatch(
            &lease,
            &SessionScope {
                engine_id: EngineId::new("synthetic").unwrap(),
                engine_version: "fixture".into(),
                auth_profile: "fixture".into(),
                project_id: scope.project_id().clone(),
                workspace_id: "fixture".into(),
                role: harness_domain::policy::Role::Builder,
                policy_digest: policy.digest,
            },
        )
        .await
        .unwrap();
    let (candidate, manifest) = synthetic::candidate(&scope, &contract).unwrap();
    let frozen = store
        .freeze_candidate(lease, candidate.clone(), manifest, Some(100))
        .await
        .unwrap();

    let lease = store
        .begin_verification(
            &AuthenticatedPrincipal::local_owner(PrincipalId::new("local-owner").unwrap()),
            scope.run_id(),
            frozen.revision,
            VerificationRequest {
                id: VerificationId::new("qa-1").unwrap(),
                candidate_id: candidate.id().clone(),
                verifier_execution_id: InvocationId::new("qa-execution").unwrap(),
                verifier_profile: "synthetic".into(),
                reserved_tokens: 20,
            },
            VerificationStart::ReserveOnly,
        )
        .await
        .unwrap();
    store
        .claim_verification_dispatch(
            &AuthenticatedPrincipal::local_owner(PrincipalId::new("local-owner").unwrap()),
            &lease,
            &candidate,
            &contract,
        )
        .await
        .unwrap();
    store
        .interrupt_verification(
            lease,
            Failure::new(
                FailureCause::Product,
                EffectCertainty::Confirmed,
                "verification port failed without producing a verified gate decision",
            ),
            Some(20),
        )
        .await
        .unwrap();

    let reopened = SqliteStore::open(&path).unwrap();
    let restored = reopened.load_run(scope.run_id()).await.unwrap();
    assert_eq!(restored.state, PersistedRunState::Blocked);
    assert_eq!(restored.revision, 4);
    assert_eq!(restored.event_count, 7);
    assert_eq!(restored.decision_count, 0);
    assert_eq!(restored.evidence_count, 0);
    assert_eq!(restored.charged_tokens, 120);

    let connection = rusqlite::Connection::open(path).unwrap();
    let attempt_state: String = connection
        .query_row("SELECT state FROM attempts", [], |row| row.get(0))
        .unwrap();
    let step_state: String = connection
        .query_row("SELECT state FROM step_executions", [], |row| row.get(0))
        .unwrap();
    let last_event: String = connection
        .query_row(
            "SELECT event_type FROM events ORDER BY run_sequence DESC LIMIT 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let last_payload: String = connection
        .query_row(
            "SELECT payload_json FROM events ORDER BY run_sequence DESC LIMIT 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let payload: serde_json::Value = serde_json::from_str(&last_payload).unwrap();
    assert_eq!(
        attempt_state, "succeeded",
        "builder history stays immutable"
    );
    assert_eq!(step_state, "succeeded");
    assert_eq!(last_event, "verification_incomplete");
    assert_eq!(
        payload["state"], "inconclusive",
        "journal records the applied recovery decision"
    );
}

#[tokio::test]
async fn denied_registration_leaves_no_business_state() {
    use harness_application::persistence::StoreError;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("denied.db");
    let store = SqliteStore::open(&path).unwrap();
    store.install_policy(synthetic::policy()).await.unwrap();
    let scope = synthetic::scope("denied-run", "denied-attempt").unwrap();
    let principal = AuthenticatedPrincipal::local_owner(PrincipalId::new("untrusted").unwrap());
    let result = store
        .create_run(
            &principal,
            synthetic::registration(&scope, synthetic::contract().unwrap()),
        )
        .await;
    assert!(matches!(result, Err(StoreError::AuthorizationDenied(_))));
    let connection = rusqlite::Connection::open(path).unwrap();
    for table in [
        "contracts",
        "requirements",
        "tasks",
        "runs",
        "events",
        "attempts",
        "budget_reservations",
    ] {
        let rows: i64 = connection
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(rows, 0, "denied intake changed {table}");
    }
}

#[tokio::test]
async fn run_executor_denial_precedes_registration_and_dispatch() {
    use harness_adapters::engine_protocol::WatchCancellation;
    use harness_adapters::synthetic::Scenario;
    use harness_application::authorization::PolicyRepository;
    use harness_application::execution::{EngineSelection, ExecutionRequest, SessionScope};
    use harness_application::persistence::StoreError;
    use harness_application::run_executor::{RunCommand, RunExecutor};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("denied-executor.db");
    let store = SqliteStore::open(&path).unwrap();
    store.install_policy(synthetic::policy()).await.unwrap();
    let scope = synthetic::scope("denied-executor-run", "denied-executor-attempt").unwrap();
    let policy = store.current_policy(scope.project_id()).await.unwrap();
    let engine = EngineId::new("synthetic").unwrap();
    let command = RunCommand {
        registration: synthetic::registration(&scope, synthetic::contract().unwrap()),
        request: ExecutionRequest {
            scope: scope.clone(),
            selection: EngineSelection {
                engine_id: engine.clone(),
                model: None,
                reasoning_effort: None,
                auth_profile: "fixture".into(),
            },
            session_scope: SessionScope {
                engine_id: engine,
                engine_version: "fixture".into(),
                auth_profile: "fixture".into(),
                project_id: scope.project_id().clone(),
                workspace_id: "fixture".into(),
                role: harness_domain::policy::Role::Builder,
                policy_digest: policy.digest,
            },
            resume: None,
            prompt: "synthetic fixture".into(),
            deadline: Instant::now() + Duration::from_secs(60),
            cancellation: Arc::new(WatchCancellation::new()),
        },
        boundary: ExecutionBoundary::Synthetic,
        builder_tokens: 500,
        verification_tokens: 20,
        verification_id: VerificationId::new("denied-qa").unwrap(),
        verifier_execution_id: InvocationId::new("denied-qa-execution").unwrap(),
        verifier_profile: "synthetic".into(),
    };
    let principal = AuthenticatedPrincipal::local_owner(PrincipalId::new("untrusted").unwrap());
    let stages = synthetic::SyntheticStages(Scenario::Pass);
    let result = RunExecutor::new(&store, &store)
        .run_once(&principal, command, &stages, &stages)
        .await;
    assert!(matches!(result, Err(StoreError::AuthorizationDenied(_))));
    let connection = rusqlite::Connection::open(path).unwrap();
    for table in [
        "contracts",
        "requirements",
        "tasks",
        "runs",
        "events",
        "attempts",
        "dispatch_claims",
        "budget_reservations",
    ] {
        let rows: i64 = connection
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(rows, 0, "denied executor changed {table}");
    }
}
