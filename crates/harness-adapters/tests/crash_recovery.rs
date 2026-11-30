//! Abrupt-process gates for the local SQLite foundation. These tests do not
//! assert that a daemon, live engine supervisor, or reconciliation loop exists.
use harness_adapters::sqlite::SqliteStore;
use harness_adapters::synthetic;
use harness_application::authorization::{AuthenticatedPrincipal, Authorizer, ExecutionBoundary};
use harness_application::persistence::{
    BuilderLifecycleStore,
    PersistedRunState,
    RunReader,
    RunRegistrationStore,
    StoreError,
};
use harness_domain::{EngineId, ExecutionScope, PrincipalId};
use rusqlite::{params, Connection, TransactionBehavior};
use std::path::Path;
use std::process::Command;

const CHILD_MODE: &str = "HARNESS_TEST_CRASH_MODE";
const CHILD_DATABASE: &str = "HARNESS_TEST_CRASH_DATABASE";
const CRASH_EXIT: i32 = 77;

fn scope(attempt: &str) -> ExecutionScope {
    synthetic::scope("crash-run", attempt).expect("valid fixture scope")
}
fn owner() -> AuthenticatedPrincipal {
    AuthenticatedPrincipal::local_owner(PrincipalId::new("local-owner").expect("valid owner"))
}
async fn initialize(path: &Path) {
    let store = SqliteStore::open(path).expect("open fixture store");
    store
        .install_policy(synthetic::policy())
        .await
        .expect("install fixture policy");
    store
        .create_run(
            &owner(),
            synthetic::registration(
                &scope("crash-attempt"),
                synthetic::contract().expect("fixture contract"),
            ),
        )
        .await
        .expect("register fixture run");
}
fn run_crashing_child(mode: &str, path: &Path) {
    let output = Command::new(std::env::current_exe().expect("integration-test executable"))
        .args([
            "--exact",
            "crash_subprocess_helper",
            "--ignored",
            "--nocapture",
        ])
        .env(CHILD_MODE, mode)
        .env(CHILD_DATABASE, path)
        .output()
        .expect("launch crash helper without a shell");
    assert_eq!(
        output.status.code(),
        Some(CRASH_EXIT),
        "helper must reach its explicit process::exit point, stdout={}, stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[tokio::test]
async fn abrupt_exit_before_commit_rolls_back_state_event_and_reservation() {
    let directory = tempfile::tempdir().expect("temporary fixture directory");
    let path = directory.path().join("state with spaces.sqlite3");
    initialize(&path).await;
    run_crashing_child("before_commit", &path);

    // A different process abandoned the transaction without running Drop. A
    // fresh store/connection must see only the previously committed state.
    let reopened = SqliteStore::open(&path).expect("reopen after abrupt exit");
    let view = reopened
        .load_run(scope("crash-attempt").run_id())
        .await
        .expect("read recovered run");
    assert_eq!(view.state, PersistedRunState::Ready);
    assert_eq!(view.revision, 0);
    assert_eq!(view.event_count, 1);
    assert_eq!(view.charged_tokens, 0);
    assert_eq!(view.evidence_count, 0);
    assert_eq!(view.decision_count, 0);
    let connection = Connection::open(&path).expect("inspect recovered database");
    let partial_rows: i64 = connection.query_row("SELECT (SELECT count(*) FROM attempts) + (SELECT count(*) FROM budget_reservations) + (SELECT count(*) FROM step_executions)", [], |row| row.get(0)).expect("read abandoned row counts");
    assert_eq!(partial_rows, 0);
}

#[tokio::test]
async fn abrupt_exit_after_dispatch_commit_retains_intent_and_held_budget() {
    let directory = tempfile::tempdir().expect("temporary fixture directory");
    let path = directory.path().join("state with spaces.sqlite3");
    initialize(&path).await;
    run_crashing_child("after_commit", &path);

    let reopened = SqliteStore::open(&path).expect("reopen after committed intent");
    let first = scope("crash-attempt");
    let view = reopened
        .load_run(first.run_id())
        .await
        .expect("load surviving intent");
    assert_eq!(view.state, PersistedRunState::Running);
    assert_eq!(view.revision, 1);
    assert_eq!(view.event_count, 2);
    assert_eq!(view.charged_tokens, 500);
    assert_eq!(view.token_limit, 1_000);
    assert_eq!(view.evidence_count, 0);
    assert_eq!(view.decision_count, 0);
    assert!(view.current_candidate.is_none());

    let connection = Connection::open(&path).expect("inspect surviving reservation");
    let reservation: (String, Option<i64>, i64) = connection.query_row("SELECT state,observed_tokens,reserved_tokens FROM budget_reservations WHERE attempt_id=?1", [first.attempt_id().as_str()], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?))).expect("read held reservation");
    assert_eq!(reservation, ("held".into(), None, 500));

    // A new valid grant cannot turn a pre-crash running run into a new dispatch.
    // Reopening is observational; it neither releases budget nor invents an ACK.
    let grant = Authorizer::new(&reopened)
        .authorize_attempt(
            &owner(),
            scope("later-attempt"),
            EngineId::new("synthetic").expect("fixture engine"),
            500,
            ExecutionBoundary::Synthetic,
        )
        .await
        .expect("new request remains policy-authorized");
    let retry = reopened
        .begin_attempt(grant, view.revision, view.fence)
        .await;
    assert!(matches!(retry, Err(StoreError::Conflict)));
    let unchanged = reopened
        .load_run(first.run_id())
        .await
        .expect("reload after blocked dispatch");
    assert_eq!(unchanged.state, PersistedRunState::Running);
    assert_eq!(unchanged.revision, view.revision);
    assert_eq!(unchanged.event_count, view.event_count);
    assert_eq!(unchanged.charged_tokens, 500);
    let attempts: i64 = connection
        .query_row("SELECT count(*) FROM attempts", [], |row| row.get(0))
        .expect("count surviving attempts");
    assert_eq!(attempts, 1);
}

/// Only the two parent tests invoke this helper, in a separate test process.
/// `process::exit` is intentional: neither SQLite transaction Drop nor runtime
/// shutdown may clean up the selected crash window.
#[test]
#[ignore = "subprocess helper; exercised by the two crash recovery parent tests"]
fn crash_subprocess_helper() {
    let mode = std::env::var(CHILD_MODE).expect("parent supplied crash mode");
    let path = std::env::var_os(CHILD_DATABASE).expect("parent supplied fixture database");
    match mode.as_str() {
        "before_commit" => {
            // This gate exercises SQLite's atomicity under abrupt process exit;
            // the normal StateStore rollback/error path has separate Rust tests.
            let mut connection = Connection::open(path).expect("open child connection");
            connection
                .pragma_update(None, "foreign_keys", true)
                .expect("enable foreign keys");
            connection
                .pragma_update(None, "recursive_triggers", true)
                .expect("enable immutable-record guards");
            connection
                .pragma_update(None, "journal_mode", "WAL")
                .expect("use WAL");
            connection
                .pragma_update(None, "synchronous", "FULL")
                .expect("full durability");
            let transaction = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .expect("begin crash fixture transaction");
            let scope = scope("crash-attempt");
            transaction
                .execute(
                    "UPDATE runs SET state='running',revision=revision+1,fence=fence+1 WHERE run_id=?1",
                    [scope.run_id().as_str()],
                )
                .expect("write uncommitted state");
            transaction.execute("INSERT INTO step_executions(step_id,run_id,step_key,state) VALUES(?1,?2,'implementation','running')", params![scope.step_id().as_str(), scope.run_id().as_str()]).expect("write uncommitted step");
            transaction.execute("INSERT INTO attempts(attempt_id,run_id,step_id,engine_id,state,fence) VALUES(?1,?2,?3,'synthetic','running',2)", params![scope.attempt_id().as_str(), scope.run_id().as_str(), scope.step_id().as_str()]).expect("write uncommitted attempt");
            transaction.execute("INSERT INTO budget_reservations(reservation_id,run_id,step_id,attempt_id,reserved_tokens,state) VALUES(?1,?2,?3,?1,500,'held')", params![scope.attempt_id().as_str(), scope.run_id().as_str(), scope.step_id().as_str()]).expect("write uncommitted reservation");
            transaction.execute("INSERT INTO events(run_id,run_sequence,event_type,payload_json) VALUES(?1,2,'uncommitted_crash_probe','{}')", [scope.run_id().as_str()]).expect("write uncommitted event");
            std::process::exit(CRASH_EXIT);
        }
        "after_commit" => {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("child runtime");
            runtime.block_on(async {
                let store = SqliteStore::open(&path).expect("open child store");
                let scope = scope("crash-attempt");
                let view = store
                    .load_run(scope.run_id())
                    .await
                    .expect("load child run");
                let grant = Authorizer::new(&store)
                    .authorize_attempt(
                        &owner(),
                        scope,
                        EngineId::new("synthetic").expect("fixture engine"),
                        500,
                        ExecutionBoundary::Synthetic,
                    )
                    .await
                    .expect("authorize child attempt");
                store
                    .begin_attempt(grant, view.revision, view.fence)
                    .await
                    .expect("commit actual StateStore intent and reservation");
                // No engine runs and no completion/usage acknowledgement is
                // persisted after this committed dispatch-intent boundary.
                std::process::exit(CRASH_EXIT);
            });
        }
        _ => panic!("unknown test-only crash mode"),
    }
}
