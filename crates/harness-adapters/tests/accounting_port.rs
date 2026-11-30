use harness_adapters::{sqlite::SqliteStore, synthetic};
use harness_application::accounting::{AccountingScope, AccountingStore, UsageMode, UsageSample};
use harness_application::authorization::{
    AuthenticatedPrincipal, Authorizer, ExecutionBoundary, PolicyRepository,
};
use harness_application::execution::SessionScope;
use harness_application::persistence::{
    BuilderLifecycleStore, BuilderStore, RunDetailReader, RunRegistrationStore,
};
use harness_domain::{policy::Role, EngineId, PrincipalId};
use rusqlite::Connection;

#[tokio::test]
async fn accounting_port_rolls_back_whole_sample_and_replays_after_reopen() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("state.sqlite3");
    let store = SqliteStore::open(&path).unwrap();
    store.install_policy(synthetic::policy()).await.unwrap();
    let principal = AuthenticatedPrincipal::local_owner(PrincipalId::new("local-owner").unwrap());
    let execution = synthetic::scope("ledger-run", "ledger-attempt").unwrap();
    let view = store
        .create_run(
            &principal,
            synthetic::registration(&execution, synthetic::contract().unwrap()),
        )
        .await
        .unwrap();
    let grant = Authorizer::new(&store)
        .authorize_attempt(
            &principal,
            execution.clone(),
            EngineId::new("synthetic").unwrap(),
            100,
            ExecutionBoundary::Synthetic,
        )
        .await
        .unwrap();
    let lease = store
        .begin_attempt(grant, view.revision, view.fence)
        .await
        .unwrap();
    store
        .claim_dispatch(
            &lease,
            &SessionScope {
                engine_id: EngineId::new("synthetic").unwrap(),
                engine_version: "fixture".into(),
                auth_profile: "fixture".into(),
                project_id: execution.project_id().clone(),
                workspace_id: "fixture".into(),
                role: Role::Builder,
                policy_digest: store
                    .current_policy(execution.project_id())
                    .await
                    .unwrap()
                    .digest,
            },
        )
        .await
        .unwrap();
    let scope = AccountingScope {
        engine_id: EngineId::new("synthetic").unwrap(),
        auth_profile: "fixture".into(),
        project_id: execution.project_id().clone(),
    };
    let ledger: &dyn AccountingStore = &store;
    ledger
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
        event_key: "event-a".into(),
        session_id: "session".into(),
        epoch: 0,
        mode: UsageMode::SessionCumulative,
        input_tokens: Some(10),
        output_tokens: Some(5),
    };
    let inspection = Connection::open(&path).unwrap();
    inspection
        .execute_batch(
            "CREATE TRIGGER fail_usage_journal BEFORE INSERT ON events \
         WHEN NEW.event_type='usage_observed' \
         BEGIN SELECT RAISE(ABORT,'injected journal failure'); END;",
        )
        .unwrap();
    assert!(ledger
        .record_usage(&lease, scope.clone(), sample.clone())
        .await
        .is_err());
    let after_failure: (i64, i64, i64, Option<i64>) = inspection
        .query_row(
            "SELECT (SELECT count(*) FROM usage_events), input_baseline, output_baseline, \
             (SELECT observed_tokens FROM budget_reservations WHERE attempt_id='ledger-attempt') \
             FROM usage_sessions",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    assert_eq!(after_failure, (0, 0, 0, None));
    inspection
        .execute_batch("DROP TRIGGER fail_usage_journal")
        .unwrap();
    let first = ledger
        .record_usage(&lease, scope.clone(), sample.clone())
        .await
        .unwrap();
    assert_eq!(
        (first.input_tokens, first.output_tokens),
        (Some(10), Some(5))
    );
    assert!(!first.duplicate);
    drop(store);

    let reopened = SqliteStore::open(&path).unwrap();
    let lease = reopened.load_attempt_lease(&execution).await.unwrap();
    let ledger: &dyn AccountingStore = &reopened;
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
    let replay = ledger
        .record_usage(&lease, scope.clone(), sample.clone())
        .await
        .unwrap();
    assert!(replay.duplicate);
    assert_eq!(
        (replay.input_tokens, replay.output_tokens),
        (Some(0), Some(0))
    );
    let changed_replay = UsageSample {
        input_tokens: Some(11),
        ..sample.clone()
    };
    assert!(ledger
        .record_usage(&lease, scope.clone(), changed_replay)
        .await
        .is_err());
    let next = UsageSample {
        event_key: "event-b".into(),
        input_tokens: Some(17),
        output_tokens: Some(8),
        ..sample
    };
    let delta = ledger.record_usage(&lease, scope, next).await.unwrap();
    assert_eq!(
        (delta.input_tokens, delta.output_tokens),
        (Some(7), Some(3))
    );
    let persisted: (i64, i64, i64, i64) = inspection
        .query_row(
            "SELECT (SELECT count(*) FROM usage_events), input_baseline, output_baseline, \
             (SELECT observed_tokens FROM budget_reservations WHERE attempt_id='ledger-attempt') \
             FROM usage_sessions",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    assert_eq!(persisted, (2, 17, 8, 25));
}
