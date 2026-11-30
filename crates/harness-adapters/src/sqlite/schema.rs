//! Schema history verification and forward migration. No workflow mutations.
use super::{db, digest_bytes, invalid, StoreError};
use rusqlite::{params, Connection, TransactionBehavior};

pub(super) const MIGRATIONS: &[&str] = &[
    include_str!("../../../../migrations/0001_foundation.sql"),
    include_str!("../../../../migrations/0002_correctness.sql"),
    include_str!("../../../../migrations/0003_rejection_guard.sql"),
    include_str!("../../../../migrations/0004_verification_dispatch.sql"),
    include_str!("../../../../migrations/0005_maintenance.sql"),
    include_str!("../../../../migrations/0006_accounting_invariants.sql"),
    include_str!("../../../../migrations/0007_native_journal.sql"),
    include_str!("../../../../migrations/0008_native_lifecycle_guards.sql"),
    include_str!("../../../../migrations/0009_trusted_plan_registry.sql"),
];

/// Opening a current database is a read operation. Validate its version,
/// complete digest history and foreign keys in one committed snapshot without
/// taking SQLite's writer reservation away from active workflow transactions.
pub(super) fn ensure_schema(connection: &mut Connection) -> Result<(), StoreError> {
    let snapshot = connection
        .transaction_with_behavior(TransactionBehavior::Deferred)
        .map_err(db)?;
    let version = validate_schema_history(&snapshot)?;
    if version == MIGRATIONS.len() {
        validate_foreign_keys(&snapshot)?;
        snapshot.commit().map_err(db)?;
        return Ok(());
    }
    // Never upgrade a stale read snapshot into a write transaction. Another
    // starter may finish migration while this connection waits for the writer.
    snapshot.commit().map_err(db)?;
    migrate_schema(connection)
}

pub(super) fn migrate_schema(connection: &mut Connection) -> Result<(), StoreError> {
    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db)?;
    // Re-read both version and history under the writer lock. The earlier
    // snapshot is deliberately not passed in as migration authority.
    let version = validate_schema_history(&tx)?;
    for (index, schema) in MIGRATIONS.iter().enumerate().skip(version) {
        let migration_version = index as i64 + 1;
        let digest = digest_bytes(schema.as_bytes())?;
        tx.execute_batch(schema).map_err(db)?;
        tx.execute(
            "INSERT INTO schema_migrations(version,digest) VALUES(?1,?2)",
            params![migration_version, digest.as_str()],
        )
        .map_err(db)?;
        tx.pragma_update(None, "user_version", migration_version)
            .map_err(db)?;
    }
    validate_foreign_keys(&tx)?;
    tx.commit().map_err(db)
}

/// Validate the current committed schema without ever upgrading it.
pub(super) fn require_current_schema(connection: &mut Connection) -> Result<(), StoreError> {
    let snapshot = connection
        .transaction_with_behavior(TransactionBehavior::Deferred)
        .map_err(db)?;
    if validate_schema_history(&snapshot)? != MIGRATIONS.len() {
        return Err(invalid(
            "database requires explicit migration: harness migrate --database <path>",
        ));
    }
    validate_foreign_keys(&snapshot)?;
    let mode: String = snapshot
        .pragma_query_value(None, "journal_mode", |r| r.get(0))
        .map_err(db)?;
    if mode != "wal" {
        return Err(invalid("SQLite WAL is required; use explicit migration"));
    }
    snapshot.commit().map_err(db)
}

pub(super) fn validate_schema_history(connection: &Connection) -> Result<usize, StoreError> {
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(db)?;
    if version < 0 || version as usize > MIGRATIONS.len() {
        return Err(invalid("unsupported schema version"));
    }
    if version == 0 {
        let existing: i64 = connection
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'",
                [],
                |row| row.get(0),
            )
            .map_err(db)?;
        if existing != 0 {
            return Err(invalid("unversioned database: explicit migration required"));
        }
        return Ok(0);
    }
    // Read the complete ordered history in one statement, retaining exact
    // cardinality, contiguous versions and all content digest comparisons.
    // Never substitute a cached schema-version flag for the database rows.
    let mut statement = connection
        .prepare("SELECT version,digest FROM schema_migrations ORDER BY version")
        .map_err(db)?;
    let mut rows = statement.query([]).map_err(db)?;
    for (index, schema) in MIGRATIONS.iter().take(version as usize).enumerate() {
        let row = rows
            .next()
            .map_err(db)?
            .ok_or_else(|| invalid("migration history is incomplete"))?;
        let stored_version: i64 = row.get(0).map_err(db)?;
        let stored: String = row.get(1).map_err(db)?;
        if stored_version != index as i64 + 1 {
            return Err(invalid("migration history is incomplete"));
        }
        if stored != digest_bytes(schema.as_bytes())?.as_str() {
            return Err(invalid("historical migration digest differs"));
        }
    }
    if rows.next().map_err(db)?.is_some() {
        return Err(invalid("migration history is incomplete"));
    }
    Ok(version as usize)
}

pub(super) fn validate_foreign_keys(connection: &Connection) -> Result<(), StoreError> {
    let violations: i64 = connection
        .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |row| {
            row.get(0)
        })
        .map_err(db)?;
    if violations != 0 {
        return Err(invalid("migration foreign key check failed"));
    }
    Ok(())
}
