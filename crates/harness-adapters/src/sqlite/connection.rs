//! File connection setup, bounded WAL startup retry and SQLite error mapping.
use super::{invalid, StoreError};
use rusqlite::{Connection, OpenFlags};
use std::path::Path;
use std::time::Duration;

pub(super) fn connect(path: &Path) -> Result<Connection, StoreError> {
    configure_writer(|| Connection::open(path))
}

pub(super) fn connect_existing(path: &Path) -> Result<Connection, StoreError> {
    configure_writer(|| Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE))
}

/// Query handles never create a database, change journal mode or migrate.
pub(super) fn connect_read_only(path: &Path) -> Result<Connection, StoreError> {
    let connection =
        Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(db)?;
    connection
        .busy_timeout(Duration::from_secs(3))
        .map_err(db)?;
    connection
        .pragma_update(None, "query_only", true)
        .map_err(db)?;
    Ok(connection)
}

fn configure_writer(
    mut open: impl FnMut() -> rusqlite::Result<Connection>,
) -> Result<Connection, StoreError> {
    // Only connection setup is retried. Drop each unsuccessful handle before
    // the next attempt so a failed DELETE -> WAL lock upgrade cannot retain a
    // competing read lock. No migration or business transaction is replayed.
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    let mut delay = Duration::from_millis(5);
    loop {
        let result = (|| -> rusqlite::Result<Option<Connection>> {
            let connection = open()?;
            connection.busy_timeout(Duration::from_millis(50))?;
            connection.pragma_update(None, "foreign_keys", true)?;
            connection.pragma_update(None, "recursive_triggers", true)?;
            let mode: String =
                connection.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
            let mode = if mode == "wal" {
                mode
            } else {
                // The returned mode, not merely successful statement execution,
                // establishes whether SQLite actually switched to WAL.
                connection.query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))?
            };
            if mode != "wal" {
                return Ok(None);
            }
            connection.pragma_update(None, "synchronous", "FULL")?;
            connection.busy_timeout(Duration::from_secs(3))?;
            Ok(Some(connection))
        })();
        match result {
            Ok(Some(connection)) => {
                let fk: i64 = connection
                    .pragma_query_value(None, "foreign_keys", |row| row.get(0))
                    .map_err(db)?;
                if fk != 1 {
                    return Err(invalid("foreign key enforcement unavailable"));
                }
                return Ok(connection);
            }
            Ok(None) if std::time::Instant::now() < deadline => {}
            Ok(None) => return Err(invalid("SQLite WAL is required on a local filesystem")),
            Err(rusqlite::Error::SqliteFailure(code, _))
                if matches!(
                    code.code,
                    rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked
                ) && std::time::Instant::now() < deadline => {}
            Err(error) => return Err(db(error)),
        }
        std::thread::sleep(
            delay.min(deadline.saturating_duration_since(std::time::Instant::now())),
        );
        delay = (delay * 2).min(Duration::from_millis(50));
    }
}
pub(super) fn db(error: rusqlite::Error) -> StoreError {
    if let rusqlite::Error::SqliteFailure(code, message) = &error {
        if code.code == rusqlite::ErrorCode::ConstraintViolation {
            if message
                .as_deref()
                .is_some_and(|s| s.contains("budget exceeded"))
            {
                return StoreError::BudgetExceeded;
            }
            return StoreError::Conflict;
        }
    }
    StoreError::Unavailable(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writer_configuration_does_not_retry_non_lock_error() {
        let mut attempts = 0;
        let result = configure_writer(|| {
            attempts += 1;
            Err(rusqlite::Error::InvalidQuery)
        });
        assert!(matches!(result, Err(StoreError::Unavailable(_))));
        assert_eq!(attempts, 1);
    }

    #[test]
    fn writer_configuration_reopens_after_wal_lock_contention() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("wal-transition.db");
        let blocker = Connection::open(&path).unwrap();
        blocker
            .execute_batch("CREATE TABLE probe(value INTEGER); INSERT INTO probe VALUES(1);")
            .unwrap();
        blocker.execute("BEGIN", []).unwrap();
        let value: i64 = blocker
            .query_row("SELECT value FROM probe", [], |row| row.get(0))
            .unwrap();
        assert_eq!(value, 1);
        let mut attempts = 0;
        // Hold a rollback-journal read lock for the first WAL transition.
        // Release it only when setup opens a fresh connection for a retry.
        let writer = configure_writer(|| {
            attempts += 1;
            if attempts == 2 {
                blocker.execute("COMMIT", [])?;
            }
            Connection::open(&path)
        })
        .unwrap();
        assert!(attempts >= 2);
        assert_eq!(
            writer
                .pragma_query_value(None, "journal_mode", |row| row.get::<_, String>(0))
                .unwrap(),
            "wal"
        );
        assert_eq!(
            writer
                .pragma_query_value(None, "synchronous", |row| row.get::<_, i64>(0))
                .unwrap(),
            2
        );
        assert_eq!(
            writer
                .query_row("SELECT value FROM probe", [], |row| row.get::<_, i64>(0))
                .unwrap(),
            1
        );
    }
}
