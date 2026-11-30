//! Verification reservation and evidence/decision transactions.
use super::queries as sql;
use super::recovery::cause_name;
use super::*;
use serde_json::json;

impl SqliteStore {
    pub(super) fn load_verification_lease_tx(
        &self,
        run: &RunId,
        id: &VerificationId,
    ) -> BoxFuture<'_, Result<VerificationLease, StoreError>> {
        let run = run.clone();
        let id = id.clone();
        self.perform(move |connection| {
            let tx = connection.transaction().map_err(db)?;
            let view = run_view(&tx, &run)?;
            let (candidate, verifier): (String, String) = tx.query_row("SELECT candidate_id,verifier_execution_id FROM verification_runs WHERE verification_id=?1 AND run_id=?2 AND state='running'",params![id.as_str(),run.as_str()],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(db)?.ok_or(StoreError::NotFound)?;
            let lease = VerificationLease::from_store(VerificationProvenance { verification_id: id, verifier_execution_id: InvocationId::new(verifier).map_err(invalid)? }, run, CandidateId::new(candidate).map_err(invalid)?, view.revision, view.fence);
            assert_verification(&tx,&lease)?;
            tx.commit().map_err(db)?;
            Ok(lease)
        })
    }
    pub(super) fn begin_verification_tx(
        &self,
        principal: &AuthenticatedPrincipal,
        run: &RunId,
        expected_revision: u64,
        request: VerificationRequest,
        start: VerificationStart<'_>,
    ) -> BoxFuture<'_, Result<VerificationLease, StoreError>> {
        let principal = principal.clone();
        let run = run.clone();
        let claim_inputs = match start {
            VerificationStart::ReserveOnly => None,
            VerificationStart::Claim {
                candidate,
                contract,
            } => Some(((*candidate).clone(), (*contract).clone())),
        };
        self.perform(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(db)?;
            let view = run_view(&tx, &run)?;
            if view.revision != expected_revision || view.current_candidate.as_ref() != Some(&request.candidate_id) || !matches!(view.state, PersistedRunState::AwaitingVerification | PersistedRunState::Blocked) {
                return Err(StoreError::Conflict);
            }
            let policy = current_policy(&tx, view.scope.project_id())?;
            let profile_allowed = match request.verifier_profile.as_str() {
                "synthetic" => !policy.require_sandbox,
                "native-checker-controlled" => !policy.require_sandbox && claim_inputs.is_none(),
                "native-checker-isolated" => claim_inputs.is_none(),
                _ => false,
            };
            if policy.owner != *principal.id() || !profile_allowed {
                return Err(StoreError::AuthorizationChanged);
            }
            let builder_boundary: String = tx.query_row("SELECT z.boundary FROM candidates c JOIN attempt_authorizations z ON z.attempt_id=c.attempt_id WHERE c.candidate_id=?1", [request.candidate_id.as_str()], |row| row.get(0)).map_err(db)?;
            if (builder_boundary != "synthetic" && request.verifier_profile == "synthetic")
                || (builder_boundary == "verified_sandbox" && request.verifier_profile != "native-checker-isolated") {
                return Err(StoreError::AuthorizationDenied("native candidate requires independent native checker profile"));
            }
            if request.reserved_tokens > policy.attempt_token_limit || view.charged_tokens.checked_add(request.reserved_tokens).is_none_or(|total| total > view.token_limit.min(policy.run_token_limit)) {
                return Err(StoreError::BudgetExceeded);
            }
            require_one(tx.execute(sql::TRANSITION_RUN, params!["awaiting_verification",run.as_str(),number(view.revision)?,number(view.fence)?]).map_err(db)?)?;
            require_one(tx.execute("INSERT INTO verification_runs(verification_id,candidate_id,run_id,contract_digest,verifier_execution_id,verifier_profile,policy_digest,state,reserved_tokens,budget_state) VALUES(?1,?2,?3,?4,?5,?6,?7,'running',?8,'held')", params![request.id.as_str(),request.candidate_id.as_str(),run.as_str(),view.contract_digest.as_str(),request.verifier_execution_id.as_str(),request.verifier_profile,policy.digest.as_str(),number(request.reserved_tokens)?]).map_err(db)?)?;
            let lease = VerificationLease::from_store(VerificationProvenance { verification_id: request.id, verifier_execution_id: request.verifier_execution_id },run,request.candidate_id,view.revision+1,view.fence);
            let event_kind = if let Some((candidate, contract)) = claim_inputs {
                claim_verification(&tx, &principal, &lease, &candidate, &contract)?;
                "verification_reserved_and_claimed"
            } else {
                "verification_reserved"
            };
            // One journal record describes the whole committed transition. The
            // claim and reservation remain separately queryable immutable facts.
            append_event(&tx, lease.run_id(), event_kind, json!({"verification_id":lease.id().as_str(),"candidate_id":lease.candidate_id().as_str(),"reserved_tokens":request.reserved_tokens,"fence":lease.fence()}))?;
            tx.commit().map_err(db)?;
            Ok(lease)
        })
    }
    pub(super) fn claim_verification_dispatch_tx(
        &self,
        principal: &AuthenticatedPrincipal,
        lease: &VerificationLease,
        candidate: &Candidate,
        contract: &AcceptanceContract,
    ) -> BoxFuture<'_, Result<(), StoreError>> {
        let principal = principal.clone();
        let lease = lease.clone();
        let candidate = candidate.clone();
        let contract = contract.clone();
        self.perform(move |connection| {
            let tx = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(db)?;
            claim_verification(&tx, &principal, &lease, &candidate, &contract)?;
            append_event(
                &tx,
                lease.run_id(),
                "verification_dispatch_claimed",
                json!({"verification_id":lease.id().as_str(),"fence":lease.fence()}),
            )?;
            tx.commit().map_err(db)?;
            Ok(())
        })
    }
    pub(super) fn inspect_verification_dispatch_tx(
        &self,
        lease: &VerificationLease,
    ) -> BoxFuture<'_, Result<DispatchStatus, StoreError>> {
        let lease = lease.clone();
        self.perform(move |connection| {
            let tx = connection.transaction().map_err(db)?;
            assert_verification(&tx, &lease)?;
            let claimed: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM verification_dispatch_claims WHERE verification_id=?1)", [lease.id().as_str()], |row| row.get(0)).map_err(db)?;
            tx.commit().map_err(db)?;
            Ok(if claimed { DispatchStatus::Claimed } else { DispatchStatus::Reserved })
        })
    }
    pub(super) fn abandon_unclaimed_verification_tx(
        &self,
        principal: &AuthenticatedPrincipal,
        lease: VerificationLease,
        reason: String,
    ) -> BoxFuture<'_, Result<RunView, StoreError>> {
        let principal = principal.clone();
        self.perform(move |connection| {
            if reason.trim().is_empty() || reason.len() > 2048 {
                return Err(invalid("abandonment requires a bounded reason"));
            }
            let tx = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(db)?;
            let view = assert_verification(&tx, &lease)?;
            let policy = current_policy(&tx, view.scope.project_id())?;
            if policy.owner != *principal.id() {
                return Err(StoreError::AuthorizationChanged);
            }
            // The trigger enforces no prior claim in this same transaction. A
            // claim racing with this command must lose or make abandonment fail.
            require_one(
                tx.execute(
                    sql::ABANDON_VERIFICATION,
                    params![
                        lease.id().as_str(),
                        number(lease.revision())?,
                        number(lease.fence())?,
                        principal.id().as_str(),
                        policy.digest.as_str(),
                        reason
                    ],
                )
                .map_err(db)?,
            )?;
            finish_verification(
                &tx,
                &lease,
                "inconclusive",
                "blocked",
                Some(0),
                false,
                json!({"reason":"abandoned before claim"}),
            )?;
            let result = run_view(&tx, lease.run_id())?;
            tx.commit().map_err(db)?;
            Ok(result)
        })
    }
    pub(super) fn interrupt_verification_tx(
        &self,
        lease: VerificationLease,
        failure: Failure,
        observed_tokens: Option<u64>,
    ) -> BoxFuture<'_, Result<RunView, StoreError>> {
        self.perform(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(db)?;
            assert_verification(&tx, &lease)?;
            assert_verification_claim(&tx, &lease)?;
            let unknown = matches!(failure.certainty(), EffectCertainty::Partial | EffectCertainty::Unknown);
            finish_verification(&tx,&lease,if unknown {"outcome_unknown"} else {"inconclusive"},if unknown {"outcome_unknown"} else {"blocked"},observed_tokens,unknown,json!({"cause":cause_name(failure.cause()),"recovery":if unknown {"reconcile"} else {"retry_verification"}}))?;
            let view = run_view(&tx,lease.run_id())?;
            tx.commit().map_err(db)?;
            Ok(view)
        })
    }
    pub(super) fn commit_verification_tx(
        &self,
        lease: VerificationLease,
        commit: VerificationCommit,
        observed_tokens: Option<u64>,
    ) -> BoxFuture<'_, Result<RunView, StoreError>> {
        self.perform(move |connection| commit_checks(connection, lease, commit, observed_tokens))
    }
}

// Called inside the same write transaction for immediate dispatch, or in a
// separate transaction for queued work. No external I/O is allowed here.
fn claim_verification(
    connection: &Connection,
    principal: &AuthenticatedPrincipal,
    lease: &VerificationLease,
    candidate: &Candidate,
    contract: &AcceptanceContract,
) -> Result<(), StoreError> {
    let canonical = contract_bytes(contract)?;
    if digest_bytes(&canonical)? != *contract.digest() {
        return Err(invalid("untrusted contract digest"));
    }
    let view = assert_candidate_binding(connection, lease, candidate, contract, &canonical)?;
    let policy = current_policy(connection, view.scope.project_id())?;
    if policy.owner != *principal.id() || policy.require_sandbox {
        return Err(StoreError::AuthorizationChanged);
    }
    let (reserved_policy, profile): (String, String) = connection
        .query_row(
            "SELECT policy_digest,verifier_profile FROM verification_runs WHERE verification_id=?1",
            [lease.id().as_str()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(db)?;
    if reserved_policy != policy.digest.as_str() || profile != "synthetic" {
        return Err(StoreError::AuthorizationChanged);
    }
    require_one(
        connection
            .execute(
                sql::CLAIM_VERIFICATION,
                params![
                    lease.id().as_str(),
                    number(lease.revision())?,
                    number(lease.fence())?,
                    principal.id().as_str(),
                    policy.digest.as_str()
                ],
            )
            .map_err(db)?,
    )?;
    Ok(())
}

fn commit_checks(
    connection: &mut Connection,
    lease: VerificationLease,
    commit: VerificationCommit,
    observed_tokens: Option<u64>,
) -> Result<RunView, StoreError> {
    if commit.provenance() != lease.provenance()
        || commit.candidate().id() != lease.candidate_id()
        || commit.candidate().scope().run_id() != lease.run_id()
    {
        return Err(invalid("verification scope mismatch"));
    }
    let canonical = contract_bytes(commit.contract())?;
    if digest_bytes(&canonical)? != *commit.contract().digest() {
        return Err(invalid("untrusted contract digest"));
    }
    for collected in commit.collected() {
        if digest_bytes(collected.bytes())? != *collected.evidence().artifact_digest()
            || collected.bytes().len() as u64 != collected.evidence().artifact_bytes()
        {
            return Err(invalid("artifact bytes do not match receipt"));
        }
    }
    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db)?;
    let view = assert_candidate_binding(
        &tx,
        &lease,
        commit.candidate(),
        commit.contract(),
        &canonical,
    )?;
    assert_verification_claim(&tx, &lease)?;
    let profile: String = tx
        .query_row(
            "SELECT verifier_profile FROM verification_runs WHERE verification_id=?1",
            [lease.id().as_str()],
            |row| row.get(0),
        )
        .map_err(db)?;
    if profile != "synthetic" {
        let tokens =
            super::native::assert_native_terminal(&tx, lease.id().as_str(), "verification")?;
        let effect: String = tx.query_row("SELECT effect_digest FROM native_operations WHERE verification_id=?1 AND role='verification'", [lease.id().as_str()], |row| row.get(0)).map_err(db)?;
        if observed_tokens != Some(tokens)
            || crate::records::native_verification_digest(&commit)?.as_str() != effect
        {
            return Err(invalid(
                "verification batch or usage differs from native collector receipt",
            ));
        }
    }
    let current = current_policy(&tx, view.scope.project_id())?;
    let verification_policy: String = tx
        .query_row(
            "SELECT policy_digest FROM verification_runs WHERE verification_id=?1",
            [lease.id().as_str()],
            |row| row.get(0),
        )
        .map_err(db)?;
    if current.digest.as_str() != verification_policy {
        // A completed checker under a revoked policy is not a new final decision.
        // Retain the reservation and attempt history; reauthorize the next QA.
        finish_verification(
            &tx,
            &lease,
            "inconclusive",
            "blocked",
            observed_tokens,
            false,
            json!({"reason":"verification policy changed", "historical_policy": verification_policy, "current_policy": current.digest.as_str()}),
        )?;
        let result = run_view(&tx, lease.run_id())?;
        tx.commit().map_err(db)?;
        return Ok(result);
    }
    let decision = commit.decision();
    let accepted = decision.accepted();
    let repair = decision.gate().recovery_action() == Some(RecoveryAction::Repair);
    for collected in commit.collected() {
        let e = collected.evidence();
        let invocation = collected.invocation();
        if invocation.verification() != Some(lease.provenance()) {
            return Err(invalid("stale or unbound verifier invocation"));
        }
        let receipt = ArtifactReceipt::new(
            digest_bytes(collected.bytes())?,
            collected.bytes().len() as u64,
        );
        // Re-ingest against the exact frozen candidate/contract, even if a
        // different trusted caller assembled this batch in memory.
        VerifiedEvidence::validate(
            RawEvidence {
                id: e.id().clone(),
                scope: e.scope().clone(),
                invocation_id: e.invocation_id().clone(),
                candidate_id: e.candidate_id().clone(),
                candidate_digest: e.candidate_digest().clone(),
                contract_id: e.contract_id().clone(),
                contract_version: e.contract_version(),
                contract_digest: e.contract_digest().clone(),
                criterion_id: e.criterion_id().clone(),
                checker: e.checker().clone(),
                observed: e.observed().clone(),
                coverage: e.coverage().clone(),
                artifact_digest: e.artifact_digest().clone(),
            },
            invocation,
            &receipt,
            commit.candidate(),
            commit.contract(),
        )
        .map_err(invalid)?;
        tx.execute(
            sql::INSERT_ARTIFACT,
            params![
                e.artifact_digest().as_str(),
                number(e.artifact_bytes())?,
                collected.bytes()
            ],
        )
        .map_err(db)?;
        let saved: Vec<u8> = tx
            .query_row(
                sql::SELECT_ARTIFACT_CONTENT,
                [e.artifact_digest().as_str()],
                |r| r.get(0),
            )
            .map_err(db)?;
        if saved != collected.bytes() {
            return Err(invalid("artifact identity collision or corruption"));
        }
        require_one(tx.execute("INSERT INTO verification_observations(verification_id,evidence_id,invocation_id,criterion_id,artifact_digest,observation_json,coverage_json,checker_digest) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",params![lease.id().as_str(),e.id().as_str(),invocation.id().as_str(),e.criterion_id().as_str(),e.artifact_digest().as_str(),observed_json(e.observed())?,coverage_json(e.coverage())?,e.checker().digest().as_str()]).map_err(db)?)?;
        // Inconclusive attempts retain their own immutable observations but
        // do not occupy the one final acceptance-decision slot for candidate.
        if !accepted && !repair {
            continue;
        }
        require_one(
            tx.execute(
                sql::INSERT_INVOCATION,
                params![
                    invocation.id().as_str(),
                    e.candidate_id().as_str(),
                    e.scope().run_id().as_str(),
                    e.scope().step_id().as_str(),
                    e.scope().attempt_id().as_str(),
                    e.contract_digest().as_str(),
                    e.criterion_id().as_str(),
                    e.checker().verifier_id().as_str(),
                    e.checker().version(),
                    e.checker().digest().as_str(),
                    observed_json(e.observed())?,
                    coverage_json(e.coverage())?,
                    e.artifact_digest().as_str(),
                    lease.id().as_str()
                ],
            )
            .map_err(db)?,
        )?;
        let requirement = commit
            .contract()
            .requirement(e.criterion_id())
            .ok_or_else(|| invalid("unknown criterion"))?;
        let passed = requirement.expected().matches(e.observed())
            && e.coverage().contains_all(requirement.coverage());
        require_one(
            tx.execute(
                sql::INSERT_EVIDENCE,
                params![
                    e.id().as_str(),
                    e.invocation_id().as_str(),
                    e.candidate_id().as_str(),
                    e.contract_digest().as_str(),
                    e.criterion_id().as_str(),
                    e.artifact_digest().as_str(),
                    if passed { "passed" } else { "failed" }
                ],
            )
            .map_err(db)?,
        )?;
    }
    let failures: Vec<String> = decision
        .gate()
        .failures()
        .iter()
        .map(|f| format!("{f:?}"))
        .collect();
    let report = json!({"candidate_id":lease.candidate_id().as_str(),"verification_id":lease.id().as_str(),"failures":failures});
    if accepted || repair {
        require_one(
            tx.execute(
                sql::INSERT_DECISION,
                params![
                    decision.id().as_str(),
                    lease.run_id().as_str(),
                    commit.candidate().id().as_str(),
                    commit.contract().digest().as_str(),
                    if accepted { "accepted" } else { "rejected" },
                    serde_json::to_string(
                        &decision
                            .evidence_ids()
                            .iter()
                            .map(|id| id.as_str())
                            .collect::<Vec<_>>()
                    )
                    .map_err(invalid)?,
                    serde_json::to_string(&failures).map_err(invalid)?,
                    lease.id().as_str()
                ],
            )
            .map_err(db)?,
        )?;
    }
    finish_verification(
        &tx,
        &lease,
        if accepted {
            "accepted"
        } else if repair {
            "rejected"
        } else {
            "inconclusive"
        },
        if accepted {
            "accepted"
        } else if repair {
            "needs_repair"
        } else {
            "blocked"
        },
        observed_tokens,
        false,
        report,
    )?;
    if repair {
        require_one(
            tx.execute(
                sql::TRANSITION_SCOPED_STEP,
                params![
                    "retryable",
                    commit.candidate().scope().step_id().as_str(),
                    lease.run_id().as_str()
                ],
            )
            .map_err(db)?,
        )?;
    }
    let result = run_view(&tx, lease.run_id())?;
    tx.commit().map_err(db)?;
    Ok(result)
}

fn assert_verification(
    connection: &Connection,
    lease: &VerificationLease,
) -> Result<RunView, StoreError> {
    let view = run_view(connection, lease.run_id())?;
    if view.revision != lease.revision()
        || view.fence != lease.fence()
        || view.state != PersistedRunState::AwaitingVerification
        || view.current_candidate.as_ref() != Some(lease.candidate_id())
    {
        return Err(StoreError::Conflict);
    }
    let count: i64 = connection.query_row("SELECT count(*) FROM verification_runs WHERE verification_id=?1 AND run_id=?2 AND candidate_id=?3 AND verifier_execution_id=?4 AND state='running'",params![lease.id().as_str(),lease.run_id().as_str(),lease.candidate_id().as_str(),lease.provenance().verifier_execution_id.as_str()],|r|r.get(0)).map_err(db)?;
    if count != 1 {
        return Err(StoreError::Conflict);
    }
    Ok(view)
}

// Check persisted inputs before issuing a permit as well as before acceptance.
fn assert_candidate_binding(
    connection: &Connection,
    lease: &VerificationLease,
    candidate: &Candidate,
    contract: &AcceptanceContract,
    canonical: &[u8],
) -> Result<RunView, StoreError> {
    let view = assert_verification(connection, lease)?;
    if candidate.id() != lease.candidate_id()
        || view.current_candidate.as_ref() != Some(candidate.id())
        || view.contract_digest != *contract.digest()
        || !candidate.matches_contract(contract)
    {
        return Err(StoreError::Conflict);
    }
    let (stored_contract, stored_manifest, stored_run, stored_step, stored_attempt): (
        String,
        String,
        String,
        String,
        String,
    ) = connection
        .query_row(
            sql::SELECT_CANDIDATE_BINDING,
            [candidate.id().as_str()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .map_err(db)?;
    if stored_contract.as_bytes() != canonical
        || stored_manifest != candidate.manifest_digest().as_str()
        || stored_run != candidate.scope().run_id().as_str()
        || stored_step != candidate.scope().step_id().as_str()
        || stored_attempt != candidate.scope().attempt_id().as_str()
        || candidate.scope().run_scope() != &view.scope
    {
        return Err(invalid("stored candidate or contract differs"));
    }
    Ok(view)
}

fn assert_verification_claim(
    connection: &Connection,
    lease: &VerificationLease,
) -> Result<(), StoreError> {
    let claimed: bool = connection
        .query_row(
            sql::ASSERT_VERIFICATION_CLAIM,
            [lease.id().as_str()],
            |row| row.get(0),
        )
        .map_err(db)?;
    if !claimed {
        return Err(StoreError::Conflict);
    }
    Ok(())
}

fn finish_verification(
    connection: &Connection,
    lease: &VerificationLease,
    state: &str,
    run_state: &str,
    observed: Option<u64>,
    unknown: bool,
    report: serde_json::Value,
) -> Result<(), StoreError> {
    require_one(connection.execute("UPDATE verification_runs SET state=?1,observed_tokens=?2,budget_state=?3,report_json=?4 WHERE verification_id=?5 AND state='running'",params![state,observed.map(number).transpose()?,if unknown || observed.is_none(){"unknown"}else{"settled"},report.to_string(),lease.id().as_str()]).map_err(db)?)?;
    require_one(
        connection
            .execute(
                sql::TRANSITION_RUN,
                params![
                    run_state,
                    lease.run_id().as_str(),
                    number(lease.revision())?,
                    number(lease.fence())?
                ],
            )
            .map_err(db)?,
    )?;
    append_event(
        connection,
        lease.run_id(),
        if matches!(state, "accepted" | "rejected") {
            "acceptance_decided"
        } else {
            "verification_incomplete"
        },
        json!({"verification_id":lease.id().as_str(),"candidate_id":lease.candidate_id().as_str(),"state":state}),
    )
}
