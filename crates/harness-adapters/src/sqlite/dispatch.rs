//! Builder reservation, durable dispatch and candidate freeze transactions.
use super::accounting::settle_budget;
use super::queries as sql;
use super::*;
use serde_json::json;

impl SqliteStore {
    pub(super) fn begin_attempt_tx(
        &self,
        grant: AuthorizedAttempt,
        expected_revision: u64,
        expected_fence: u64,
    ) -> BoxFuture<'_, Result<AttemptLease, StoreError>> {
        self.perform(move |connection| {
            let tx = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(db)?;
            let scope = grant.scope();
            let view = run_view(&tx, scope.run_id())?;
            if view.scope != *scope.run_scope()
                || view.revision != expected_revision
                || view.fence != expected_fence
                || !matches!(
                    view.state,
                    PersistedRunState::Ready | PersistedRunState::NeedsRepair
                )
            {
                return Err(StoreError::Conflict);
            }
            let policy = current_policy(&tx, scope.project_id())?;
            if policy != *grant.policy() || grant.principal() != &policy.owner {
                return Err(StoreError::AuthorizationChanged);
            }
            if policy.require_sandbox && grant.boundary() != ExecutionBoundary::VerifiedSandbox {
                return Err(StoreError::AuthorizationChanged);
            }
            let (attempts, limit): (i64, i64) = tx.query_row(
                "SELECT (SELECT count(*) FROM attempts WHERE run_id=?1),max_builder_attempts FROM runs WHERE run_id=?1",
                [scope.run_id().as_str()], |r| Ok((r.get(0)?, r.get(1)?))).map_err(db)?;
            if attempts >= limit { return Err(StoreError::AttemptLimitExceeded); }
            let new_fence = expected_fence.checked_add(1).ok_or_else(|| invalid("fence exhausted"))?;
            if grant.reserved_tokens() > policy.attempt_token_limit
                || !policy.allowed_engines.contains(grant.engine())
            {
                return Err(StoreError::AuthorizationChanged);
            }
            if view
                .charged_tokens
                .checked_add(grant.reserved_tokens())
                .is_none_or(|total| total > view.token_limit.min(policy.run_token_limit))
            {
                return Err(StoreError::BudgetExceeded);
            }
            let changed = tx
                .execute(
                    sql::START_RUN,
                    params![
                        scope.run_id().as_str(),
                        number(expected_revision)?,
                        number(expected_fence)?
                    ],
                )
                .map_err(db)?;
            if changed != 1 {
                return Err(StoreError::Conflict);
            }
            require_one(tx.execute(
                sql::START_STEP,
                params![scope.step_id().as_str(), scope.run_id().as_str()],
            )
            .map_err(db)?)?;
            require_one(tx.execute(
                sql::INSERT_ATTEMPT,
                params![
                    scope.attempt_id().as_str(),
                    scope.run_id().as_str(),
                    scope.step_id().as_str(),
                    grant.engine().as_str(),
                    number(new_fence)?
                ],
            )
            .map_err(db)?)?;
            let boundary = match grant.boundary() {
                ExecutionBoundary::Synthetic => "synthetic",
                ExecutionBoundary::UserProcess => "user_process",
                ExecutionBoundary::VerifiedSandbox => "verified_sandbox",
            };
            require_one(tx.execute("INSERT INTO attempt_authorizations(attempt_id,policy_digest,principal,boundary) VALUES(?1,?2,?3,?4)", params![scope.attempt_id().as_str(), policy.digest.as_str(), grant.principal().as_str(), boundary]).map_err(db)?)?;
            // Reservation identity is deliberately the globally unique attempt
            // identity; a replay cannot allocate or dispatch this attempt twice.
            require_one(tx.execute(
                sql::RESERVE_BUDGET,
                params![
                    scope.attempt_id().as_str(),
                    scope.run_id().as_str(),
                    scope.step_id().as_str(),
                    number(grant.reserved_tokens())?
                ],
            )
            .map_err(db)?)?;
            append_event(
                &tx,
                scope.run_id(),
                "attempt_reserved",
                json!({
                    "attempt_id": scope.attempt_id().as_str(),
                    "engine": grant.engine().as_str(),
                    "reserved_tokens": grant.reserved_tokens(),
                    "policy_digest": policy.digest.as_str()
                }),
            )?;
            tx.commit().map_err(db)?;
            Ok(AttemptLease::from_store(scope.clone(), expected_revision + 1, new_fence))
        })
    }
    pub(super) fn load_attempt_lease_tx(
        &self,
        scope: &ExecutionScope,
    ) -> BoxFuture<'_, Result<AttemptLease, StoreError>> {
        let scope = scope.clone();
        self.perform(move |connection| {
            let tx = connection.transaction().map_err(db)?;
            let view = run_view(&tx, scope.run_id())?;
            let lease = AttemptLease::from_store(scope, view.revision, view.fence);
            assert_lease(&tx, &lease, PersistedRunState::Running)?;
            tx.commit().map_err(db)?;
            Ok(lease)
        })
    }
    pub(super) fn inspect_dispatch_tx(
        &self,
        lease: &AttemptLease,
    ) -> BoxFuture<'_, Result<DispatchStatus, StoreError>> {
        let lease = lease.clone();
        self.perform(move |connection| {
            let tx = connection.transaction().map_err(db)?;
            assert_lease(&tx, &lease, PersistedRunState::Running)?;
            let claimed: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM dispatch_claims WHERE attempt_id=?1)",
                    [lease.scope().attempt_id().as_str()],
                    |row| row.get(0),
                )
                .map_err(db)?;
            tx.commit().map_err(db)?;
            Ok(if claimed {
                DispatchStatus::Claimed
            } else {
                DispatchStatus::Reserved
            })
        })
    }
    pub(super) fn claim_dispatch_tx(
        &self,
        lease: &AttemptLease,
        binding: &SessionScope,
    ) -> BoxFuture<'_, Result<ExecutionBoundary, StoreError>> {
        let lease = lease.clone();
        let binding = binding.clone();
        self.perform(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(db)?;
            assert_lease(&tx, &lease, PersistedRunState::Running)?;
            let policy = current_policy(&tx, lease.scope().project_id())?;
            if binding.project_id != *lease.scope().project_id() || binding.policy_digest != policy.digest || !policy.allowed_engines.contains(&binding.engine_id) {
                return Err(StoreError::AuthorizationChanged);
            }
            let stored_boundary: String = tx.query_row("SELECT boundary FROM attempt_authorizations WHERE attempt_id=?1", [lease.scope().attempt_id().as_str()], |r| r.get(0)).map_err(db)?;
            let boundary = match stored_boundary.as_str() {
                "synthetic" => ExecutionBoundary::Synthetic,
                "user_process" => ExecutionBoundary::UserProcess,
                "verified_sandbox" => ExecutionBoundary::VerifiedSandbox,
                _ => return Err(invalid("invalid stored execution boundary")),
            };
            if policy.require_sandbox && boundary != ExecutionBoundary::VerifiedSandbox { return Err(StoreError::AuthorizationChanged); }
            // S1.1 has no native supervisor. Never mint an OS execution permit
            // on a caller's unverified assertion that a sandbox is available.
            if boundary != ExecutionBoundary::Synthetic {
                return Err(invalid("native dispatch is disabled until M1 supervisor conformance"));
            }
            let role = match binding.role {
                harness_domain::policy::Role::Builder => "builder",
                _ => return Err(invalid("implementation dispatch requires builder role")),
            };
            require_one(tx.execute("INSERT INTO dispatch_claims(attempt_id,engine_id,auth_profile,workspace_id,engine_version,role,policy_digest) VALUES(?1,?2,?3,?4,?5,?6,?7)", params![lease.scope().attempt_id().as_str(), binding.engine_id.as_str(), binding.auth_profile, binding.workspace_id, binding.engine_version, role, binding.policy_digest.as_str()]).map_err(db)?)?;
            append_event(&tx, lease.scope().run_id(), "dispatch_claimed", json!({"attempt_id":lease.scope().attempt_id().as_str(), "fence":lease.fence()}))?;
            tx.commit().map_err(db)?;
            Ok(boundary)
        })
    }
    pub(super) fn freeze_candidate_tx(
        &self,
        lease: AttemptLease,
        candidate: Candidate,
        manifest: Vec<u8>,
        observed_builder_tokens: Option<u64>,
    ) -> BoxFuture<'_, Result<RunView, StoreError>> {
        self.perform(move |connection| {
            if candidate.scope() != lease.scope()
                || digest_bytes(&manifest)? != *candidate.manifest_digest()
            {
                return Err(invalid("candidate scope or manifest digest mismatch"));
            }
            let manifest_text = String::from_utf8(manifest).map_err(invalid)?;
            let _: serde_json::Value = serde_json::from_str(&manifest_text).map_err(invalid)?;
            let tx = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(db)?;
            let view = assert_lease(&tx, &lease, PersistedRunState::Running)?;
            let boundary: String = tx
                .query_row(
                    "SELECT boundary FROM attempt_authorizations WHERE attempt_id=?1",
                    [lease.scope().attempt_id().as_str()],
                    |r| r.get(0),
                )
                .map_err(db)?;
            if boundary != "synthetic" {
                let tokens = super::native::assert_native_terminal(&tx, lease.scope().attempt_id().as_str(), "builder")?;
                let effect: String = tx.query_row("SELECT effect_digest FROM native_operations WHERE attempt_id=?1 AND role='builder'", [lease.scope().attempt_id().as_str()], |row| row.get(0)).map_err(db)?;
                if observed_builder_tokens != Some(tokens) || effect != candidate.manifest_digest().as_str() {
                    return Err(invalid("native candidate or usage does not match trusted terminal receipt"));
                }
            }
            let claimed: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM dispatch_claims WHERE attempt_id=?1)",
                    [lease.scope().attempt_id().as_str()],
                    |row| row.get(0),
                )
                .map_err(db)?;
            if !claimed {
                return Err(StoreError::Conflict);
            }
            if candidate.contract_digest() != &view.contract_digest {
                return Err(invalid("candidate contract mismatch"));
            }
            let stored: String = tx
                .query_row(
                    sql::SELECT_CONTRACT_DOCUMENT,
                    [view.contract_digest.as_str()],
                    |r| r.get(0),
                )
                .map_err(db)?;
            let frozen_contract = parse_contract(stored.as_bytes())?;
            if !candidate.matches_contract(&frozen_contract) {
                return Err(invalid("candidate contract identity mismatch"));
            }
            let changed = tx
                .execute(sql::COMPLETE_ATTEMPT, [lease.scope().attempt_id().as_str()])
                .map_err(db)?;
            if changed != 1 {
                return Err(StoreError::Conflict);
            }
            require_one(
                tx.execute(
                    sql::INSERT_CANDIDATE,
                    params![
                        candidate.id().as_str(),
                        lease.scope().run_id().as_str(),
                        lease.scope().step_id().as_str(),
                        lease.scope().attempt_id().as_str(),
                        candidate.contract_digest().as_str(),
                        candidate.manifest_digest().as_str(),
                        manifest_text
                    ],
                )
                .map_err(db)?,
            )?;
            settle_budget(&tx, &lease, observed_builder_tokens, false)?;
            require_one(
                tx.execute(
                    sql::AWAIT_VERIFICATION,
                    params![
                        candidate.id().as_str(),
                        lease.scope().run_id().as_str(),
                        number(lease.revision())?,
                        number(lease.fence())?
                    ],
                )
                .map_err(db)?,
            )?;
            require_one(
                tx.execute(
                    sql::COMPLETE_STEP,
                    params![
                        lease.scope().step_id().as_str(),
                        lease.scope().run_id().as_str()
                    ],
                )
                .map_err(db)?,
            )?;
            append_event(
                &tx,
                lease.scope().run_id(),
                "candidate_frozen",
                json!({
                    "candidate_id": candidate.id().as_str(),
                    "manifest_digest": candidate.manifest_digest().as_str()
                }),
            )?;
            let result = run_view(&tx, lease.scope().run_id())?;
            tx.commit().map_err(db)?;
            Ok(result)
        })
    }
}
