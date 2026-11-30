//! Native queries transaction helpers.
use super::*;

pub(super) fn label(value: &str, max: usize) -> Result<(), StoreError> {
    if value.is_empty()
        || value.trim() != value
        || value.len() > max
        || value.chars().any(char::is_control)
    {
        return Err(invalid("invalid native identity"));
    }
    Ok(())
}
pub(super) fn state(value: &str) -> Result<NativeState, StoreError> {
    Ok(match value {
        "abandoned" => NativeState::Abandoned,
        "prepared" => NativeState::Prepared,
        "claimed" => NativeState::Claimed,
        "running" => NativeState::RunningObserved,
        "exited" => NativeState::ExitedObserved,
        "effect_confirmed" => NativeState::EffectConfirmed,
        "unknown" => NativeState::OutcomeUnknown,
        "terminal" => NativeState::TerminalConfirmed,
        _ => return Err(invalid("invalid native state")),
    })
}
pub(super) fn read_operation(c: &Connection, id: &str) -> Result<NativeOperationView, StoreError> {
    c.query_row("SELECT operation_id,run_id,COALESCE(attempt_id,verification_id),role,revision,fence,state,request_digest,workspace_digest,policy_digest,profile,process_identity,teardown_confirmed,effect_digest,usage_complete,observed_tokens,quarantined,(SELECT count(*) FROM native_observations o WHERE o.operation_id=n.operation_id) FROM native_operations n WHERE operation_id=?1",[id],|r| {
        Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,i64>(4)?,r.get::<_,i64>(5)?,r.get::<_,String>(6)?,r.get::<_,String>(7)?,r.get::<_,String>(8)?,r.get::<_,String>(9)?,r.get::<_,String>(10)?,r.get::<_,Option<String>>(11)?,r.get::<_,bool>(12)?,r.get::<_,Option<String>>(13)?,r.get::<_,bool>(14)?,r.get::<_,Option<i64>>(15)?,r.get::<_,bool>(16)?,r.get::<_,i64>(17)?))
    }).optional().map_err(db)?.ok_or(StoreError::NotFound).and_then(|v| Ok(NativeOperationView{operation_id:v.0,run_id:RunId::new(v.1).map_err(invalid)?,owner_id:v.2,role:v.3,revision:natural(v.4)?,fence:natural(v.5)?,state:state(&v.6)?,request_digest:Digest::new(v.7).map_err(invalid)?,workspace_digest:Digest::new(v.8).map_err(invalid)?,policy_digest:Digest::new(v.9).map_err(invalid)?,profile:v.10,process_identity:v.11,teardown_confirmed:v.12,effect_digest:v.13.map(Digest::new).transpose().map_err(invalid)?,usage_complete:v.14,observed_tokens:v.15.map(natural).transpose()?,quarantined:v.16,observations:natural(v.17)?}))
}
pub(super) fn authority(
    c: &Connection,
    p: &AuthenticatedPrincipal,
    n: &NativeOperationView,
) -> Result<(), StoreError> {
    let run = run_view(c, &n.run_id)?;
    let policy = current_policy(c, run.scope.project_id())?;
    if run.revision != n.revision || run.fence != n.fence {
        return Err(StoreError::Conflict);
    }
    if policy.owner != *p.id() || policy.digest != n.policy_digest {
        return Err(StoreError::AuthorizationChanged);
    }
    let valid: bool = if n.role == "builder" {
        c.query_row("SELECT EXISTS(SELECT 1 FROM attempts a JOIN budget_reservations b ON b.attempt_id=a.attempt_id WHERE a.attempt_id=?1 AND a.run_id=?2 AND a.fence=?3 AND a.state='running' AND b.state='held')",params![n.owner_id,n.run_id.as_str(),number(n.fence)?],|r|r.get(0)).map_err(db)? && run.state==PersistedRunState::Running
    } else {
        c.query_row("SELECT EXISTS(SELECT 1 FROM verification_runs WHERE verification_id=?1 AND run_id=?2 AND state='running' AND budget_state='held' AND candidate_id=?3 AND contract_digest=?4)",params![n.owner_id,n.run_id.as_str(),run.current_candidate.as_ref().map(|v|v.as_str()),run.contract_digest.as_str()],|r|r.get(0)).map_err(db)? && run.state==PersistedRunState::AwaitingVerification
    };
    if !valid {
        return Err(StoreError::Conflict);
    }
    Ok(())
}
pub(super) fn binding_value(b: &SessionScope) -> Value {
    json!({"engine":b.engine_id.as_str(),"engine_version":b.engine_version,"auth_profile":b.auth_profile,"workspace":b.workspace_id,"project":b.project_id.as_str(),"role":format!("{:?}",b.role),"policy":b.policy_digest.as_str()})
}
pub(super) fn stored_binding(c: &Connection, id: &str) -> Result<Value, StoreError> {
    let s: String = c
        .query_row(
            "SELECT binding_json FROM native_operations WHERE operation_id=?1",
            [id],
            |r| r.get(0),
        )
        .map_err(db)?;
    serde_json::from_str(&s).map_err(invalid)
}
pub(super) fn text<'a>(v: &'a Value, key: &str) -> Result<&'a str, StoreError> {
    v.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("invalid native binding"))
}
pub(super) fn boundary(c: &Connection, id: &str) -> Result<ExecutionBoundary, StoreError> {
    let b: String = c
        .query_row(
            "SELECT boundary FROM native_operations WHERE operation_id=?1",
            [id],
            |r| r.get(0),
        )
        .map_err(db)?;
    match b.as_str() {
        "user_process" => Ok(ExecutionBoundary::UserProcess),
        "verified_sandbox" => Ok(ExecutionBoundary::VerifiedSandbox),
        _ => Err(invalid("native boundary missing")),
    }
}
