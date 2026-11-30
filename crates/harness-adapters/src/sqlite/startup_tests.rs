use super::*;
use std::sync::{mpsc, Barrier};

fn seed_schema(path: &Path, version: usize) {
    let mut connection = connect(path).unwrap();
    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    for (index, schema) in MIGRATIONS.iter().take(version).enumerate() {
        let migration_version = index as i64 + 1;
        tx.execute_batch(schema).unwrap();
        tx.execute(
            "INSERT INTO schema_migrations(version,digest) VALUES(?1,?2)",
            params![
                migration_version,
                digest_bytes(schema.as_bytes()).unwrap().as_str()
            ],
        )
        .unwrap();
        tx.pragma_update(None, "user_version", migration_version)
            .unwrap();
    }
    tx.commit().unwrap();
}

#[test]
fn current_schema_opens_committed_snapshot_while_another_writer_is_uncommitted() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("current.sqlite3");
    drop(SqliteStore::open(&path).unwrap());
    let mut writer = connect(&path).unwrap();
    let pending = writer
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    pending
        .execute("INSERT INTO projects VALUES('not_committed')", [])
        .unwrap();
    pending
        .execute(
            "UPDATE schema_migrations SET digest=?1 WHERE version=1",
            ["0".repeat(64)],
        )
        .unwrap();

    let (result_tx, result_rx) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        let result = SqliteStore::open(&path).and_then(|store| {
            let connection = store.connection.lock().unwrap();
            let count: i64 = connection
                .query_row("SELECT count(*) FROM projects", [], |row| row.get(0))
                .map_err(db)?;
            let mode: String = connection
                .pragma_query_value(None, "journal_mode", |row| row.get(0))
                .map_err(db)?;
            let synchronous: i64 = connection
                .pragma_query_value(None, "synchronous", |row| row.get(0))
                .map_err(db)?;
            Ok((count, mode, synchronous))
        });
        result_tx.send(result).unwrap();
    });
    // Keep the writer open until the reader has reported. An unconditional
    // IMMEDIATE startup cannot succeed here; it exhausts SQLite's busy timeout.
    let result = result_rx.recv_timeout(Duration::from_secs(10));
    pending.rollback().unwrap();
    reader.join().unwrap();
    let (count, mode, synchronous) = result.unwrap().unwrap();
    assert_eq!(
        count, 0,
        "reader must not observe uncommitted business rows"
    );
    assert_eq!(mode, "wal");
    assert_eq!(synchronous, 2, "FULL durability must remain configured");
}

#[test]
fn concurrent_starters_apply_each_migration_once() {
    for previous_version in [0, MIGRATIONS.len() - 1] {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("concurrent.sqlite3");
        seed_schema(&path, previous_version);
        let ready = Arc::new(Barrier::new(3));
        let workers: Vec<_> = (0..2)
            .map(|_| {
                let path = path.clone();
                let ready = ready.clone();
                std::thread::spawn(move || {
                    ready.wait();
                    SqliteStore::open(path)
                })
            })
            .collect();
        ready.wait();
        for worker in workers {
            drop(worker.join().unwrap().unwrap());
        }
        let connection = connect(&path).unwrap();
        assert_eq!(
            validate_schema_history(&connection).unwrap(),
            MIGRATIONS.len()
        );
        let entries: i64 = connection
            .query_row("SELECT count(*) FROM schema_migrations", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(entries as usize, MIGRATIONS.len());
        validate_foreign_keys(&connection).unwrap();
    }
}

#[test]
fn migration_reloads_history_when_another_starter_already_upgraded() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("upgraded.sqlite3");
    seed_schema(&path, MIGRATIONS.len() - 1);
    let mut first = connect(&path).unwrap();
    let snapshot = first
        .transaction_with_behavior(TransactionBehavior::Deferred)
        .unwrap();
    assert_eq!(
        validate_schema_history(&snapshot).unwrap(),
        MIGRATIONS.len() - 1
    );
    snapshot.commit().unwrap();

    // A different starter upgrades after the first read transaction ended.
    drop(SqliteStore::open(&path).unwrap());
    migrate_schema(&mut first).unwrap();
    assert_eq!(validate_schema_history(&first).unwrap(), MIGRATIONS.len());
}

#[test]
fn migration_revalidates_history_after_releasing_the_read_snapshot() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("changed.sqlite3");
    seed_schema(&path, MIGRATIONS.len() - 1);
    let mut first = connect(&path).unwrap();
    let snapshot = first
        .transaction_with_behavior(TransactionBehavior::Deferred)
        .unwrap();
    assert_eq!(
        validate_schema_history(&snapshot).unwrap(),
        MIGRATIONS.len() - 1
    );
    snapshot.commit().unwrap();
    let other = connect(&path).unwrap();
    other
        .execute(
            "UPDATE schema_migrations SET digest=?1 WHERE version=1",
            ["0".repeat(64)],
        )
        .unwrap();
    assert!(matches!(
        migrate_schema(&mut first),
        Err(StoreError::Invalid(message)) if message.contains("digest differs")
    ));
    let version: i64 = first
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version as usize, MIGRATIONS.len() - 1);
}

#[test]
fn current_schema_still_rejects_bad_digest_or_missing_history() {
    for missing_history in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("invalid.sqlite3");
        drop(SqliteStore::open(&path).unwrap());
        let connection = connect(&path).unwrap();
        if missing_history {
            connection
                .execute("DELETE FROM schema_migrations WHERE version=1", [])
                .unwrap();
        } else {
            connection
                .execute(
                    "UPDATE schema_migrations SET digest=?1 WHERE version=1",
                    ["0".repeat(64)],
                )
                .unwrap();
        }
        assert!(matches!(
            SqliteStore::open(&path),
            Err(StoreError::Invalid(_))
        ));
    }
}

#[test]
fn current_schema_still_rejects_foreign_key_corruption() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("foreign_key.sqlite3");
    drop(SqliteStore::open(&path).unwrap());
    let connection = Connection::open(&path).unwrap();
    connection
        .pragma_update(None, "foreign_keys", false)
        .unwrap();
    connection
        .execute(
            "INSERT INTO policies(policy_digest,project_id,revision,document_json) \
             VALUES(?1,'missing-project',1,'{}')",
            ["f".repeat(64)],
        )
        .unwrap();
    assert!(matches!(
        SqliteStore::open(&path),
        Err(StoreError::Invalid(message)) if message.contains("foreign key check failed")
    ));
}

#[test]
fn unversioned_and_unsupported_databases_remain_closed() {
    let directory = tempfile::tempdir().unwrap();
    let legacy = directory.path().join("legacy.sqlite3");
    let connection = Connection::open(&legacy).unwrap();
    connection
        .execute_batch("CREATE TABLE legacy_state(value TEXT)")
        .unwrap();
    assert!(matches!(
        SqliteStore::open(&legacy),
        Err(StoreError::Invalid(message)) if message.contains("unversioned database")
    ));

    let future = directory.path().join("future.sqlite3");
    drop(SqliteStore::open(&future).unwrap());
    let connection = Connection::open(&future).unwrap();
    connection
        .pragma_update(None, "user_version", MIGRATIONS.len() as i64 + 1)
        .unwrap();
    assert!(matches!(
        SqliteStore::open(&future),
        Err(StoreError::Invalid(message)) if message.contains("unsupported schema version")
    ));
}

#[test]
fn completely_new_database_concurrent_creators_keep_one_valid_history() {
    for _ in 0..12 {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("never-created.db");
        assert!(!path.exists());
        let barrier = Arc::new(Barrier::new(5));
        let workers: Vec<_> = (0..4)
            .map(|_| {
                let path = path.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    SqliteStore::open(path)
                })
            })
            .collect();
        barrier.wait();
        for worker in workers {
            drop(worker.join().unwrap().unwrap());
        }
        let c = connect(&path).unwrap();
        assert_eq!(validate_schema_history(&c).unwrap(), MIGRATIONS.len());
        validate_foreign_keys(&c).unwrap();
        assert_eq!(
            c.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
                .unwrap(),
            "ok"
        );
        assert_eq!(
            c.pragma_query_value(None, "journal_mode", |r| r.get::<_, String>(0))
                .unwrap(),
            "wal"
        );
        assert_eq!(
            c.pragma_query_value(None, "synchronous", |r| r.get::<_, i64>(0))
                .unwrap(),
            2
        );
    }
}

const FRESH_PROCESS_DIRECTORY: &str = "HARNESS_FRESH_DB_PROCESS_DIRECTORY";
const FRESH_PROCESS_SLOT: &str = "HARNESS_FRESH_DB_PROCESS_SLOT";

fn wait_for_process_marker(path: &Path) {
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    while !path.is_file() {
        assert!(
            std::time::Instant::now() < deadline,
            "timed out waiting for subprocess marker: {}",
            path.display()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn startup_process_report(connection: &Connection) -> serde_json::Value {
    assert_eq!(
        validate_schema_history(connection).unwrap(),
        MIGRATIONS.len()
    );
    validate_foreign_keys(connection).unwrap();
    let history: Vec<(i64, String)> = connection
        .prepare("SELECT version,digest FROM schema_migrations ORDER BY version")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    let mode: String = connection
        .pragma_query_value(None, "journal_mode", |row| row.get(0))
        .unwrap();
    let synchronous: i64 = connection
        .pragma_query_value(None, "synchronous", |row| row.get(0))
        .unwrap();
    let foreign_keys: i64 = connection
        .pragma_query_value(None, "foreign_keys", |row| row.get(0))
        .unwrap();
    let integrity: String = connection
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version as usize, MIGRATIONS.len());
    assert_eq!(mode, "wal");
    assert_eq!(synchronous, 2);
    assert_eq!(foreign_keys, 1);
    assert_eq!(integrity, "ok");
    serde_json::json!({"history": history, "user_version": version,
        "journal_mode": mode, "synchronous": synchronous,
        "foreign_keys": foreign_keys, "integrity_check": integrity})
}

/// This helper runs in two independent executables, never two Rust threads.
/// Neither child touches SQLite before the parent releases the missing-DB gate.
#[test]
#[ignore = "subprocess helper; exercised by two_processes_initialize_a_missing_database"]
fn fresh_database_process_helper() {
    let directory = std::path::PathBuf::from(
        std::env::var_os(FRESH_PROCESS_DIRECTORY).expect("parent supplied startup directory"),
    );
    let slot = std::env::var(FRESH_PROCESS_SLOT).expect("parent supplied startup slot");
    assert!(matches!(slot.as_str(), "0" | "1"));
    let path = directory.join("missing.sqlite3");
    assert!(!path.exists(), "database must not be preseeded");
    let ready = directory.join(format!("ready-{slot}.tmp"));
    std::fs::write(&ready, std::process::id().to_string()).unwrap();
    std::fs::rename(ready, directory.join(format!("ready-{slot}"))).unwrap();
    wait_for_process_marker(&directory.join("start"));
    let store = SqliteStore::open(&path).expect("open missing database in independent process");
    let report = startup_process_report(&store.connection.lock().unwrap());
    let temporary = directory.join(format!("report-{slot}.tmp"));
    let published = directory.join(format!("report-{slot}.json"));
    std::fs::write(&temporary, serde_json::to_vec(&report).unwrap()).unwrap();
    std::fs::rename(temporary, published).unwrap();
    // Both stores remain alive until their independent reports are compared.
    wait_for_process_marker(&directory.join("finish"));
    drop(store);
}

struct StartupChildren(Vec<std::process::Child>);

impl Drop for StartupChildren {
    fn drop(&mut self) {
        for child in &mut self.0 {
            if !matches!(child.try_wait(), Ok(Some(_))) {
                let _ = child.kill();
            }
            let _ = child.wait();
        }
    }
}

fn wait_for_child_marker(path: &Path, child: &mut std::process::Child, log: &Path) {
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    while !path.is_file() {
        let status = child.try_wait().unwrap();
        assert!(
            status.is_none() && std::time::Instant::now() < deadline,
            "startup child failed or timed out before {}: {:?}\n{}",
            path.display(),
            status,
            std::fs::read_to_string(log).unwrap()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn two_processes_initialize_a_missing_database() {
    for round in 0..6 {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("missing.sqlite3");
        let mut children = StartupChildren(Vec::new());
        let mut child_ids = Vec::new();
        for slot in 0..2 {
            let output =
                std::fs::File::create(directory.path().join(format!("child-{slot}.log"))).unwrap();
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "sqlite::startup_tests::fresh_database_process_helper",
                    "--ignored",
                    "--nocapture",
                ])
                .env(FRESH_PROCESS_DIRECTORY, directory.path())
                .env(FRESH_PROCESS_SLOT, slot.to_string())
                .stdin(std::process::Stdio::null())
                .stdout(output.try_clone().unwrap())
                .stderr(output)
                .spawn()
                .unwrap();
            child_ids.push(child.id());
            children.0.push(child);
        }
        assert_ne!(child_ids[0], child_ids[1]);
        for (slot, child_id) in child_ids.iter().enumerate() {
            assert_ne!(*child_id, std::process::id());
            let ready = directory.path().join(format!("ready-{slot}"));
            wait_for_child_marker(
                &ready,
                &mut children.0[slot],
                &directory.path().join(format!("child-{slot}.log")),
            );
            assert_eq!(
                std::fs::read_to_string(ready).unwrap(),
                child_id.to_string()
            );
        }
        assert!(!path.exists(), "neither ready child may preseed SQLite");
        std::fs::write(directory.path().join("start"), b"start").unwrap();
        let mut reports = Vec::new();
        for (slot, child) in children.0.iter_mut().enumerate() {
            let report = directory.path().join(format!("report-{slot}.json"));
            wait_for_child_marker(
                &report,
                child,
                &directory.path().join(format!("child-{slot}.log")),
            );
            reports.push(
                serde_json::from_slice::<serde_json::Value>(&std::fs::read(report).unwrap())
                    .unwrap(),
            );
            assert!(child.try_wait().unwrap().is_none());
        }
        assert_eq!(
            reports[0], reports[1],
            "independent startup histories differ"
        );
        std::fs::write(directory.path().join("finish"), b"finish").unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        for (slot, child) in children.0.iter_mut().enumerate() {
            let status = loop {
                if let Some(status) = child.try_wait().unwrap() {
                    break status;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "startup child exit timed out"
                );
                std::thread::sleep(Duration::from_millis(5));
            };
            assert!(
                status.success(),
                "round {round}, child {slot}: {}",
                std::fs::read_to_string(directory.path().join(format!("child-{slot}.log")))
                    .unwrap()
            );
        }
        let reopened = SqliteStore::open(&path).unwrap();
        assert_eq!(
            startup_process_report(&reopened.connection.lock().unwrap()),
            reports[0]
        );
    }
}

#[test]
fn readonly_query_never_creates_or_upgrades_database() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("query.sqlite3");
    assert!(SqliteStore::open_read_only(&path).is_err());
    assert!(SqliteStore::migrate_existing(&path).is_err());
    assert!(!path.exists());
    seed_schema(&path, MIGRATIONS.len() - 1);
    let before = std::fs::read(&path).unwrap();
    assert!(matches!(
        SqliteStore::open_read_only(&path),
        Err(StoreError::Invalid(message)) if message.contains("explicit migration")
    ));
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let reader = connection::connect_read_only(&path).unwrap();
    assert_eq!(
        validate_schema_history(&reader).unwrap(),
        MIGRATIONS.len() - 1
    );
    drop(reader);
    SqliteStore::migrate_existing(&path).unwrap();
    assert!(SqliteStore::open_read_only(&path).is_ok());
}

#[tokio::test]
async fn readonly_connection_and_query_ports_cannot_write() {
    use harness_application::native_journal::NativeOperationReader;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("readonly.sqlite3");
    let store = SqliteStore::open(&path).unwrap();
    store
        .install_policy(crate::synthetic::policy())
        .await
        .unwrap();
    let scope = crate::synthetic::scope("readonly-run", "readonly-attempt").unwrap();
    let principal = AuthenticatedPrincipal::local_owner(PrincipalId::new("local-owner").unwrap());
    let initial = store
        .create_run(
            &principal,
            crate::synthetic::registration(&scope, crate::synthetic::contract().unwrap()),
        )
        .await
        .unwrap();
    drop(store);
    let before = std::fs::read(&path).unwrap();
    let query = SqliteStore::open_read_only(&path).unwrap();
    let view = query.load_run(scope.run_id()).await.unwrap();
    assert_eq!(view.revision, initial.revision);
    assert_eq!(view.charged_tokens, initial.charged_tokens);
    assert!(query.list_native(scope.run_id()).await.unwrap().is_empty());
    drop(query);
    let connection = connection::connect_read_only(&path).unwrap();
    connection.pragma_update(None, "query_only", false).unwrap();
    assert!(connection
        .execute("INSERT INTO projects VALUES('forbidden')", [])
        .is_err());
    drop(connection);
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn readonly_schema_validation_does_not_repair_corrupt_history() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("readonly-corrupt.sqlite3");
    drop(SqliteStore::open(&path).unwrap());
    let writer = connect(&path).unwrap();
    writer
        .execute(
            "UPDATE schema_migrations SET digest=?1 WHERE version=1",
            ["0".repeat(64)],
        )
        .unwrap();
    drop(writer);
    let before = std::fs::read(&path).unwrap();
    assert!(
        matches!(SqliteStore::open_read_only(&path), Err(StoreError::Invalid(message)) if message.contains("digest differs"))
    );
    assert_eq!(std::fs::read(&path).unwrap(), before);
}
