use harness_adapters::records::{contract_bytes, coverage_json, digest_bytes, expected_json};
use harness_adapters::{sqlite::SqliteStore, synthetic};
use harness_application::accounting::{AccountingScope, AccountingStore, UsageMode, UsageSample};
use harness_application::persistence::{RunDetailReader, RunReader};
use harness_domain::EngineId;
use rusqlite::{params, Connection};
use std::path::Path;

const LEGACY_MIGRATIONS: &[&str] = &[
    include_str!("../../../migrations/0001_foundation.sql"),
    include_str!("../../../migrations/0002_correctness.sql"),
    include_str!("../../../migrations/0003_rejection_guard.sql"),
    include_str!("../../../migrations/0004_verification_dispatch.sql"),
    include_str!("../../../migrations/0005_maintenance.sql"),
];

fn inspect(path: &Path) -> Connection {
    let connection = Connection::open(path).unwrap();
    connection
        .pragma_update(None, "foreign_keys", true)
        .unwrap();
    connection
        .pragma_update(None, "recursive_triggers", true)
        .unwrap();
    connection
}

/// Build an actual v5 database rather than disabling v6 checks on a current
/// database. Policy/contract bytes use the production canonical encoders.
fn legacy_database(path: &Path, understated_delta: bool) {
    let mut connection = inspect(path);
    connection
        .pragma_update(None, "journal_mode", "WAL")
        .unwrap();
    connection
        .pragma_update(None, "synchronous", "FULL")
        .unwrap();
    let tx = connection.transaction().unwrap();
    for (index, migration) in LEGACY_MIGRATIONS.iter().enumerate() {
        tx.execute_batch(migration).unwrap();
        tx.execute(
            "INSERT INTO schema_migrations VALUES(?1,?2)",
            params![
                index as i64 + 1,
                digest_bytes(migration.as_bytes()).unwrap().as_str()
            ],
        )
        .unwrap();
        tx.pragma_update(None, "user_version", index as i64 + 1)
            .unwrap();
    }
    let policy = synthetic::policy();
    let policy_bytes = serde_json::to_vec(&policy).unwrap();
    let policy_digest = digest_bytes(&policy_bytes).unwrap();
    let contract = synthetic::contract().unwrap();
    tx.execute("INSERT INTO projects VALUES('demo-project')", [])
        .unwrap();
    tx.execute(
        "INSERT INTO policies VALUES(?1,'demo-project',1,?2)",
        params![
            policy_digest.as_str(),
            String::from_utf8(policy_bytes).unwrap()
        ],
    )
    .unwrap();
    tx.execute(
        "INSERT INTO project_policy_heads VALUES('demo-project',?1)",
        [policy_digest.as_str()],
    )
    .unwrap();
    tx.execute(
        "INSERT INTO contracts VALUES(?1,?2,?3,?4)",
        params![
            contract.digest().as_str(),
            contract.id().as_str(),
            contract.version() as i64,
            String::from_utf8(contract_bytes(&contract).unwrap()).unwrap()
        ],
    )
    .unwrap();
    for requirement in contract.requirements() {
        tx.execute(
            "INSERT INTO requirements VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![
                contract.digest().as_str(),
                requirement.criterion_id().as_str(),
                requirement.checker().verifier_id().as_str(),
                requirement.checker().version(),
                requirement.checker().digest().as_str(),
                expected_json(requirement.expected()).unwrap(),
                coverage_json(requirement.coverage()).unwrap()
            ],
        )
        .unwrap();
    }
    tx.execute(
        "INSERT INTO tasks VALUES('demo-project','demo-task',1,?1,'legacy ledger','active')",
        [contract.digest().as_str()],
    )
    .unwrap();
    tx.execute(
        "INSERT INTO runs(run_id,project_id,task_id,task_version,contract_digest,policy_digest,state,token_limit) \
         VALUES('legacy-run','demo-project','demo-task',1,?1,?2,'ready',1000)",
        params![contract.digest().as_str(), policy_digest.as_str()],
    ).unwrap();
    tx.execute(
        "UPDATE runs SET state='running',revision=1,fence=2 WHERE run_id='legacy-run'",
        [],
    )
    .unwrap();
    tx.execute("INSERT INTO step_executions VALUES('legacy-run:implementation','legacy-run','implementation','running')", []).unwrap();
    tx.execute("INSERT INTO attempts(attempt_id,run_id,step_id,engine_id,state,fence) VALUES('legacy-attempt','legacy-run','legacy-run:implementation','synthetic','running',2)", []).unwrap();
    tx.execute(
        "INSERT INTO attempt_authorizations VALUES('legacy-attempt',?1,'local-owner','synthetic')",
        [policy_digest.as_str()],
    )
    .unwrap();
    tx.execute("INSERT INTO budget_reservations(reservation_id,run_id,step_id,attempt_id,reserved_tokens,state) VALUES('legacy-attempt','legacy-run','legacy-run:implementation','legacy-attempt',100,'held')", []).unwrap();
    tx.execute("INSERT INTO dispatch_claims VALUES('legacy-attempt','synthetic','fixture','fixture','fixture','builder',?1)", [policy_digest.as_str()]).unwrap();
    tx.execute("INSERT INTO usage_sessions VALUES('synthetic','fixture','demo-project','session',0,'cumulative','legacy-attempt',0,0)", []).unwrap();
    let delta = if understated_delta { 0 } else { 10 };
    tx.execute("INSERT INTO usage_events VALUES('synthetic','fixture','demo-project','session',0,'legacy-event','legacy-attempt',10,5,?1,5)", [delta]).unwrap();
    tx.execute(
        "UPDATE usage_sessions SET input_baseline=10,output_baseline=5",
        [],
    )
    .unwrap();
    tx.execute(
        "UPDATE budget_reservations SET observed_tokens=?1",
        [delta + 5],
    )
    .unwrap();
    tx.commit().unwrap();
}

type LedgerState = (i64, Option<i64>, Option<i64>, Option<i64>, i64, i64);

fn ledger_state(connection: &Connection) -> LedgerState {
    connection
        .query_row(
            "SELECT (SELECT count(*) FROM usage_events), input_baseline, output_baseline,
         (SELECT observed_tokens FROM budget_reservations),
         (SELECT known_tokens FROM attempt_usage_totals),
         (SELECT incomplete_events FROM attempt_usage_totals) FROM usage_sessions",
            [],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )
        .unwrap()
}

fn history(connection: &Connection) -> Vec<(i64, String)> {
    connection
        .prepare("SELECT version,digest FROM schema_migrations ORDER BY version")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap()
}

#[tokio::test]
async fn native_migrator_preserves_valid_v5_usage_and_migration_digests() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("v5.sqlite3");
    legacy_database(&path, false);
    let inspection = inspect(&path);
    let before = ledger_state(&inspection);
    let old_history = history(&inspection);
    let store = SqliteStore::open(&path).unwrap();
    assert_eq!(ledger_state(&inspection), before);
    let new_history = history(&inspection);
    assert_eq!(new_history.len(), 9);
    assert_eq!(
        new_history[8],
        (
            9,
            digest_bytes(include_bytes!(
                "../../../migrations/0009_trusted_plan_registry.sql"
            ))
            .unwrap()
            .to_string()
        )
    );
    assert_eq!(
        new_history[7],
        (
            8,
            digest_bytes(include_bytes!(
                "../../../migrations/0008_native_lifecycle_guards.sql"
            ))
            .unwrap()
            .to_string()
        )
    );
    assert_eq!(
        new_history[6],
        (
            7,
            digest_bytes(include_bytes!(
                "../../../migrations/0007_native_journal.sql"
            ))
            .unwrap()
            .to_string()
        )
    );
    assert_eq!(&new_history[..5], old_history.as_slice());
    assert_eq!(
        new_history[5],
        (
            6,
            digest_bytes(include_bytes!(
                "../../../migrations/0006_accounting_invariants.sql"
            ))
            .unwrap()
            .to_string()
        )
    );
    let version: i64 = inspection
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(version, 9);
    let run = synthetic::scope("legacy-run", "legacy-attempt").unwrap();
    assert_eq!(
        store.load_run(run.run_id()).await.unwrap().charged_tokens,
        100
    );
    assert_eq!(
        store.load_contract(run.run_id()).await.unwrap(),
        synthetic::contract().unwrap()
    );
    let integrity: String = inspection
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");
    let foreign_keys: i64 = inspection
        .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(foreign_keys, 0);
}

#[test]
fn native_migrator_refuses_undercharged_history_without_partial_schema_changes() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("invalid-v5.sqlite3");
    legacy_database(&path, true);
    let inspection = inspect(&path);
    let before = ledger_state(&inspection);
    let old_history = history(&inspection);
    assert!(SqliteStore::open(&path).is_err());
    assert_eq!(ledger_state(&inspection), before);
    assert_eq!(history(&inspection), old_history);
    let version: i64 = inspection
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(version, 5);
    let partial_schema: i64 = inspection.query_row("SELECT count(*) FROM sqlite_master WHERE name IN ('usage_arithmetic','usage_input_high_water','usage_apply_projections')", [], |r| r.get(0)).unwrap();
    assert_eq!(partial_schema, 0);
}

#[tokio::test]
async fn native_accounting_keeps_nulls_replay_and_overflow_atomic_after_upgrade() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("usage.sqlite3");
    legacy_database(&path, false);
    let store = SqliteStore::open(&path).unwrap();
    let inspection = inspect(&path);
    let execution = synthetic::scope("legacy-run", "legacy-attempt").unwrap();
    let lease = store.load_attempt_lease(&execution).await.unwrap();
    let ledger: &dyn AccountingStore = &store;
    let scope = AccountingScope {
        engine_id: EngineId::new("synthetic").unwrap(),
        auth_profile: "fixture".into(),
        project_id: execution.project_id().clone(),
    };
    ledger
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
    let original = UsageSample {
        event_key: "legacy-event".into(),
        session_id: "session".into(),
        epoch: 0,
        mode: UsageMode::SessionCumulative,
        input_tokens: Some(10),
        output_tokens: Some(5),
    };
    let duplicate = ledger
        .record_usage(&lease, scope.clone(), original.clone())
        .await
        .unwrap();
    assert!(duplicate.duplicate);
    assert_eq!(
        (duplicate.input_tokens, duplicate.output_tokens),
        (Some(0), Some(0))
    );
    let partial = UsageSample {
        event_key: "partial".into(),
        input_tokens: Some(12),
        output_tokens: None,
        ..original.clone()
    };
    let delta = ledger
        .record_usage(&lease, scope.clone(), partial.clone())
        .await
        .unwrap();
    assert_eq!((delta.input_tokens, delta.output_tokens), (Some(2), None));
    assert_eq!(
        ledger_state(&inspection),
        (2, Some(12), Some(5), Some(17), 17, 1)
    );
    assert!(
        ledger
            .record_usage(&lease, scope.clone(), partial)
            .await
            .unwrap()
            .duplicate
    );
    let next = UsageSample {
        event_key: "next".into(),
        input_tokens: Some(14),
        output_tokens: Some(8),
        ..original.clone()
    };
    let delta = ledger
        .record_usage(&lease, scope.clone(), next)
        .await
        .unwrap();
    assert_eq!(
        (delta.input_tokens, delta.output_tokens),
        (Some(2), Some(3))
    );
    let before = ledger_state(&inspection);
    assert_eq!(before, (3, Some(14), Some(8), Some(22), 22, 1));
    let overflow = UsageSample {
        event_key: "overflow".into(),
        input_tokens: Some(i64::MAX as u64),
        output_tokens: Some(8),
        ..original
    };
    assert!(ledger.record_usage(&lease, scope, overflow).await.is_err());
    assert_eq!(ledger_state(&inspection), before);
    assert!(inspection.execute("INSERT INTO usage_events VALUES('synthetic','fixture','demo-project','session',0,'forged','legacy-attempt',15,8,1,NULL)",[]).is_err());
    assert_eq!(ledger_state(&inspection), before);
    drop(store);
    let reopened = SqliteStore::open(&path).unwrap();
    assert_eq!(ledger_state(&inspection), before);
    assert_eq!(
        reopened
            .load_run(execution.run_id())
            .await
            .unwrap()
            .charged_tokens,
        100
    );
}
