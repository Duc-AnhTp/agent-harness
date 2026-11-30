use harness_domain::*;

fn digest(c: char) -> Digest {
    Digest::new(c.to_string().repeat(64)).unwrap()
}
fn coverage(targets: &[&str]) -> Coverage {
    Coverage::new(targets.iter().map(|s| (*s).to_owned())).unwrap()
}
fn checker() -> CheckerSpec {
    CheckerSpec::new(
        VerifierId::new("trusted-build").unwrap(),
        "1.0.0",
        digest('c'),
    )
    .unwrap()
}
fn requirement(name: &str, targets: &[&str]) -> Requirement {
    Requirement::new(
        CriterionId::new(name).unwrap(),
        "Required fixture build",
        checker(),
        ExpectedResult::ExitCode(0),
        coverage(targets),
    )
    .unwrap()
}
fn contract() -> AcceptanceContract {
    AcceptanceContract::new(
        ContractId::new("contract-1").unwrap(),
        1,
        digest('d'),
        [requirement("build", &["repo:fixture"])],
    )
    .unwrap()
}
fn active_task() -> Task {
    let mut task = Task::new(
        ProjectId::new("project").unwrap(),
        TaskId::new("task").unwrap(),
        1,
        contract(),
    )
    .unwrap();
    task.activate().unwrap();
    task
}
fn running_run() -> WorkflowRun {
    let mut run = WorkflowRun::new(RunId::new("run").unwrap(), &active_task()).unwrap();
    run.start().unwrap();
    run
}
fn scope() -> ExecutionScope {
    ExecutionScope::new(
        ProjectId::new("project").unwrap(),
        TaskId::new("task").unwrap(),
        1,
        RunId::new("run").unwrap(),
        StepExecutionId::new("build-step").unwrap(),
        AttemptId::new("attempt-1").unwrap(),
    )
    .unwrap()
}
fn candidate() -> Candidate {
    Candidate::new(
        CandidateId::new("candidate").unwrap(),
        scope(),
        digest('a'),
        contract().id().clone(),
        1,
        contract().digest().clone(),
    )
    .unwrap()
}
fn receipt_for(
    candidate: &Candidate,
    criterion: &Requirement,
    observed: ObservedResult,
    observed_coverage: Coverage,
) -> (RawEvidence, TrustedInvocation, ArtifactReceipt) {
    let id = InvocationId::new(format!("invocation-{}", criterion.criterion_id())).unwrap();
    let invocation = TrustedInvocation::completed(
        id.clone(),
        candidate.clone(),
        criterion.criterion_id().clone(),
        criterion.checker().clone(),
        observed.clone(),
        observed_coverage.clone(),
        digest('b'),
    );
    let raw = RawEvidence {
        id: EvidenceId::new(format!("evidence-{}", criterion.criterion_id())).unwrap(),
        scope: candidate.scope().clone(),
        invocation_id: id,
        candidate_id: candidate.id().clone(),
        candidate_digest: candidate.manifest_digest().clone(),
        contract_id: candidate.contract_id().clone(),
        contract_version: candidate.contract_version(),
        contract_digest: candidate.contract_digest().clone(),
        criterion_id: criterion.criterion_id().clone(),
        checker: criterion.checker().clone(),
        observed,
        coverage: observed_coverage,
        artifact_digest: digest('b'),
    };
    (raw, invocation, ArtifactReceipt::new(digest('b'), 42))
}
fn verified(observed: ObservedResult) -> VerifiedEvidence {
    let contract = contract();
    let candidate = candidate();
    let requirement = contract.requirements().next().unwrap();
    let (raw, invocation, artifact) = receipt_for(
        &candidate,
        requirement,
        observed,
        requirement.coverage().clone(),
    );
    VerifiedEvidence::validate(raw, &invocation, &artifact, &candidate, &contract).unwrap()
}

#[test]
fn task_definition_and_workflow_lifecycles_are_independent() {
    let mut task = active_task();
    let mut first = WorkflowRun::new(RunId::new("first").unwrap(), &task).unwrap();
    let second = WorkflowRun::new(RunId::new("second").unwrap(), &task).unwrap();
    first.start().unwrap();
    assert_eq!(first.status(), RunStatus::Running);
    assert_eq!(second.status(), RunStatus::Ready);
    assert_eq!(task.status(), TaskStatus::Active);
    task.archive().unwrap();
    assert!(WorkflowRun::new(RunId::new("third").unwrap(), &task).is_err());
    assert_eq!(first.contract(), task.contract());
    assert!(first.start().is_err());
}

#[test]
fn task_versions_and_scope_must_be_nonzero() {
    assert!(Task::new(
        ProjectId::new("p").unwrap(),
        TaskId::new("t").unwrap(),
        0,
        contract()
    )
    .is_err());
    assert!(ExecutionScope::new(
        ProjectId::new("p").unwrap(),
        TaskId::new("t").unwrap(),
        0,
        RunId::new("r").unwrap(),
        StepExecutionId::new("s").unwrap(),
        AttemptId::new("a").unwrap()
    )
    .is_err());
}

#[test]
fn step_retry_has_new_attempt_identity_and_cannot_reset_a_running_attempt() {
    let run = running_run();
    let mut step = StepExecution::new(StepExecutionId::new("build").unwrap(), &run).unwrap();
    let mut attempt = step
        .start_attempt(
            AttemptId::new("first").unwrap(),
            EngineId::new("fake").unwrap(),
        )
        .unwrap();
    assert_eq!(attempt.scope().run_id(), run.id());
    assert!(step
        .start_attempt(
            AttemptId::new("parallel").unwrap(),
            EngineId::new("fake").unwrap()
        )
        .is_err());
    attempt.start().unwrap();
    attempt
        .fail(Failure::new(
            FailureCause::Product,
            EffectCertainty::Confirmed,
            "compiler error",
        ))
        .unwrap();
    step.finish_attempt(&attempt).unwrap();
    assert_eq!(step.status(), StepStatus::Retryable);
    assert!(step
        .start_attempt(
            AttemptId::new("first").unwrap(),
            EngineId::new("fake").unwrap()
        )
        .is_err());
    let next = step
        .start_attempt(
            AttemptId::new("second").unwrap(),
            EngineId::new("fake").unwrap(),
        )
        .unwrap();
    assert_ne!(next.id(), attempt.id());
    assert_eq!(attempt.status(), AttemptStatus::Failed);
}

#[test]
fn unknown_outcome_cannot_be_repaired_or_retried_as_product_failure() {
    let mut run = running_run();
    let mut step = StepExecution::new(StepExecutionId::new("build").unwrap(), &run).unwrap();
    let mut attempt = step
        .start_attempt(
            AttemptId::new("first").unwrap(),
            EngineId::new("fake").unwrap(),
        )
        .unwrap();
    let failure = Failure::new(
        FailureCause::Infrastructure,
        EffectCertainty::Unknown,
        "lost ACK",
    );
    let owner = run.bind_attempt(&attempt, 0).unwrap();
    attempt.start().unwrap();
    attempt.fail(failure.clone()).unwrap();
    step.finish_attempt(&attempt).unwrap();
    assert_eq!(step.status(), StepStatus::OutcomeUnknown);
    assert!(step
        .start_attempt(
            AttemptId::new("second").unwrap(),
            EngineId::new("fake").unwrap()
        )
        .is_err());
    run.record_failure(&owner, failure).unwrap();
    assert_eq!(run.status(), RunStatus::OutcomeUnknown);
    assert!(run.begin_repair().is_err());
}

#[test]
fn cancellation_request_is_not_a_success_or_termination_acknowledgement() {
    let mut step =
        StepExecution::new(StepExecutionId::new("build").unwrap(), &running_run()).unwrap();
    let mut attempt = step
        .start_attempt(
            AttemptId::new("first").unwrap(),
            EngineId::new("fake").unwrap(),
        )
        .unwrap();
    attempt.start().unwrap();
    attempt.request_cancel().unwrap();
    assert!(attempt.succeed().is_err());
    assert!(step.finish_attempt(&attempt).is_err());
    attempt
        .confirm_cancelled(EffectCertainty::NoEffect)
        .unwrap();
    step.finish_attempt(&attempt).unwrap();
    assert_eq!(step.status(), StepStatus::Cancelled);
    assert!(attempt.succeed().is_err());
}

#[test]
fn successful_evidence_and_decision_bind_to_exact_candidate() {
    let mut run = running_run();
    let candidate = candidate();
    let mut step = StepExecution::new(StepExecutionId::new("build-step").unwrap(), &run).unwrap();
    let mut attempt = step
        .start_attempt(
            AttemptId::new("attempt-1").unwrap(),
            EngineId::new("fake").unwrap(),
        )
        .unwrap();
    let owner = run.bind_attempt(&attempt, 0).unwrap();
    assert!(run
        .await_verification(&owner, candidate.clone(), &attempt)
        .is_err());
    attempt.start().unwrap();
    attempt.succeed().unwrap();
    run.await_verification(&owner, candidate.clone(), &attempt)
        .unwrap();
    let evidence = verified(ObservedResult::ExitCode(0));
    let decision = AcceptanceDecision::new(
        DecisionId::new("decision").unwrap(),
        run.contract(),
        &candidate,
        &[evidence],
    );
    assert!(decision.accepted());
    run.apply_decision(&decision).unwrap();
    assert_eq!(run.status(), RunStatus::Accepted);
    assert!(run.apply_decision(&decision).is_err());
    assert!(run.begin_repair().is_err());
}

#[test]
fn claimed_pass_cannot_override_trusted_checker_failure() {
    let contract = contract();
    let candidate = candidate();
    let requirement = contract.requirements().next().unwrap();
    let (mut raw, invocation, artifact) = receipt_for(
        &candidate,
        requirement,
        ObservedResult::ExitCode(1),
        requirement.coverage().clone(),
    );
    raw.observed = ObservedResult::ExitCode(0);
    assert_eq!(
        VerifiedEvidence::validate(raw, &invocation, &artifact, &candidate, &contract),
        Err(EvidenceError::ResultMismatch)
    );
}

#[test]
fn artifact_digest_is_checked_against_actual_ingestion_receipt() {
    let contract = contract();
    let candidate = candidate();
    let requirement = contract.requirements().next().unwrap();
    let (raw, invocation, _) = receipt_for(
        &candidate,
        requirement,
        ObservedResult::ExitCode(0),
        requirement.coverage().clone(),
    );
    let different_bytes = ArtifactReceipt::new(digest('e'), 42);
    assert_eq!(
        VerifiedEvidence::validate(raw, &invocation, &different_bytes, &candidate, &contract),
        Err(EvidenceError::ArtifactMismatch)
    );
}

#[test]
fn mismatched_run_attempt_and_candidate_claims_are_rejected_before_gate() {
    let contract = contract();
    let candidate = candidate();
    let requirement = contract.requirements().next().unwrap();
    let (raw, invocation, artifact) = receipt_for(
        &candidate,
        requirement,
        ObservedResult::ExitCode(0),
        requirement.coverage().clone(),
    );
    let mut foreign_scope = raw.clone();
    foreign_scope.scope = ExecutionScope::new(
        ProjectId::new("other-project").unwrap(),
        TaskId::new("task").unwrap(),
        1,
        RunId::new("run").unwrap(),
        StepExecutionId::new("build-step").unwrap(),
        AttemptId::new("attempt-1").unwrap(),
    )
    .unwrap();
    assert_eq!(
        VerifiedEvidence::validate(foreign_scope, &invocation, &artifact, &candidate, &contract),
        Err(EvidenceError::WrongScope)
    );
    let mut foreign_candidate = raw.clone();
    foreign_candidate.candidate_digest = digest('f');
    assert_eq!(
        VerifiedEvidence::validate(
            foreign_candidate,
            &invocation,
            &artifact,
            &candidate,
            &contract
        ),
        Err(EvidenceError::WrongCandidate)
    );
    let mut wrong_invocation = raw;
    wrong_invocation.invocation_id = InvocationId::new("unrecorded").unwrap();
    assert_eq!(
        VerifiedEvidence::validate(
            wrong_invocation,
            &invocation,
            &artifact,
            &candidate,
            &contract
        ),
        Err(EvidenceError::WrongInvocation)
    );
}

#[test]
fn checker_version_and_contract_version_cannot_drift() {
    let contract = contract();
    let candidate = candidate();
    let requirement = contract.requirements().next().unwrap();
    let (raw, invocation, artifact) = receipt_for(
        &candidate,
        requirement,
        ObservedResult::ExitCode(0),
        requirement.coverage().clone(),
    );
    let mut wrong_checker = raw.clone();
    wrong_checker.checker = CheckerSpec::new(
        requirement.checker().verifier_id().clone(),
        "2.0.0",
        digest('c'),
    )
    .unwrap();
    assert_eq!(
        VerifiedEvidence::validate(wrong_checker, &invocation, &artifact, &candidate, &contract),
        Err(EvidenceError::WrongChecker)
    );
    let mut wrong_contract = raw;
    wrong_contract.contract_version += 1;
    assert_eq!(
        VerifiedEvidence::validate(
            wrong_contract,
            &invocation,
            &artifact,
            &candidate,
            &contract
        ),
        Err(EvidenceError::WrongContract)
    );
}

#[test]
fn valid_provenance_does_not_make_skipped_failed_or_error_results_pass() {
    for observed in [
        ObservedResult::ExitCode(1),
        ObservedResult::Skipped,
        ObservedResult::Error("runner unavailable".into()),
    ] {
        let evidence = verified(observed);
        let gate = contract().evaluate(&candidate(), &[evidence]);
        assert!(!gate.passed());
        assert!(gate.failures().iter().any(|f| matches!(
            f,
            GateFailure::UnexpectedResult(_)
                | GateFailure::Skipped(_)
                | GateFailure::CheckerError(_)
        )));
    }
}

#[test]
fn coverage_is_evaluated_separately_from_exit_zero() {
    let contract = contract();
    let candidate = candidate();
    let requirement = contract.requirements().next().unwrap();
    let (raw, invocation, artifact) = receipt_for(
        &candidate,
        requirement,
        ObservedResult::ExitCode(0),
        coverage(&["unrelated:target"]),
    );
    let evidence =
        VerifiedEvidence::validate(raw, &invocation, &artifact, &candidate, &contract).unwrap();
    let gate = contract.evaluate(&candidate, &[evidence]);
    assert!(gate
        .failures()
        .iter()
        .any(|f| matches!(f, GateFailure::InsufficientCoverage(_))));
}

#[test]
fn missing_and_duplicate_evidence_fail_gate() {
    assert!(!contract().evaluate(&candidate(), &[]).passed());
    let evidence = verified(ObservedResult::ExitCode(0));
    assert!(!contract()
        .evaluate(&candidate(), &[evidence.clone(), evidence])
        .passed());
}

#[test]
fn uncontracted_criterion_and_fabricated_coverage_are_rejected() {
    let contract = contract();
    let candidate = candidate();
    let requirement = contract.requirements().next().unwrap();
    let (raw, invocation, artifact) = receipt_for(
        &candidate,
        requirement,
        ObservedResult::ExitCode(0),
        requirement.coverage().clone(),
    );
    let mut extra = raw.clone();
    extra.criterion_id = CriterionId::new("optional-not-authorized").unwrap();
    assert_eq!(
        VerifiedEvidence::validate(extra, &invocation, &artifact, &candidate, &contract),
        Err(EvidenceError::UnknownCriterion)
    );
    let mut fabricated = raw;
    fabricated.coverage = coverage(&["everything"]);
    assert_eq!(
        VerifiedEvidence::validate(fabricated, &invocation, &artifact, &candidate, &contract),
        Err(EvidenceError::CoverageMismatch)
    );
}

#[test]
fn contract_rejects_vacuous_coverage_and_duplicate_criteria() {
    assert!(Coverage::new(Vec::new()).is_err());
    assert!(Coverage::new(vec!["unit".into(), "unit".into()]).is_err());
    assert!(
        AcceptanceContract::new(ContractId::new("c").unwrap(), 1, digest('a'), Vec::new()).is_err()
    );
    let criterion = requirement("build", &["repo:fixture"]);
    assert!(AcceptanceContract::new(
        ContractId::new("c").unwrap(),
        1,
        digest('a'),
        [criterion.clone(), criterion]
    )
    .is_err());
}

#[test]
fn identity_and_digest_encoding_are_strict() {
    for bad in ["", " spaced ", "line\nbreak"] {
        assert!(AttemptId::new(bad).is_err());
    }
    for bad in [
        "",
        "sha256:synthetic",
        &"a".repeat(63),
        &"G".repeat(64),
        &"A".repeat(64),
    ] {
        assert!(Digest::new(bad).is_err());
    }
    assert!(Digest::new("0123456789abcdef".repeat(4)).is_ok());
}

#[test]
fn cause_and_effect_certainty_drive_conservative_recovery() {
    use FailureCause::*;
    for cause in [
        Product,
        Authentication,
        Quota,
        Infrastructure,
        Protocol,
        Policy,
        Timeout,
        Cancelled,
        Conflict,
    ] {
        for certainty in [EffectCertainty::Partial, EffectCertainty::Unknown] {
            assert_eq!(
                Failure::new(cause, certainty, "lost outcome").recovery_action(),
                RecoveryAction::Reconcile
            );
        }
    }
    assert_eq!(
        Failure::new(Infrastructure, EffectCertainty::NoEffect, "not dispatched").recovery_action(),
        RecoveryAction::RetryAfterBackoff
    );
    assert_eq!(
        Failure::new(
            Infrastructure,
            EffectCertainty::Confirmed,
            "changed outside world"
        )
        .recovery_action(),
        RecoveryAction::Blocked
    );
    assert_eq!(
        Failure::new(Authentication, EffectCertainty::NoEffect, "expired").recovery_action(),
        RecoveryAction::WaitForCredentials
    );
    assert_eq!(
        Failure::new(Quota, EffectCertainty::NoEffect, "limited").recovery_action(),
        RecoveryAction::WaitForQuota
    );
    assert_eq!(
        Failure::new(Product, EffectCertainty::Confirmed, "compile failed").recovery_action(),
        RecoveryAction::Repair
    );
}

#[test]
fn stopping_process_does_not_resolve_unknown_external_effects() {
    let mut step =
        StepExecution::new(StepExecutionId::new("build").unwrap(), &running_run()).unwrap();
    let mut attempt = step
        .start_attempt(
            AttemptId::new("first").unwrap(),
            EngineId::new("fake").unwrap(),
        )
        .unwrap();
    assert!(attempt
        .fail(Failure::new(
            FailureCause::Infrastructure,
            EffectCertainty::Unknown,
            "impossible before dispatch"
        ))
        .is_err());
    attempt.start().unwrap();
    attempt.request_cancel().unwrap();
    attempt.confirm_cancelled(EffectCertainty::Unknown).unwrap();
    step.finish_attempt(&attempt).unwrap();
    assert_eq!(step.status(), StepStatus::OutcomeUnknown);
    assert_eq!(
        attempt.failure().unwrap().certainty(),
        EffectCertainty::Unknown
    );
}

#[test]
fn frozen_candidate_must_match_completed_attempt_scope() {
    let mut run = running_run();
    let mut step = StepExecution::new(StepExecutionId::new("build-step").unwrap(), &run).unwrap();
    let mut other = step
        .start_attempt(
            AttemptId::new("attempt-other").unwrap(),
            EngineId::new("fake").unwrap(),
        )
        .unwrap();
    let owner = run.bind_attempt(&other, 0).unwrap();
    other.start().unwrap();
    other.succeed().unwrap();
    assert!(run.await_verification(&owner, candidate(), &other).is_err());
    assert_eq!(run.status(), RunStatus::Running);
}

#[test]
fn only_product_gate_failures_propose_a_repair() {
    let failed = verified(ObservedResult::ExitCode(1));
    assert_eq!(
        contract()
            .evaluate(&candidate(), &[failed])
            .recovery_action(),
        Some(RecoveryAction::Repair)
    );
    assert_eq!(
        contract().evaluate(&candidate(), &[]).recovery_action(),
        Some(RecoveryAction::Blocked)
    );
    for observed in [
        ObservedResult::Skipped,
        ObservedResult::Error("checker unavailable".into()),
    ] {
        assert_eq!(
            contract()
                .evaluate(&candidate(), &[verified(observed)])
                .recovery_action(),
            Some(RecoveryAction::Blocked)
        );
    }
    assert_eq!(
        contract()
            .evaluate(&candidate(), &[verified(ObservedResult::ExitCode(0))])
            .recovery_action(),
        None
    );
}

#[test]
fn completed_step_repair_requires_its_applied_product_rejection() {
    let mut run = running_run();
    let mut step = StepExecution::new(StepExecutionId::new("build-step").unwrap(), &run).unwrap();
    let mut attempt = step
        .start_attempt(
            AttemptId::new("attempt-1").unwrap(),
            EngineId::new("fake").unwrap(),
        )
        .unwrap();
    let owner = run.bind_attempt(&attempt, 0).unwrap();
    attempt.start().unwrap();
    attempt.succeed().unwrap();
    step.finish_attempt(&attempt).unwrap();
    let candidate = candidate();
    run.await_verification(&owner, candidate.clone(), &attempt)
        .unwrap();
    let decision = AcceptanceDecision::new(
        DecisionId::new("product-rejected").unwrap(),
        run.contract(),
        &candidate,
        &[verified(ObservedResult::ExitCode(1))],
    );
    assert!(step.request_repair(&decision, &run).is_err());
    run.apply_decision(&decision).unwrap();
    assert_eq!(run.status(), RunStatus::NeedsRepair);
    step.request_repair(&decision, &run).unwrap();
    run.begin_repair().unwrap();
    // The successful attempt is historical, not authority for another candidate.
    assert!(run
        .await_verification(&owner, candidate.clone(), &attempt)
        .is_err());
    assert!(run.candidate().is_none());
    assert_eq!(run.status(), RunStatus::Running);
    let mut next = step
        .start_attempt(
            AttemptId::new("attempt-2").unwrap(),
            EngineId::new("fake").unwrap(),
        )
        .unwrap();
    assert_eq!(attempt.status(), AttemptStatus::Succeeded);
    assert_ne!(next.id(), attempt.id());
    let relabelled = Candidate::new(
        CandidateId::new("renamed-old-candidate").unwrap(),
        attempt.scope().clone(),
        digest('e'),
        run.contract().id().clone(),
        run.contract().version(),
        run.contract().digest().clone(),
    )
    .unwrap();
    assert!(run
        .await_verification(&owner, relabelled, &attempt)
        .is_err());
    let next_owner = run.bind_attempt(&next, 1).unwrap();
    next.start().unwrap();
    next.succeed().unwrap();
    step.finish_attempt(&next).unwrap();
    let repaired = Candidate::new(
        CandidateId::new("repaired-candidate").unwrap(),
        next.scope().clone(),
        digest('e'),
        run.contract().id().clone(),
        run.contract().version(),
        run.contract().digest().clone(),
    )
    .unwrap();
    run.await_verification(&next_owner, repaired.clone(), &next)
        .unwrap();
    assert_eq!(run.candidate(), Some(&repaired));
}

#[test]
fn incomplete_verification_blocks_the_run_instead_of_repairing_code() {
    let mut run = running_run();
    let mut step = StepExecution::new(StepExecutionId::new("build-step").unwrap(), &run).unwrap();
    let mut attempt = step
        .start_attempt(
            AttemptId::new("attempt-1").unwrap(),
            EngineId::new("fake").unwrap(),
        )
        .unwrap();
    let owner = run.bind_attempt(&attempt, 0).unwrap();
    attempt.start().unwrap();
    attempt.succeed().unwrap();
    step.finish_attempt(&attempt).unwrap();
    run.await_verification(&owner, candidate(), &attempt)
        .unwrap();
    let decision = AcceptanceDecision::new(
        DecisionId::new("incomplete").unwrap(),
        run.contract(),
        &candidate(),
        &[],
    );
    run.apply_decision(&decision).unwrap();
    assert_eq!(run.status(), RunStatus::Blocked);
    assert!(step.request_repair(&decision, &run).is_err());
    assert!(run.begin_repair().is_err());
    assert!(run.decision_id().is_none());
    run.retry_verification().unwrap();
    assert_eq!(run.status(), RunStatus::AwaitingVerification);
    assert_eq!(run.candidate(), Some(&candidate()));
    assert_eq!(attempt.status(), AttemptStatus::Succeeded);
}

#[test]
fn generic_product_failure_during_verification_cannot_bypass_acceptance_decision() {
    let mut run = running_run();
    let mut step = StepExecution::new(StepExecutionId::new("build-step").unwrap(), &run).unwrap();
    let mut attempt = step
        .start_attempt(
            AttemptId::new("attempt-1").unwrap(),
            EngineId::new("fake").unwrap(),
        )
        .unwrap();
    let owner = run.bind_attempt(&attempt, 0).unwrap();
    attempt.start().unwrap();
    attempt.succeed().unwrap();
    step.finish_attempt(&attempt).unwrap();
    run.await_verification(&owner, candidate(), &attempt)
        .unwrap();
    run.record_failure(
        &owner,
        Failure::new(
            FailureCause::Product,
            EffectCertainty::Confirmed,
            "unstructured evaluator claim",
        ),
    )
    .unwrap();
    assert_eq!(run.status(), RunStatus::Blocked);
    assert!(run.decision_id().is_none());
    assert!(run.begin_repair().is_err());
    assert_eq!(attempt.status(), AttemptStatus::Succeeded);
}

fn prepared_attempt(run: &WorkflowRun, step: &str, id: &str) -> Attempt {
    StepExecution::new(StepExecutionId::new(step).unwrap(), run)
        .unwrap()
        .start_attempt(AttemptId::new(id).unwrap(), EngineId::new("fake").unwrap())
        .unwrap()
}

fn candidate_for(attempt: &Attempt, id: &str) -> Candidate {
    Candidate::new(
        CandidateId::new(id).unwrap(),
        attempt.scope().clone(),
        digest('a'),
        contract().id().clone(),
        contract().version(),
        contract().digest().clone(),
    )
    .unwrap()
}

fn product_failure() -> Failure {
    Failure::new(
        FailureCause::Product,
        EffectCertainty::Confirmed,
        "compiler rejected the candidate",
    )
}

#[test]
fn workflow_requires_registration_before_completion_or_failure() {
    let mut run = running_run();
    // An owner issued by another snapshot cannot install ownership implicitly.
    let mut registered_snapshot = run.clone();
    let mut attempt = prepared_attempt(&run, "build-step", "attempt-1");
    let owner = registered_snapshot.bind_attempt(&attempt, 0).unwrap();
    attempt.start().unwrap();
    attempt.succeed().unwrap();
    let unchanged = run.clone();
    assert_eq!(
        run.await_verification(&owner, candidate_for(&attempt, "unregistered"), &attempt),
        Err(DomainError::MissingAttempt)
    );
    assert_eq!(
        run.record_failure(&owner, product_failure()),
        Err(DomainError::MissingAttempt)
    );
    assert!(run.bind_attempt(&attempt, 0).is_err());
    assert_eq!(run, unchanged);
}

#[test]
fn active_owner_rejects_other_step_and_attempt_results_without_mutation() {
    let mut run = running_run();
    let attempt = prepared_attempt(&run, "build-step", "attempt-1");
    let owner = run.bind_attempt(&attempt, 0).unwrap();
    for (step, id) in [
        ("foreign-step", "attempt-1"),
        ("build-step", "foreign-attempt"),
    ] {
        let mut other_run_snapshot = running_run();
        let mut other = prepared_attempt(&other_run_snapshot, step, id);
        let other_owner = other_run_snapshot.bind_attempt(&other, 0).unwrap();
        other.start().unwrap();
        other.succeed().unwrap();
        let unchanged = run.clone();
        assert_eq!(
            run.await_verification(&owner, candidate_for(&other, "foreign-candidate"), &other),
            Err(DomainError::ScopeMismatch)
        );
        assert_eq!(
            run.record_failure(&other_owner, product_failure()),
            Err(DomainError::ScopeMismatch)
        );
        assert_eq!(run, unchanged);
    }
}

#[test]
fn stale_owner_cannot_fail_or_freeze_the_valid_successor() {
    let mut run = running_run();
    let mut first = prepared_attempt(&run, "build-step", "first");
    let first_owner = run.bind_attempt(&first, 0).unwrap();
    first.start().unwrap();
    first.fail(product_failure()).unwrap();
    run.record_failure(&first_owner, product_failure()).unwrap();
    run.begin_repair().unwrap();
    assert!(run.active_execution().is_none());
    assert_eq!(run.execution_epoch(), 1);

    let mut second = prepared_attempt(&run, "build-step", "second");
    let unchanged = run.clone();
    assert_eq!(
        run.bind_attempt(&second, 0),
        Err(DomainError::StaleExecutionEpoch)
    );
    assert_eq!(run, unchanged);
    let owner = run.bind_attempt(&second, 1).unwrap();
    assert_eq!(owner.epoch(), 2);
    assert_eq!(owner.scope(), second.scope());
    let unchanged = run.clone();
    assert_eq!(
        run.record_failure(&first_owner, product_failure()),
        Err(DomainError::StaleExecutionEpoch)
    );
    assert_eq!(
        run.await_verification(&first_owner, candidate_for(&first, "stale"), &first),
        Err(DomainError::StaleExecutionEpoch)
    );
    assert_eq!(run, unchanged);

    second.start().unwrap();
    second.succeed().unwrap();
    let candidate = candidate_for(&second, "successor");
    run.await_verification(&owner, candidate.clone(), &second)
        .unwrap();
    assert_eq!(run.status(), RunStatus::AwaitingVerification);
    assert_eq!(run.candidate(), Some(&candidate));
    assert_eq!(run.active_execution(), Some(&owner));
}

#[test]
fn failed_attempt_identity_cannot_be_reused_by_reconstructing_a_step() {
    let mut run = running_run();
    let mut first = prepared_attempt(&run, "build-step", "first");
    let owner = run.bind_attempt(&first, 0).unwrap();
    first.start().unwrap();
    first.fail(product_failure()).unwrap();
    run.record_failure(&owner, product_failure()).unwrap();
    run.begin_repair().unwrap();
    for step in ["build-step", "another-step"] {
        let reused = prepared_attempt(&run, step, "first");
        let unchanged = run.clone();
        assert_eq!(
            run.bind_attempt(&reused, 1),
            Err(DomainError::ReusedAttempt)
        );
        assert_eq!(run, unchanged);
    }
    let next = prepared_attempt(&run, "build-step", "second");
    assert_eq!(run.bind_attempt(&next, 1).unwrap().epoch(), 2);
}

#[test]
fn stale_epoch_cannot_bind_or_consume_a_prepared_attempt() {
    let mut run = running_run();
    let attempt = prepared_attempt(&run, "build-step", "attempt-1");
    let unchanged = run.clone();
    assert_eq!(
        run.bind_attempt(&attempt, 1),
        Err(DomainError::StaleExecutionEpoch)
    );
    assert_eq!(run, unchanged);
    let owner = run.bind_attempt(&attempt, 0).unwrap();
    assert_eq!(owner.epoch(), 1);
    let rival = prepared_attempt(&run, "other-step", "attempt-2");
    let unchanged = run.clone();
    assert!(run.bind_attempt(&rival, 1).is_err());
    assert_eq!(run, unchanged);
}

#[test]
fn workflow_does_not_admit_another_runs_execution() {
    let mut run = running_run();
    let mut other = WorkflowRun::new(RunId::new("other-run").unwrap(), &active_task()).unwrap();
    other.start().unwrap();
    let attempt = prepared_attempt(&other, "build-step", "attempt-1");
    let unchanged = run.clone();
    assert_eq!(
        run.bind_attempt(&attempt, 0),
        Err(DomainError::ScopeMismatch)
    );
    assert_eq!(run, unchanged);
}

#[test]
fn running_attempt_cannot_retroactively_acquire_workflow_ownership() {
    let mut run = running_run();
    let mut attempt = prepared_attempt(&run, "build-step", "attempt-1");
    attempt.start().unwrap();
    let unchanged = run.clone();
    assert!(run.bind_attempt(&attempt, 0).is_err());
    assert_eq!(run, unchanged);
}

fn hydrated_run(revision: u64, fence: u64, history: Vec<AttemptId>) -> WorkflowRun {
    WorkflowRun::hydrate_running(
        scope().run_scope().clone(),
        contract(),
        scope(),
        DurableOwnershipVersion::new(revision, fence).unwrap(),
        history,
        [],
    )
    .unwrap()
}
fn qa_owner(id: &str, revision: u64) -> VerificationOwner {
    VerificationOwner::hydrate(
        VerificationProvenance {
            verification_id: VerificationId::new(id).unwrap(),
            verifier_execution_id: InvocationId::new(format!("{id}-execution")).unwrap(),
        },
        candidate(),
        contract(),
        "independent-checker-v1",
        DurableOwnershipVersion::new(revision, 2).unwrap(),
    )
    .unwrap()
}
fn hydrated_qa(owner: VerificationOwner) -> WorkflowRun {
    let id = owner.provenance().verification_id.clone();
    WorkflowRun::hydrate_awaiting_verification(owner, [scope().attempt_id().clone()], [id]).unwrap()
}

#[test]
fn durable_hydration_restores_owner_and_keeps_previously_failed_attempts_reserved() {
    let old = AttemptId::new("old-failed-attempt").unwrap();
    let mut run = hydrated_run(7, 3, vec![old.clone(), scope().attempt_id().clone()]);
    let owner = run.active_execution().unwrap().clone();
    assert_eq!(owner.epoch(), 3);
    assert_eq!(owner.durable_version().unwrap().revision(), 7);
    run.record_failure(&owner, product_failure()).unwrap();
    run.begin_repair().unwrap();
    let reused = prepared_attempt(&run, "next-step", old.as_str());
    assert_eq!(
        run.bind_attempt(&reused, 3),
        Err(DomainError::ReusedAttempt)
    );
    let fresh = prepared_attempt(&run, "next-step", "fresh-after-restart");
    assert_eq!(run.bind_attempt(&fresh, 3).unwrap().epoch(), 4);
}

#[test]
fn durable_hydration_rejects_missing_duplicate_cross_run_and_zero_version_inputs() {
    let version = DurableOwnershipVersion::new(2, 2).unwrap();
    let restore = |history: Vec<AttemptId>| {
        WorkflowRun::hydrate_running(
            scope().run_scope().clone(),
            contract(),
            scope(),
            version,
            history,
            [],
        )
    };
    assert_eq!(restore(vec![]), Err(DomainError::MissingAttempt));
    assert_eq!(
        restore(vec![
            scope().attempt_id().clone(),
            scope().attempt_id().clone()
        ]),
        Err(DomainError::ReusedAttempt)
    );
    assert_eq!(
        DurableOwnershipVersion::new(0, 2),
        Err(DomainError::ZeroVersion)
    );
    assert_eq!(
        DurableOwnershipVersion::new(2, 0),
        Err(DomainError::ZeroVersion)
    );
    let other_scope = RunScope::new(
        ProjectId::new("project").unwrap(),
        TaskId::new("task").unwrap(),
        1,
        RunId::new("other-run").unwrap(),
    )
    .unwrap();
    assert_eq!(
        WorkflowRun::hydrate_running(
            other_scope,
            contract(),
            scope(),
            version,
            [scope().attempt_id().clone()],
            [],
        ),
        Err(DomainError::ScopeMismatch)
    );
}

#[test]
fn reloaded_execution_owner_cannot_mutate_a_new_revision_or_fence() {
    let old = hydrated_run(2, 2, vec![scope().attempt_id().clone()]);
    let old_owner = old.active_execution().unwrap();
    for (revision, fence) in [(3, 2), (3, 3)] {
        let mut current = hydrated_run(revision, fence, vec![scope().attempt_id().clone()]);
        let before = current.clone();
        assert!(current
            .record_failure(old_owner, product_failure())
            .is_err());
        assert_eq!(current, before);
    }
}

#[test]
fn hydrated_execution_transitions_to_its_exact_candidate_without_restarting_attempt() {
    let mut run = hydrated_run(2, 2, vec![scope().attempt_id().clone()]);
    let owner = run.active_execution().unwrap().clone();
    let mut attempt = Attempt::hydrate_running(scope(), EngineId::new("codex").unwrap());
    assert!(attempt.start().is_err());
    attempt.succeed().unwrap();
    run.await_verification(&owner, candidate(), &attempt)
        .unwrap();
    assert_eq!(run.status(), RunStatus::AwaitingVerification);
    let qa = qa_owner("qa-1", 4);
    let decision = AcceptanceDecision::new(
        DecisionId::new("unowned-durable-decision").unwrap(),
        &contract(),
        &candidate(),
        &[verified(ObservedResult::ExitCode(0))],
    );
    let before = run.clone();
    assert!(run.apply_decision(&decision).is_err());
    assert_eq!(run, before);
    run.bind_verification(qa.clone()).unwrap();
    assert_eq!(run.active_verification(), Some(&qa));
}

#[test]
fn independent_verification_requires_owner_and_cannot_use_builder_failure_path() {
    let owner = qa_owner("qa-owned", 4);
    let mut run = hydrated_qa(owner.clone());
    let builder = run.active_execution().unwrap().clone();
    let decision = AcceptanceDecision::new(
        DecisionId::new("qa-decision").unwrap(),
        &contract(),
        &candidate(),
        &[verified(ObservedResult::ExitCode(0))],
    );
    let before = run.clone();
    assert!(run.apply_decision(&decision).is_err());
    assert!(run.record_failure(&builder, product_failure()).is_err());
    assert_eq!(run, before);
    run.apply_verification_decision(&owner, &decision).unwrap();
    assert_eq!(run.status(), RunStatus::Accepted);
}

#[test]
fn qa_owner_rejects_stale_revision_wrong_identity_and_wrong_candidate() {
    let owner = qa_owner("qa-current", 5);
    let mut run = hydrated_qa(owner.clone());
    let decision = AcceptanceDecision::new(
        DecisionId::new("qa-decision").unwrap(),
        &contract(),
        &candidate(),
        &[verified(ObservedResult::ExitCode(0))],
    );
    for stale in [qa_owner("qa-current", 4), qa_owner("qa-other", 5)] {
        let before = run.clone();
        assert!(run.apply_verification_decision(&stale, &decision).is_err());
        assert_eq!(run, before);
    }
    let alternate = Candidate::new(
        CandidateId::new("different-candidate").unwrap(),
        scope(),
        digest('a'),
        contract().id().clone(),
        1,
        contract().digest().clone(),
    )
    .unwrap();
    let wrong_decision = AcceptanceDecision::new(
        DecisionId::new("other-decision").unwrap(),
        &contract(),
        &alternate,
        &[],
    );
    assert!(run
        .apply_verification_decision(&owner, &wrong_decision)
        .is_err());
    assert_eq!(run.status(), RunStatus::AwaitingVerification);
}

#[test]
fn hydrated_qa_history_prevents_replaying_current_or_older_verification_after_retry() {
    let owner = qa_owner("qa-current", 4);
    let mut run = WorkflowRun::hydrate_awaiting_verification(
        owner.clone(),
        [scope().attempt_id().clone()],
        [
            VerificationId::new("qa-older").unwrap(),
            owner.provenance().verification_id.clone(),
        ],
    )
    .unwrap();
    run.record_verification_failure(
        &owner,
        Failure::new(
            FailureCause::Infrastructure,
            EffectCertainty::Confirmed,
            "checker unavailable",
        ),
    )
    .unwrap();
    run.retry_verification().unwrap();
    assert_eq!(
        run.bind_verification(qa_owner("qa-older", 6)),
        Err(DomainError::ReusedVerification)
    );
    assert_eq!(
        run.bind_verification(qa_owner("qa-current", 6)),
        Err(DomainError::ReusedVerification)
    );
    run.bind_verification(qa_owner("qa-fresh", 6)).unwrap();
}

#[test]
fn verification_hydration_rejects_incomplete_history_and_contract_drift() {
    let owner = qa_owner("qa-current", 4);
    assert!(WorkflowRun::hydrate_awaiting_verification(
        owner.clone(),
        [scope().attempt_id().clone()],
        [],
    )
    .is_err());
    let id = owner.provenance().verification_id.clone();
    assert_eq!(
        WorkflowRun::hydrate_awaiting_verification(
            owner.clone(),
            [scope().attempt_id().clone()],
            [id.clone(), id],
        ),
        Err(DomainError::ReusedVerification)
    );
    let different = AcceptanceContract::new(
        contract().id().clone(),
        2,
        digest('f'),
        [requirement("build", &["repo:fixture"])],
    )
    .unwrap();
    assert!(VerificationOwner::hydrate(
        owner.provenance().clone(),
        candidate(),
        different,
        "independent-checker-v1",
        owner.version(),
    )
    .is_err());
}

#[test]
fn qa_invocation_requires_exact_provenance_candidate_and_pinned_checker() {
    let owner = qa_owner("qa-current", 4);
    let contract = contract();
    let requirement = contract.requirements().next().unwrap();
    let (_, invocation, _) = receipt_for(
        &candidate(),
        requirement,
        ObservedResult::ExitCode(0),
        requirement.coverage().clone(),
    );
    assert!(owner.assert_invocation(&invocation).is_err());
    let wrong = invocation
        .clone()
        .with_verification(qa_owner("qa-other", 4).provenance().clone());
    assert!(owner.assert_invocation(&wrong).is_err());
    owner
        .assert_invocation(&invocation.with_verification(owner.provenance().clone()))
        .unwrap();
}
