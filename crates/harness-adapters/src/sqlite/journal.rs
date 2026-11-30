//! Transaction-local audit event append; called by existing mutation owners.
use super::{db, require_one, RunId, StoreError};
use rusqlite::{params, Connection};

pub(super) fn append_event(
    connection: &Connection,
    run: &RunId,
    kind: &str,
    payload: serde_json::Value,
) -> Result<(), StoreError> {
    require_one(
        connection
            .prepare_cached(
                "INSERT INTO events(run_id,run_sequence,event_type,payload_json) SELECT \
                ?1,COALESCE(MAX(run_sequence),0)+1,?2,?3 FROM events WHERE run_id=?1",
            )
            .map_err(db)?
            .execute(params![run.as_str(), kind, payload.to_string()])
            .map_err(db)?,
    )
}
