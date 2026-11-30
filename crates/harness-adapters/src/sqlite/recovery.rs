//! Failure recording and authorized retry transitions.
use super::accounting::settle_budget;
use super::queries as sql;
use super::*;
use serde_json::json;

impl SqliteStore {
    pub(super) fn acknowledge_retry_tx(
        &self,
        principal: &AuthenticatedPrincipal,
        run: &RunId,
        expected_revision: u64,
        reason: String,
    ) -> BoxFuture<'_, Result<RunView, StoreError>> {
        let principal = principal.clone();
        let run = run.clone();
        self.perform(move |connection| {
            if reason.trim().is_empty() || reason.len()>2048 { return Err(invalid("operator must state the verified retry precondition")); }
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(db)?;
            let view=run_view(&tx,&run)?;
            if view.revision!=expected_revision || view.state!=PersistedRunState::Blocked || view.current_candidate.is_some() {return Err(StoreError::Conflict);}
            let policy=current_policy(&tx,view.scope.project_id())?;
            if policy.owner!=*principal.id() {return Err(StoreError::AuthorizationChanged);}
            require_one(tx.execute("UPDATE recovery_directives SET status='acknowledged' WHERE status='pending' AND certainty='no_effect' AND action IN ('retry_after_backoff','wait_for_credentials','wait_for_quota') AND attempt_id=(SELECT attempt_id FROM attempts WHERE run_id=?1 AND fence=?2 AND state='failed')",params![run.as_str(),number(view.fence)?]).map_err(db)?)?;
            require_one(tx.execute(sql::TRANSITION_RUN,params!["ready",run.as_str(),number(view.revision)?,number(view.fence)?]).map_err(db)?)?;
            append_event(&tx,&run,"retry_acknowledged",json!({"principal":principal.id().as_str(),"reason":reason,"policy_digest":policy.digest.as_str()}))?;
            let result=run_view(&tx,&run)?;
            tx.commit().map_err(db)?;
            Ok(result)
        })
    }
    pub(super) fn record_failure_tx(
        &self,
        lease: AttemptLease,
        failure: Failure,
        observed_tokens: Option<u64>,
    ) -> BoxFuture<'_, Result<RunView, StoreError>> {
        self.perform(move |connection| {
            let tx = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(db)?;
            assert_lease(&tx, &lease, PersistedRunState::Running)?;
            let recovery = failure.recovery_action();
            let (run_state, step_state, attempt_state) = match recovery {
                RecoveryAction::Reconcile => {
                    ("outcome_unknown", "outcome_unknown", "outcome_unknown")
                }
                RecoveryAction::Repair => ("needs_repair", "retryable", "failed"),
                RecoveryAction::Cancelled => ("cancelled", "cancelled", "cancelled"),
                _ => ("blocked", "blocked", "failed"),
            };
            let certainty = match failure.certainty() {
                EffectCertainty::NoEffect => "no_effect",
                EffectCertainty::Confirmed => "confirmed",
                EffectCertainty::Partial => "partial",
                EffectCertainty::Unknown => "unknown",
            };
            require_one(tx.execute(
                sql::FAIL_ATTEMPT,
                params![
                    attempt_state,
                    cause_name(failure.cause()),
                    certainty,
                    lease.scope().attempt_id().as_str()
                ],
            )
            .map_err(db)?)?;
            settle_budget(
                &tx,
                &lease,
                observed_tokens,
                matches!(
                    failure.certainty(),
                    EffectCertainty::Partial | EffectCertainty::Unknown
                ),
            )?;
            require_one(tx.execute(
                sql::TRANSITION_RUN,
                params![
                    run_state,
                    lease.scope().run_id().as_str(),
                    number(lease.revision())?,
                    number(lease.fence())?
                ],
            )
            .map_err(db)?)?;
            require_one(tx.execute(
                sql::TRANSITION_SCOPED_STEP,
                params![
                    step_state,
                    lease.scope().step_id().as_str(),
                    lease.scope().run_id().as_str()
                ],
            )
            .map_err(db)?)?;
            require_one(tx.execute("INSERT INTO recovery_directives(attempt_id,action,certainty,status) VALUES(?1,?2,?3,'pending')",params![lease.scope().attempt_id().as_str(),recovery_name(recovery),certainty]).map_err(db)?)?;
            append_event(
                &tx,
                lease.scope().run_id(),
                "attempt_failed",
                json!({
                    "attempt_id": lease.scope().attempt_id().as_str(),
                    "cause": cause_name(failure.cause()),
                    "effect_certainty": certainty,
                    "recovery": format!("{recovery:?}")
                }),
            )?;
            let result = run_view(&tx, lease.scope().run_id())?;
            tx.commit().map_err(db)?;
            Ok(result)
        })
    }
}

fn recovery_name(action: RecoveryAction) -> &'static str {
    match action {
        RecoveryAction::Repair => "repair",
        RecoveryAction::RetryAfterBackoff => "retry_after_backoff",
        RecoveryAction::WaitForCredentials => "wait_for_credentials",
        RecoveryAction::WaitForQuota => "wait_for_quota",
        RecoveryAction::Blocked => "blocked",
        RecoveryAction::Cancelled => "cancelled",
        RecoveryAction::Reconcile => "reconcile",
    }
}

pub(super) fn cause_name(cause: FailureCause) -> &'static str {
    match cause {
        FailureCause::Product => "product",
        FailureCause::Authentication => "authentication",
        FailureCause::Quota => "quota",
        FailureCause::Infrastructure => "infrastructure",
        FailureCause::Protocol => "protocol",
        FailureCause::Policy => "policy",
        FailureCause::Timeout => "timeout",
        FailureCause::Cancelled => "cancelled",
        FailureCause::Conflict => "conflict",
    }
}
