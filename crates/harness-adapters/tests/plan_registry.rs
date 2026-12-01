//! Rust integration for the trusted local approval command. SQL alone cannot
//! prove caller authentication, byte validation or idempotent command replies.
use harness_adapters::records::digest_bytes;
use harness_adapters::sqlite::SqliteStore;
use harness_adapters::synthetic;
use harness_application::authorization::{AuthenticatedPrincipal, Authorizer, ExecutionBoundary};
use harness_application::persistence::{BuilderLifecycleStore, RunRegistrationStore, StoreError};
use harness_domain::{EngineId, ExecutionScope, PrincipalId};
use serde_json::{json, Value};
use std::path::PathBuf;
use tempfile::TempDir;

fn principal(id: &str) -> AuthenticatedPrincipal {
    AuthenticatedPrincipal::local_owner(PrincipalId::new(id).unwrap())
}

struct Fixture {
    _directory: TempDir,
    database: PathBuf,
    store: SqliteStore,
    scope: ExecutionScope,
    plan: Value,
    routes: Vec<u8>,
}

impl Fixture {
    async fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("state.db");
        let store = SqliteStore::open(&database).unwrap();
        let policy = store.install_policy(synthetic::policy()).await.unwrap();
        let scope = synthetic::scope("plan-run", "plan-attempt").unwrap();
        let contract = synthetic::contract().unwrap();
        store
            .create_run(
                &principal("local-owner"),
                synthetic::registration(&scope, contract.clone()),
            )
            .await
            .unwrap();
        let selection = json!({"engine":"synthetic","model":null,"reasoning_effort":null,"auth_profile":"test-profile"});
        let routes = serde_json::to_vec(
            &json!({"schema_version":1,"project_id":scope.project_id().as_str(),
            "planner":selection,"builder":selection,"evaluator":selection}),
        )
        .unwrap();
        let plan = json!({"schema_version":1,"project_id":scope.project_id().as_str(),"task_id":scope.task_id().as_str(),
            "task_version":scope.task_version(),"plan_revision":1,"policy_digest":policy.digest.as_str(),
            "contract_digest":contract.digest().as_str(),"routes_digest":digest_bytes(&routes).unwrap().as_str(),
            "steps":[{"id":"S01","objective":"One complete synthetic task","depends_on":[],
                "proposed_paths":["fixture.txt"],"criteria":["behavior"]}]});
        Self {
            _directory: directory,
            database,
            store,
            scope,
            plan,
            routes,
        }
    }

    async fn approve(&self, who: &str, plan: &Value, routes: &[u8]) -> Result<Value, StoreError> {
        SqliteStore::approve_plan_existing(
            self.database.clone(),
            principal(who),
            self.scope.run_id().clone(),
            serde_json::to_vec(plan).unwrap(),
            routes.to_vec(),
        )
        .await
    }

    fn counts(&self) -> (i64, i64, i64) {
        rusqlite::Connection::open(&self.database).unwrap().query_row(
            "SELECT (SELECT count(*) FROM policy_role_routes),(SELECT count(*) FROM approved_plans), \
             (SELECT count(*) FROM attempts)", [], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap()
    }
}

#[tokio::test]
async fn exact_replay_and_inspection_do_not_create_execution_authority() {
    let f = Fixture::new().await;
    let first = f.approve("local-owner", &f.plan, &f.routes).await.unwrap();
    assert_eq!(first["approved"], true);
    assert_eq!(first["replayed"], false);
    assert_eq!(first["execution_authorized"], false);
    // Reopen the database in the next command after a lost response.
    let repeated = f.approve("local-owner", &f.plan, &f.routes).await.unwrap();
    assert_eq!(repeated["replayed"], true);
    assert_eq!(first["plan_digest"], repeated["plan_digest"]);
    let report =
        SqliteStore::inspect_plan_step(f.database.clone(), f.scope.run_id().clone(), "S01".into())
            .await
            .unwrap();
    assert_eq!(report["plan_digest"], first["plan_digest"]);
    assert_eq!(report["execution_authorized"], false);
    assert!(report["dependencies_satisfied"].is_null());
    assert!(report["builder"].get("auth_profile").is_none());
    assert_eq!(f.counts(), (1, 1, 0));
}

#[tokio::test]
async fn denies_wrong_owner_forged_digest_and_multiple_steps_without_rows() {
    let f = Fixture::new().await;
    assert!(matches!(
        f.approve("intruder", &f.plan, &f.routes).await,
        Err(StoreError::AuthorizationDenied(_))
    ));
    let mut forged = f.plan.clone();
    forged["policy_digest"] = json!("0".repeat(64));
    assert!(f.approve("local-owner", &forged, &f.routes).await.is_err());
    let mut multi = f.plan.clone();
    let mut step = multi["steps"][0].clone();
    step["id"] = json!("S02");
    step["depends_on"] = json!(["S01"]);
    multi["steps"].as_array_mut().unwrap().push(step);
    assert!(f.approve("local-owner", &multi, &f.routes).await.is_err());
    assert_eq!(f.counts(), (0, 0, 0));
}

#[tokio::test]
async fn same_revision_conflict_and_route_binding_are_enforced() {
    let f = Fixture::new().await;
    f.approve("local-owner", &f.plan, &f.routes).await.unwrap();
    let mut changed = f.plan.clone();
    changed["steps"][0]["objective"] = json!("Different objective");
    assert!(matches!(
        f.approve("local-owner", &changed, &f.routes).await,
        Err(StoreError::Conflict)
    ));
    changed["plan_revision"] = json!(2);
    let mut routes = f.routes.clone();
    routes.push(b' ');
    changed["routes_digest"] = json!(digest_bytes(&routes).unwrap().as_str());
    assert!(matches!(
        f.approve("local-owner", &changed, &routes).await,
        Err(StoreError::Conflict)
    ));
    changed["routes_digest"] = f.plan["routes_digest"].clone();
    f.approve("local-owner", &changed, &f.routes).await.unwrap();
    assert!(matches!(
        f.approve("local-owner", &f.plan, &f.routes).await,
        Err(StoreError::Conflict)
    ));
    assert_eq!(f.counts(), (1, 2, 0));
}

#[tokio::test]
async fn legacy_reservation_cannot_bypass_approved_task() {
    let f = Fixture::new().await;
    let grant = Authorizer::new(&f.store)
        .authorize_attempt(
            &principal("local-owner"),
            f.scope.clone(),
            EngineId::new("synthetic").unwrap(),
            10,
            ExecutionBoundary::Synthetic,
        )
        .await
        .unwrap();
    f.approve("local-owner", &f.plan, &f.routes).await.unwrap();
    assert!(matches!(
        f.store.begin_attempt(grant, 0, 1).await,
        Err(StoreError::Conflict)
    ));
    assert_eq!(f.counts(), (1, 1, 0));
}

#[tokio::test]
async fn rotated_policy_does_not_replay_or_inspect_old_approval() {
    let f = Fixture::new().await;
    f.approve("local-owner", &f.plan, &f.routes).await.unwrap();
    let mut policy = synthetic::policy();
    policy.revision = 2;
    f.store.install_policy(policy).await.unwrap();
    assert!(matches!(
        f.approve("local-owner", &f.plan, &f.routes).await,
        Err(StoreError::AuthorizationChanged)
    ));
    assert!(matches!(
        SqliteStore::inspect_plan_step(f.database.clone(), f.scope.run_id().clone(), "S01".into())
            .await,
        Err(StoreError::AuthorizationChanged)
    ));
    assert_eq!(f.counts(), (1, 1, 0));
}

#[tokio::test]
async fn missing_database_is_not_created() {
    let f = Fixture::new().await;
    let missing = f.database.with_file_name("missing.db");
    assert!(SqliteStore::approve_plan_existing(
        missing.clone(),
        principal("local-owner"),
        f.scope.run_id().clone(),
        serde_json::to_vec(&f.plan).unwrap(),
        f.routes.clone()
    )
    .await
    .is_err());
    assert!(SqliteStore::inspect_plan_step(
        missing.clone(),
        f.scope.run_id().clone(),
        "S01".into()
    )
    .await
    .is_err());
    assert!(!missing.exists());
}

#[tokio::test]
async fn inspection_resolves_only_the_latest_logical_step() {
    let f = Fixture::new().await;
    f.approve("local-owner", &f.plan, &f.routes).await.unwrap();
    let mut next = f.plan.clone();
    next["plan_revision"] = json!(2);
    next["steps"][0]["id"] = json!("S02");
    let approved = f.approve("local-owner", &next, &f.routes).await.unwrap();
    let report =
        SqliteStore::inspect_plan_step(f.database.clone(), f.scope.run_id().clone(), "S02".into())
            .await
            .unwrap();
    assert_eq!(report["plan_revision"], 2);
    assert_eq!(report["plan_digest"], approved["plan_digest"]);
    assert_eq!(report["execution_authorized"], false);
    assert!(report["builder"].get("auth_profile").is_none());
    assert!(SqliteStore::inspect_plan_step(
        f.database.clone(),
        f.scope.run_id().clone(),
        "S01".into()
    )
    .await
    .is_err());
    assert_eq!(f.counts(), (1, 2, 0));
}

#[tokio::test]
async fn inspection_rejects_changed_approved_bytes_without_falling_back() {
    let f = Fixture::new().await;
    f.approve("local-owner", &f.plan, &f.routes).await.unwrap();
    let mut next = f.plan.clone();
    next["plan_revision"] = json!(2);
    f.approve("local-owner", &next, &f.routes).await.unwrap();
    // Simulate offline storage corruption only in this disposable fixture.
    // Whitespace changes the exact approved bytes but leaves valid JSON and FKs.
    rusqlite::Connection::open(&f.database)
        .unwrap()
        .execute_batch(
            "DROP TRIGGER approved_plan_immutable_update;
             UPDATE approved_plans SET document_json=document_json || ' ' WHERE plan_revision=2;",
        )
        .unwrap();
    assert!(SqliteStore::inspect_plan_step(
        f.database.clone(),
        f.scope.run_id().clone(),
        "S01".into()
    )
    .await
    .is_err());
    assert_eq!(f.counts(), (1, 2, 0));
}

#[tokio::test]
async fn inspection_rejects_changed_trusted_route_bytes() {
    let f = Fixture::new().await;
    f.approve("local-owner", &f.plan, &f.routes).await.unwrap();
    // A route document is bound by its raw digest, not just decoded semantics.
    rusqlite::Connection::open(&f.database)
        .unwrap()
        .execute_batch(
            "DROP TRIGGER role_routes_immutable_update;
             UPDATE policy_role_routes SET document_json=document_json || ' ';",
        )
        .unwrap();
    assert!(SqliteStore::inspect_plan_step(
        f.database.clone(),
        f.scope.run_id().clone(),
        "S01".into()
    )
    .await
    .is_err());
    assert_eq!(f.counts(), (1, 1, 0));
}

#[tokio::test]
async fn replay_rejects_tampered_approval_owner() {
    let f = Fixture::new().await;
    f.approve("local-owner", &f.plan, &f.routes).await.unwrap();
    // Simulate offline corruption in this disposable database only.
    rusqlite::Connection::open(&f.database)
        .unwrap()
        .execute_batch(
            "DROP TRIGGER approved_plan_immutable_update;
             UPDATE approved_plans SET approved_by='intruder';",
        )
        .unwrap();
    assert!(matches!(
        f.approve("local-owner", &f.plan, &f.routes).await,
        Err(StoreError::AuthorizationChanged)
    ));
    assert!(matches!(
        SqliteStore::inspect_plan_step(f.database.clone(), f.scope.run_id().clone(), "S01".into())
            .await,
        Err(StoreError::AuthorizationChanged)
    ));
    assert_eq!(f.counts(), (1, 1, 0));
}

#[tokio::test]
async fn concurrent_exact_approvals_commit_once_and_replay_once() {
    let f = Fixture::new().await;
    let (first, second) = tokio::join!(
        f.approve("local-owner", &f.plan, &f.routes),
        f.approve("local-owner", &f.plan, &f.routes),
    );
    let first = first.unwrap();
    let second = second.unwrap();
    assert_ne!(first["replayed"], second["replayed"]);
    assert_eq!(first["plan_digest"], second["plan_digest"]);
    assert_eq!(first["execution_authorized"], false);
    assert_eq!(second["execution_authorized"], false);
    assert_eq!(f.counts(), (1, 1, 0));
}

#[tokio::test]
async fn concurrent_conflicting_approvals_have_one_winner() {
    let f = Fixture::new().await;
    let mut other = f.plan.clone();
    other["steps"][0]["objective"] = json!("A different valid objective");
    let (first, second) = tokio::join!(
        f.approve("local-owner", &f.plan, &f.routes),
        f.approve("local-owner", &other, &f.routes),
    );
    let winner = match (first, second) {
        (Ok(winner), Err(StoreError::Conflict)) | (Err(StoreError::Conflict), Ok(winner)) => {
            winner
        }
        _ => panic!("expected exactly one approval and one conflict"),
    };
    let report =
        SqliteStore::inspect_plan_step(f.database.clone(), f.scope.run_id().clone(), "S01".into())
            .await
            .unwrap();
    assert_eq!(report["plan_digest"], winner["plan_digest"]);
    assert_eq!(report["execution_authorized"], false);
    assert_eq!(f.counts(), (1, 1, 0));
}

#[tokio::test]
async fn concurrent_approval_and_legacy_reservation_are_mutually_exclusive() {
    let f = Fixture::new().await;
    let grant = Authorizer::new(&f.store)
        .authorize_attempt(
            &principal("local-owner"),
            f.scope.clone(),
            EngineId::new("synthetic").unwrap(),
            10,
            ExecutionBoundary::Synthetic,
        )
        .await
        .unwrap();
    let (approval, reservation) = tokio::join!(
        f.approve("local-owner", &f.plan, &f.routes),
        f.store.begin_attempt(grant, 0, 1),
    );
    match (approval, reservation) {
        (Ok(report), Err(StoreError::Conflict)) => {
            assert_eq!(report["execution_authorized"], false);
            assert_eq!(f.counts(), (1, 1, 0));
        }
        (Err(StoreError::Conflict), Ok(_)) => assert_eq!(f.counts(), (0, 0, 1)),
        _ => panic!("expected approval or reservation to win, never both"),
    }
}
