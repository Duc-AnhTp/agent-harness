//! SQLite's online backup copies a consistent committed snapshot including WAL.
use super::*;
use std::path::PathBuf;

impl SqliteStore {
    /// Administrative local-owner operation. Destination must not exist; never
    /// overwrite user state. Validate history, integrity and foreign keys before
    /// returning the backup path. A failed backup remains an explicit error.
    pub async fn backup_to(&self, destination: PathBuf) -> Result<PathBuf, StoreError> {
        self.perform(move |source| backup_snapshot(source, destination))
            .await
    }

    /// Copy a known, existing schema without upgrading or opening a writer on
    /// the source. Explicit migration remains a separate command. WAL sidecars
    /// may be maintained by SQLite; no business or schema mutation is allowed.
    pub async fn backup_existing(
        database: PathBuf,
        destination: PathBuf,
    ) -> Result<PathBuf, StoreError> {
        tokio::task::spawn_blocking(move || {
            if !database.is_file() {
                return Err(invalid("backup source database does not exist"));
            }
            let mut source = connect_read_only(&database)?;
            let snapshot = source
                .transaction_with_behavior(TransactionBehavior::Deferred)
                .map_err(db)?;
            if validate_schema_history(&snapshot)? == 0 {
                return Err(invalid("cannot back up an uninitialized database"));
            }
            validate_foreign_keys(&snapshot)?;
            // Hold this read snapshot across the online backup. No source
            // writer reservation or transaction upgrade is needed.
            backup_snapshot(&snapshot, destination)
        })
        .await
        .map_err(|error| StoreError::Unavailable(format!("backup worker failed: {error}")))?
    }
}

fn backup_snapshot(source: &Connection, destination: PathBuf) -> Result<PathBuf, StoreError> {
    let reserved = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&destination)
        .map_err(invalid)?;
    drop(reserved);
    let result = (|| {
        let mut target = Connection::open(&destination).map_err(db)?;
        {
            let backup = rusqlite::backup::Backup::new(source, &mut target).map_err(db)?;
            backup
                .run_to_completion(64, Duration::from_millis(5), None)
                .map_err(db)?;
        }
        if validate_schema_history(&target)? == 0 {
            return Err(invalid("cannot back up an uninitialized database"));
        }
        validate_foreign_keys(&target)?;
        let integrity: String = target
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .map_err(db)?;
        if integrity != "ok" {
            return Err(invalid("backup integrity check failed"));
        }
        target.close().map_err(|(_, e)| db(e))?;
        // Windows FlushFileBuffers requires a writable file handle.
        std::fs::OpenOptions::new()
            .write(true)
            .open(&destination)
            .map_err(invalid)?
            .sync_all()
            .map_err(invalid)?;
        Ok(destination.clone())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&destination);
    }
    result
}
