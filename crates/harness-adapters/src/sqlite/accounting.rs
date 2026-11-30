//! Persist provider counters and replay identities in the same transaction as
//! the attempt's observed budget. No vendor billing or hard quota is inferred.
use super::*;
use crate::engine_protocol::cumulative_delta;
use harness_application::accounting::{
    AccountingScope, AccountingStore, UsageDelta, UsageMode, UsageSample,
};

fn mode_name(mode: UsageMode) -> &'static str {
    match mode {
        UsageMode::TurnDelta => "delta",
        UsageMode::SessionCumulative => "cumulative",
    }
}
fn validate_label(value: &str, max: usize) -> Result<(), StoreError> {
    if value.is_empty()
        || value.trim() != value
        || value.len() > max
        || value.chars().any(char::is_control)
    {
        return Err(invalid("invalid accounting identity"));
    }
    Ok(())
}
fn check_scope(
    connection: &Connection,
    lease: &AttemptLease,
    scope: &AccountingScope,
) -> Result<(), StoreError> {
    assert_lease(connection, lease, PersistedRunState::Running)?;
    if lease.scope().project_id() != &scope.project_id {
        return Err(StoreError::Conflict);
    }
    validate_label(&scope.auth_profile, 255)?;
    let count: i64 = connection.query_row("SELECT count(*) FROM dispatch_claims WHERE attempt_id=?1 AND engine_id=?2 AND auth_profile=?3",params![lease.scope().attempt_id().as_str(),scope.engine_id.as_str(),scope.auth_profile],|r|r.get(0)).map_err(db)?;
    if count != 1 {
        return Err(StoreError::Conflict);
    }
    Ok(())
}
impl AccountingStore for SqliteStore {
    /// Fresh counters may start at zero only for a confirmed new session. A
    /// resume must reuse an existing baseline, not create one implicitly.
    fn bind_usage_session(
        &self,
        lease: &AttemptLease,
        scope: AccountingScope,
        session_id: String,
        epoch: u64,
        mode: UsageMode,
        fresh: bool,
    ) -> BoxFuture<'_, Result<(), StoreError>> {
        let lease = lease.clone();
        self.perform(move |connection| {
            validate_label(&session_id, 255)?;
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(db)?;
            check_scope(&tx,&lease,&scope)?;
            let existing: Option<(String,String)> = tx.query_row("SELECT mode,owner_attempt_id FROM usage_sessions WHERE engine_id=?1 AND auth_profile=?2 AND project_id=?3 AND session_id=?4 AND epoch=?5",params![scope.engine_id.as_str(),scope.auth_profile,scope.project_id.as_str(),session_id,number(epoch)?],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(db)?;
            match existing {
                Some((stored_mode, owner)) if !fresh && stored_mode == mode_name(mode) => {
                    if owner != lease.scope().attempt_id().as_str() {
                        return Err(invalid("session transfer requires explicit continuation authority"));
                    }
                }
                None if fresh && epoch == 0 => {
                    require_one(tx.execute("INSERT INTO usage_sessions(engine_id,auth_profile,project_id,session_id,epoch,mode,owner_attempt_id,input_baseline,output_baseline) VALUES(?1,?2,?3,?4,?5,?6,?7,0,0)",params![scope.engine_id.as_str(),scope.auth_profile,scope.project_id.as_str(),session_id,number(epoch)?,mode_name(mode),lease.scope().attempt_id().as_str()]).map_err(db)?)?;
                }
                _ => return Err(invalid("accounting baseline missing, reused or inconsistent; reconcile first")),
            }
            tx.commit().map_err(db)?;
            Ok(())
        })
    }

    /// Store a native sample once, compute its delta, update the held budget.
    /// The session owner, raw payload, baseline and event identity survive restart.
    fn record_usage(
        &self,
        lease: &AttemptLease,
        scope: AccountingScope,
        sample: UsageSample,
    ) -> BoxFuture<'_, Result<UsageDelta, StoreError>> {
        let lease = lease.clone();
        self.perform(move |connection| {
            validate_label(&sample.session_id,255)?;
            validate_label(&sample.event_key,512)?;
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(db)?;
            check_scope(&tx,&lease,&scope)?;
            let (mode,owner,prev_input,prev_output):(String,String,Option<i64>,Option<i64>)=tx.query_row("SELECT mode,owner_attempt_id,input_baseline,output_baseline FROM usage_sessions WHERE engine_id=?1 AND auth_profile=?2 AND project_id=?3 AND session_id=?4 AND epoch=?5",params![scope.engine_id.as_str(),scope.auth_profile,scope.project_id.as_str(),sample.session_id,number(sample.epoch)?],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional().map_err(db)?.ok_or(StoreError::NotFound)?;
            if mode != mode_name(sample.mode) || owner != lease.scope().attempt_id().as_str() { return Err(StoreError::Conflict); }
            let previous: Option<(Option<i64>,Option<i64>)>=tx.query_row("SELECT input_total,output_total FROM usage_events WHERE engine_id=?1 AND auth_profile=?2 AND project_id=?3 AND session_id=?4 AND epoch=?5 AND event_key=?6",params![scope.engine_id.as_str(),scope.auth_profile,scope.project_id.as_str(),sample.session_id,number(sample.epoch)?,sample.event_key],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(db)?;
            if let Some(previous)=previous {
                if previous != (sample.input_tokens.map(number).transpose()?,sample.output_tokens.map(number).transpose()?) {return Err(invalid("replay changed accounting payload"));}
                tx.commit().map_err(db)?;
                return Ok(UsageDelta {input_tokens:Some(0),output_tokens:Some(0),duplicate:true});
            }
            let (input,output)=match sample.mode {
                UsageMode::TurnDelta => (sample.input_tokens,sample.output_tokens),
                UsageMode::SessionCumulative => (cumulative_delta(prev_input.map(natural).transpose()?,sample.input_tokens).map_err(invalid)?,cumulative_delta(prev_output.map(natural).transpose()?,sample.output_tokens).map_err(invalid)?),
            };
            require_one(tx.execute("INSERT INTO usage_events(engine_id,auth_profile,project_id,session_id,epoch,event_key,attempt_id,input_total,output_total,input_delta,output_delta) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",params![scope.engine_id.as_str(),scope.auth_profile,scope.project_id.as_str(),sample.session_id,number(sample.epoch)?,sample.event_key,lease.scope().attempt_id().as_str(),sample.input_tokens.map(number).transpose()?,sample.output_tokens.map(number).transpose()?,input.map(number).transpose()?,output.map(number).transpose()?]).map_err(db)?)?;
            if sample.mode==UsageMode::SessionCumulative {
                require_one(tx.execute("UPDATE usage_sessions SET input_baseline=COALESCE(?6,input_baseline),output_baseline=COALESCE(?7,output_baseline) WHERE engine_id=?1 AND auth_profile=?2 AND project_id=?3 AND session_id=?4 AND epoch=?5",params![scope.engine_id.as_str(),scope.auth_profile,scope.project_id.as_str(),sample.session_id,number(sample.epoch)?,sample.input_tokens.map(number).transpose()?,sample.output_tokens.map(number).transpose()?]).map_err(db)?)?;
            }
            require_one(tx.execute("UPDATE budget_reservations SET observed_tokens=(SELECT known_tokens FROM attempt_usage_totals WHERE attempt_id=?1) WHERE attempt_id=?1 AND state='held'",[lease.scope().attempt_id().as_str()]).map_err(db)?)?;
            append_event(&tx,lease.scope().run_id(),"usage_observed",serde_json::json!({"attempt_id":lease.scope().attempt_id().as_str(),"input_delta":input,"output_delta":output}))?;
            tx.commit().map_err(db)?;
            Ok(UsageDelta{input_tokens:input,output_tokens:output,duplicate:false})
        })
    }
}

impl SqliteStore {
    /// Compatibility entry point. Application code should depend on
    /// `AccountingStore` so it does not need a concrete SQLite adapter.
    pub async fn bind_usage_session(
        &self,
        lease: &AttemptLease,
        scope: AccountingScope,
        session_id: String,
        epoch: u64,
        mode: UsageMode,
        fresh: bool,
    ) -> Result<(), StoreError> {
        AccountingStore::bind_usage_session(self, lease, scope, session_id, epoch, mode, fresh)
            .await
    }

    /// Compatibility entry point for the application-owned accounting port.
    pub async fn record_usage(
        &self,
        lease: &AttemptLease,
        scope: AccountingScope,
        sample: UsageSample,
    ) -> Result<UsageDelta, StoreError> {
        AccountingStore::record_usage(self, lease, scope, sample).await
    }
}

pub(super) fn settle_budget(
    connection: &Connection,
    lease: &AttemptLease,
    observed: Option<u64>,
    uncertain: bool,
) -> Result<(), StoreError> {
    let totals: Option<(i64, i64)> = connection
        .query_row(
            "SELECT known_tokens,incomplete_events FROM attempt_usage_totals WHERE attempt_id=?1",
            [lease.scope().attempt_id().as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(db)?;
    let boundary: String = connection
        .query_row(
            "SELECT boundary FROM attempt_authorizations WHERE attempt_id=?1",
            [lease.scope().attempt_id().as_str()],
            |r| r.get(0),
        )
        .map_err(db)?;
    let (observed, complete) = match totals {
        Some((known, incomplete)) => {
            let known = natural(known)?;
            if observed.is_some_and(|value| value != known) {
                return Err(invalid("usage settlement does not match durable ledger"));
            }
            (Some(known), observed.is_some() && incomplete == 0)
        }
        None if boundary == "synthetic" => (observed, observed.is_some()),
        None => (None, false),
    };
    // Stream completeness is not provider terminal completeness. Native
    // reservations remain unknown until the durable lifecycle, effect and
    // metering proofs are all closed under the current authority.
    let complete = if boundary != "synthetic" && complete {
        match super::native::assert_native_terminal(
            connection,
            lease.scope().attempt_id().as_str(),
            "builder",
        ) {
            Ok(tokens) => observed == Some(tokens),
            Err(_) => false,
        }
    } else {
        complete
    };
    let state = if uncertain || !complete {
        "unknown"
    } else {
        "settled"
    };
    require_one(
        connection
            .execute(
                super::queries::SETTLE_BUDGET,
                params![
                    observed.map(number).transpose()?,
                    state,
                    lease.scope().attempt_id().as_str(),
                    lease.scope().run_id().as_str()
                ],
            )
            .map_err(db)?,
    )
}
