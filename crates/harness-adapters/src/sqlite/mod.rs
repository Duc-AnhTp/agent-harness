//! One local SQLite database. Every operation uses a short transaction on a
//! blocking worker; no database lock is held while a coding engine runs.
use crate::records::*;
use harness_application::authorization::{
    AuthenticatedPrincipal, AuthorizedAttempt, ExecutionBoundary, PolicyRepository, ProjectPolicy,
};
use harness_application::execution::{BoxFuture, SessionScope};
use harness_application::persistence::*;
use harness_application::verification::VerificationCommit;
use harness_domain::*;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Semaphore;

mod accounting;
#[cfg(test)]
mod admission_tests;
mod connection;
mod dispatch;
mod journal;
mod maintenance;
mod native;
mod native_backup;
pub mod native_inventory;
mod plan_registry;
mod policy;
mod projection;
mod queries;
mod recovery;
mod registration;
mod schema;
#[cfg(test)]
mod startup_tests;
mod store;
mod verification;

use connection::{connect, connect_existing, connect_read_only, db};
use journal::append_event;
use policy::current_policy;
use projection::{assert_lease, run_view};
use schema::{
    ensure_schema, require_current_schema, validate_foreign_keys, validate_schema_history,
};
#[cfg(test)]
use schema::{migrate_schema, MIGRATIONS};

#[derive(Clone)]
pub struct SqliteStore {
    connection: Arc<Mutex<Connection>>,
    admission: Arc<Semaphore>,
}
impl SqliteStore {
    /// The limit covers both executing operations and operations waiting for
    /// this store's connection. Clones share the same admission limit.
    pub const DEFAULT_MAX_IN_FLIGHT: usize = 64;

    /// Startup migration is deliberately synchronous. Subsequent port calls use
    /// spawn_blocking. Existing unknown schemas fail closed, never auto-reset.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        Self::open_with_capacity(path, Self::DEFAULT_MAX_IN_FLIGHT)
    }

    /// Trusted composition-root configuration for bounded database admission.
    /// The limit belongs to this store and its clones, not to independently
    /// opened handles or other processes. Saturation returns `StoreError::Busy`
    /// before work is queued, without cancelling an admitted transaction.
    pub fn open_with_capacity(
        path: impl AsRef<Path>,
        max_in_flight: usize,
    ) -> Result<Self, StoreError> {
        if max_in_flight == 0 || max_in_flight > Semaphore::MAX_PERMITS {
            return Err(invalid("database admission capacity is out of range"));
        }
        let path = path.as_ref().to_path_buf();
        if path.as_os_str() == ":memory:" {
            return Err(invalid("use a local file for durable state"));
        }
        let mut connection = connect(&path)?;
        ensure_schema(&mut connection)?;
        let mode: String = connection
            .pragma_query_value(None, "journal_mode", |r| r.get(0))
            .map_err(db)?;
        if mode != "wal" {
            return Err(invalid("SQLite WAL is required on a local filesystem"));
        }
        Ok(Self {
            connection: Arc::new(Mutex::new(connection)),
            admission: Arc::new(Semaphore::new(max_in_flight)),
        })
    }
    /// Existing current-schema database, exposed only through query ports.
    /// SQLite may maintain WAL shared-memory sidecars; no schema or business
    /// mutation, creation, dispatch or migration is allowed by this handle.
    ///
    /// ```compile_fail
    /// use harness_adapters::sqlite::SqliteStore;
    /// use harness_application::persistence::RunRegistrationStore;
    /// fn require_writer<T: RunRegistrationStore>(_: T) {}
    /// let query = SqliteStore::open_read_only("state.sqlite3").unwrap();
    /// require_writer(query);
    /// ```
    pub fn open_read_only(
        path: impl AsRef<Path>,
    ) -> Result<
        impl RunReader + harness_application::native_journal::NativeOperationReader,
        StoreError,
    > {
        let mut connection = connect_read_only(path.as_ref())?;
        require_current_schema(&mut connection)?;
        Ok(Self {
            connection: Arc::new(Mutex::new(connection)),
            admission: Arc::new(Semaphore::new(Self::DEFAULT_MAX_IN_FLIGHT)),
        })
    }

    /// Explicit startup/migration command. Never creates a missing file.
    pub fn migrate_existing(path: impl AsRef<Path>) -> Result<(), StoreError> {
        if path.as_ref().as_os_str() == ":memory:" {
            return Err(invalid("use a local file for durable state"));
        }
        let mut connection = connect_existing(path.as_ref())?;
        ensure_schema(&mut connection)?;
        require_current_schema(&mut connection)
    }

    fn perform<T: Send + 'static>(
        &self,
        operation: impl FnOnce(&mut Connection) -> Result<T, StoreError> + Send + 'static,
    ) -> BoxFuture<'_, Result<T, StoreError>> {
        let connection = Arc::clone(&self.connection);
        let admission = Arc::clone(&self.admission);
        Box::pin(async move {
            let permit = admission
                .try_acquire_owned()
                .map_err(|_| StoreError::Busy)?;
            // Dropping the awaiting future cannot cancel an already-started DB
            // transaction or release its slot. The closure owns admission even
            // while waiting in the blocking pool or for the connection mutex.
            // Callers must reload the run after a lost response.
            tokio::task::spawn_blocking(move || {
                let _admission = permit;
                let mut connection = connection
                    .lock()
                    .map_err(|_| StoreError::Unavailable("database worker lock poisoned".into()))?;
                operation(&mut connection)
            })
            .await
            .map_err(|e| StoreError::Unavailable(format!("database worker failed: {e}")))?
        })
    }
}

fn number(value: u64) -> Result<i64, StoreError> {
    i64::try_from(value).map_err(invalid)
}
fn natural(value: i64) -> Result<u64, StoreError> {
    u64::try_from(value).map_err(invalid)
}
fn require_one(changed: usize) -> Result<(), StoreError> {
    if changed == 1 {
        Ok(())
    } else {
        Err(StoreError::Conflict)
    }
}
