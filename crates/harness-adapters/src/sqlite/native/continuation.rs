//! Native continuation transaction helpers.
use super::*;

pub(super) fn validate_continuation(b: &ContinuationBinding) -> Result<(), StoreError> {
    for s in [&b.engine, &b.model, &b.auth_profile, &b.session_id] {
        label(s, 255)?;
    }
    if b.fence == 0 {
        return Err(invalid("invalid continuation fence"));
    }
    Ok(())
}
pub(super) fn continuation_json(b: &ContinuationBinding) -> Value {
    json!({"engine":b.engine,"model":b.model,"auth_profile":b.auth_profile,"session_id":b.session_id,"workspace_digest":b.workspace_digest.as_str(),"policy_digest":b.policy_digest.as_str(),"revision":b.revision,"fence":b.fence})
}
pub(super) fn check_continuation(
    c: &Connection,
    n: &NativeOperationView,
    b: &ContinuationBinding,
) -> Result<(), StoreError> {
    if n.role != "builder"
        || !n.teardown_confirmed
        || !n.usage_complete
        || n.quarantined
        || n.workspace_digest != b.workspace_digest
        || n.policy_digest != b.policy_digest
        || n.revision != b.revision
        || n.fence != b.fence
    {
        return Err(StoreError::Conflict);
    }
    let stored = stored_binding(c, &n.operation_id)?;
    if text(&stored, "model")? != b.model
        || text(&stored, "engine")? != b.engine
        || text(&stored, "auth_profile")? != b.auth_profile
    {
        return Err(StoreError::Conflict);
    }
    let exists:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM usage_sessions WHERE engine_id=?1 AND auth_profile=?2 AND project_id=?3 AND session_id=?4 AND owner_attempt_id=?5)",params![b.engine,b.auth_profile,text(&stored,"project")?,b.session_id,n.owner_id],|r|r.get(0)).map_err(db)?;
    if !exists {
        return Err(StoreError::Conflict);
    }
    Ok(())
}
