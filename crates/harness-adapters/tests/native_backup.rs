use harness_adapters::{sqlite::SqliteStore, synthetic};
use harness_application::authorization::AuthenticatedPrincipal;
use harness_application::persistence::{RunReader, RunRegistrationStore};
use harness_domain::PrincipalId;
use rusqlite::Connection;

#[tokio::test]
async fn online_backup_includes_committed_wal_and_excludes_uncommitted_writer() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.db");
    let target = directory.path().join("restore.db");
    let store = SqliteStore::open(&source).unwrap();
    store.install_policy(synthetic::policy()).await.unwrap();
    let principal = AuthenticatedPrincipal::local_owner(PrincipalId::new("local-owner").unwrap());
    let scope = synthetic::scope("backup-run", "backup-attempt").unwrap();
    let before = store
        .create_run(
            &principal,
            synthetic::registration(&scope, synthetic::contract().unwrap()),
        )
        .await
        .unwrap();
    let mut writer = Connection::open(&source).unwrap();
    writer.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
    writer
        .execute("INSERT INTO projects VALUES('committed-wal')", [])
        .unwrap();
    let uncommitted = writer.transaction().unwrap();
    uncommitted
        .execute("INSERT INTO projects VALUES('pending-writer')", [])
        .unwrap();
    assert!(
        std::fs::metadata(source.with_extension("db-wal"))
            .unwrap()
            .len()
            > 0
    );
    let result = store.backup_to(target.clone()).await.unwrap();
    assert_eq!(result, target);
    let restore = SqliteStore::open(&target).unwrap();
    let after = restore.load_run(scope.run_id()).await.unwrap();
    assert_eq!(after.scope, before.scope);
    assert_eq!(after.event_count, before.event_count);
    assert_eq!(after.charged_tokens, before.charged_tokens);
    let inspect = Connection::open(&target).unwrap();
    let projects: Vec<String> = inspect
        .prepare("SELECT project_id FROM projects ORDER BY project_id")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert!(projects.contains(&"committed-wal".to_string()));
    assert!(!projects.contains(&"pending-writer".to_string()));
    assert_eq!(
        inspect
            .query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
    assert_eq!(
        inspect
            .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r
                .get::<_, i64>(
                0
            ))
            .unwrap(),
        0
    );
    uncommitted.rollback().unwrap();
    assert!(
        store.backup_to(target).await.is_err(),
        "backup must never overwrite existing user state"
    );
}

#[tokio::test]
async fn corrupted_backup_is_rejected_without_reinitializing_source() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.db");
    let corrupt = directory.path().join("corrupt.db");
    let store = SqliteStore::open(&source).unwrap();
    store.install_policy(synthetic::policy()).await.unwrap();
    store.backup_to(corrupt.clone()).await.unwrap();
    std::fs::write(&corrupt, b"deliberately truncated sqlite backup").unwrap();
    assert!(SqliteStore::open(&corrupt).is_err());
    assert_eq!(
        std::fs::read(&corrupt).unwrap(),
        b"deliberately truncated sqlite backup"
    );
    assert!(SqliteStore::open(&source).is_ok());
}

#[tokio::test]
async fn explicit_backup_of_old_schema_does_not_migrate_source_or_copy() {
    use harness_adapters::records::digest_bytes;
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("v7.db");
    let target = directory.path().join("copy.db");
    {
        let connection = Connection::open(&source).unwrap();
        connection
            .pragma_update(None, "journal_mode", "WAL")
            .unwrap();
        for (index, sql) in [
            include_str!("../../../migrations/0001_foundation.sql"),
            include_str!("../../../migrations/0002_correctness.sql"),
            include_str!("../../../migrations/0003_rejection_guard.sql"),
            include_str!("../../../migrations/0004_verification_dispatch.sql"),
            include_str!("../../../migrations/0005_maintenance.sql"),
            include_str!("../../../migrations/0006_accounting_invariants.sql"),
            include_str!("../../../migrations/0007_native_journal.sql"),
        ]
        .iter()
        .enumerate()
        {
            let version = index as i64 + 1;
            connection.execute_batch(sql).unwrap();
            connection
                .execute(
                    "INSERT INTO schema_migrations(version,digest) VALUES(?1,?2)",
                    rusqlite::params![version, digest_bytes(sql.as_bytes()).unwrap().as_str()],
                )
                .unwrap();
            connection
                .pragma_update(None, "user_version", version)
                .unwrap();
        }
    }
    let before = std::fs::read(&source).unwrap();
    SqliteStore::backup_existing(source.clone(), target.clone())
        .await
        .unwrap();
    assert_eq!(std::fs::read(&source).unwrap(), before);
    let connection =
        Connection::open_with_flags(&target, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    assert_eq!(
        connection
            .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        7
    );
    drop(connection);
    let copy_before = std::fs::read(&target).unwrap();
    assert!(SqliteStore::backup_existing(source.clone(), target.clone())
        .await
        .is_err());
    assert_eq!(std::fs::read(&source).unwrap(), before);
    assert_eq!(std::fs::read(&target).unwrap(), copy_before);
    let missing = directory.path().join("missing.db");
    let absent = directory.path().join("absent.db");
    assert!(
        SqliteStore::backup_existing(missing.clone(), absent.clone())
            .await
            .is_err()
    );
    assert!(!missing.exists() && !absent.exists());
}
