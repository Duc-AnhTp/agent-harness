//! Durable run projection and active-lease precondition checks.
use super::{
    db,
    invalid,
    natural,
    number,
    queries,
    AttemptLease,
    CandidateId,
    Digest,
    PersistedRunState,
    ProjectId,
    RunId,
    RunScope,
    RunView,
    StoreError,
    TaskId,
};
use rusqlite::{params, Connection, OptionalExtension};

pub(super) fn run_view(connection: &Connection, id: &RunId) -> Result<RunView, StoreError> {
    let raw=connection.prepare_cached("SELECT \
                project_id,task_id,task_version,state,revision,fence,contract_digest,current_candidate_id,token_limit FROM runs WHERE run_id=?1").map_err(db)?.query_row([id.as_str()],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,i64>(2)?,r.get::<_,String>(3)?,r.get::<_,i64>(4)?,r.get::<_,i64>(5)?,r.get::<_,String>(6)?,r.get::<_,Option<String>>(7)?,r.get::<_,i64>(8)?))).optional().map_err(db)?.ok_or(StoreError::NotFound)?;
    let state = match raw.3.as_str() {
        "ready" => PersistedRunState::Ready,
        "running" => PersistedRunState::Running,
        "awaiting_verification" => PersistedRunState::AwaitingVerification,
        "accepted" => PersistedRunState::Accepted,
        "needs_repair" => PersistedRunState::NeedsRepair,
        "blocked" => PersistedRunState::Blocked,
        "outcome_unknown" => PersistedRunState::OutcomeUnknown,
        "cancelled" => PersistedRunState::Cancelled,
        _ => return Err(invalid("unknown stored run state")),
    };
    let charged: i64 = connection
        .prepare_cached(
            "SELECT COALESCE((SELECT charged FROM run_charged_tokens WHERE run_id=?1),0)",
        )
        .map_err(db)?
        .query_row([id.as_str()], |r| r.get(0))
        .map_err(db)?;
    let events: i64 = connection
        .prepare_cached("SELECT count(*) FROM events WHERE run_id=?1")
        .map_err(db)?
        .query_row([id.as_str()], |r| r.get(0))
        .map_err(db)?;
    let evidence:i64=connection.prepare_cached("SELECT count(*) FROM evidence e JOIN candidates c ON c.candidate_id=e.candidate_id WHERE \
                c.run_id=?1").map_err(db)?.query_row([id.as_str()],|r|r.get(0)).map_err(db)?;
    let decisions: i64 = connection
        .prepare_cached("SELECT count(*) FROM acceptance_decisions WHERE run_id=?1")
        .map_err(db)?
        .query_row([id.as_str()], |r| r.get(0))
        .map_err(db)?;
    Ok(RunView {
        scope: RunScope::new(
            ProjectId::new(raw.0).map_err(invalid)?,
            TaskId::new(raw.1).map_err(invalid)?,
            natural(raw.2)?,
            id.clone(),
        )
        .map_err(invalid)?,
        state,
        revision: natural(raw.4)?,
        fence: natural(raw.5)?,
        contract_digest: Digest::new(raw.6).map_err(invalid)?,
        current_candidate: raw.7.map(CandidateId::new).transpose().map_err(invalid)?,
        token_limit: natural(raw.8)?,
        charged_tokens: natural(charged)?,
        event_count: natural(events)?,
        evidence_count: natural(evidence)?,
        decision_count: natural(decisions)?,
    })
}
pub(super) fn assert_lease(
    connection: &Connection,
    lease: &AttemptLease,
    expected: PersistedRunState,
) -> Result<RunView, StoreError> {
    let view = run_view(connection, lease.scope().run_id())?;
    if view.scope != *lease.scope().run_scope()
        || view.revision != lease.revision()
        || view.fence != lease.fence()
        || view.state != expected
    {
        return Err(StoreError::Conflict);
    }
    let matches: i64 = connection
        .prepare_cached(queries::ASSERT_ACTIVE_ATTEMPT)
        .map_err(db)?
        .query_row(
            params![
                lease.scope().attempt_id().as_str(),
                lease.scope().run_id().as_str(),
                lease.scope().step_id().as_str(),
                number(lease.fence())?
            ],
            |r| r.get(0),
        )
        .map_err(db)?;
    if matches != 1 {
        return Err(StoreError::Conflict);
    }
    Ok(view)
}
