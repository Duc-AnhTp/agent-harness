//! File connection setup, bounded WAL startup retry and SQLite error mapping.
use super::{invalid, StoreError};
use rusqlite::{Connection, OpenFlags};
use std::path::Path;
use std::time::Duration;

pub(super) fn connect(path: &Path) -> Result<Connection, StoreError> {
    configure_writer(Connection::open(path).map_err(db)?)
}

pub(super) fn connect_existing(path: &Path) -> Result<Connection, StoreError> {
    configure_writer(
        Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(db)?,
    )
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

fn configure_writer(connection: Connection) -> Result<Connection, StoreError> {
    connection
        .busy_timeout(Duration::from_secs(3))
        .map_err(db)?;
    connection
        .pragma_update(None, "foreign_keys", true)
        .map_err(db)?;
    connection
        .pragma_update(None, "recursive_triggers", true)
        .map_err(db)?;
    // Concurrent creators can collide while journal_mode changes from DELETE
    // to WAL. SQLite may bypass the busy handler to avoid a lock-upgrade
    // deadlock. Retry only these idempotent PRAGMAs with a monotonic bound;
    // never replay a business transaction or erase a partially initialized DB.
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    loop {
        connection
            .busy_timeout(Duration::from_millis(50))
            .map_err(db)?;
        let result = (|| -> rusqlite::Result<()> {
            let mode: String =
                connection.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
            if mode != "wal" {
                connection.pragma_update(None, "journal_mode", "WAL")?;
            }
            connection.pragma_update(None, "synchronous", "FULL")?;
            Ok(())
        })();
        match result {
            Ok(()) => break,
            Err(rusqlite::Error::SqliteFailure(code, _))
                if matches!(
                    code.code,
                    rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked
                ) && std::time::Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => return Err(db(error)),
        }
    }
    connection
        .busy_timeout(Duration::from_secs(3))
        .map_err(db)?;
    let fk: i64 = connection
        .pragma_query_value(None, "foreign_keys", |r| r.get(0))
        .map_err(db)?;
    if fk != 1 {
        return Err(invalid("foreign key enforcement unavailable"));
    }
    Ok(connection)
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
