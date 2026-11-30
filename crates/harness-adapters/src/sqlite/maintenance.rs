//! Explicit maintenance at a trusted local-owner boundary; no engine I/O.
use super::queries as sql;
use super::*;
use harness_application::maintenance::{
    BuilderAbandonmentStore, MaintenanceStore, SyntheticUsageAttestation, SyntheticUsageTarget,
};
use serde_json::json;

fn validate_reason(reason: &str) -> Result<(), StoreError> {
    if reason.trim().is_empty() || reason.len() > 2048 {
        return Err(invalid("a nonempty bounded maintenance reason is required"));
    }
    Ok(())
}

impl MaintenanceStore for SqliteStore {
    fn settle_synthetic_terminal_usage(
        &self,
        principal: &AuthenticatedPrincipal,
        run: &RunId,
        expected_revision: u64,
        attestation: SyntheticUsageAttestation,
    ) -> BoxFuture<'_, Result<RunView, StoreError>> {
        let principal = principal.clone();
        let run = run.clone();
        self.perform(move |connection| {
            validate_reason(&attestation.reason)?;
            let tx = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(db)?;
            let view = run_view(&tx, &run)?;
            let policy = current_policy(&tx, view.scope.project_id())?;
            if policy.owner != *principal.id() {
                return Err(StoreError::AuthorizationDenied(
                    "maintenance requires current project owner",
                ));
            }
            if view.revision != expected_revision {
                return Err(StoreError::Conflict);
            }
            let (attempt_id, verification_id) = match &attestation.target {
                SyntheticUsageTarget::Builder(id) => (Some(id.as_str()), None),
                SyntheticUsageTarget::Verification(id) => (None, Some(id.as_str())),
            };
            require_one(
                tx.execute(
                    sql::RECORD_SYNTHETIC_SETTLEMENT,
                    params![
                        run.as_str(),
                        attempt_id,
                        verification_id,
                        number(view.revision)?,
                        number(view.fence)?,
                        principal.id().as_str(),
                        policy.digest.as_str(),
                        number(attestation.final_tokens)?,
                        attestation.reason
                    ],
                )
                .map_err(db)?,
            )?;
            require_one(
                tx.execute(
                    sql::BUMP_RUN_REVISION,
                    params![run.as_str(), number(view.revision)?, number(view.fence)?],
                )
                .map_err(db)?,
            )?;
            append_event(
                &tx,
                &run,
                "synthetic_usage_attested",
                json!({
                    "attempt_id": attempt_id, "verification_id": verification_id,
                    "final_tokens": attestation.final_tokens, "reason": attestation.reason,
                    "principal": principal.id().as_str(), "policy_digest": policy.digest.as_str(),
                    "source": "synthetic_owner_attestation"
                }),
            )?;
            let result = run_view(&tx, &run)?;
            tx.commit().map_err(db)?;
            Ok(result)
        })
    }
}

impl BuilderAbandonmentStore for SqliteStore {
    fn abandon_unclaimed_builder(
        &self,
        principal: &AuthenticatedPrincipal,
        lease: AttemptLease,
        reason: String,
    ) -> BoxFuture<'_, Result<RunView, StoreError>> {
        let principal = principal.clone();
        self.perform(move |connection| {
            validate_reason(&reason)?;
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(db)?;
            let view = assert_lease(&tx, &lease, PersistedRunState::Running)?;
            let policy = current_policy(&tx, view.scope.project_id())?;
            if policy.owner != *principal.id() {
                return Err(StoreError::AuthorizationDenied("maintenance requires current project owner"));
            }
            let scope = lease.scope();
            require_one(tx.execute(sql::ABANDON_BUILDER, params![
                scope.attempt_id().as_str(), number(lease.revision())?, number(lease.fence())?,
                principal.id().as_str(), policy.digest.as_str(), reason
            ]).map_err(db)?)?;
            // The abandonment guard proves no claim exists. A zero settlement
            // is valid only for this pre-dispatch path, never a claimed unknown.
            require_one(tx.execute(sql::FAIL_ATTEMPT, params!["failed", "infrastructure", "no_effect", scope.attempt_id().as_str()]).map_err(db)?)?;
            require_one(tx.execute(sql::SETTLE_BUDGET, params![0_i64, "settled", scope.attempt_id().as_str(), scope.run_id().as_str()]).map_err(db)?)?;
            require_one(tx.execute(sql::TRANSITION_RUN, params!["blocked", scope.run_id().as_str(), number(lease.revision())?, number(lease.fence())?]).map_err(db)?)?;
            require_one(tx.execute(sql::TRANSITION_SCOPED_STEP, params!["blocked", scope.step_id().as_str(), scope.run_id().as_str()]).map_err(db)?)?;
            require_one(tx.execute(sql::RECORD_ABANDONED_BUILDER_RETRY, [scope.attempt_id().as_str()]).map_err(db)?)?;
            append_event(&tx, scope.run_id(), "builder_abandoned_before_claim", json!({
                "attempt_id": scope.attempt_id().as_str(), "fence": lease.fence(),
                "principal": principal.id().as_str(), "policy_digest": policy.digest.as_str(), "reason": reason
            }))?;
            let result = run_view(&tx, scope.run_id())?;
            tx.commit().map_err(db)?;
            Ok(result)
        })
    }
}
