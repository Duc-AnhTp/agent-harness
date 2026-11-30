use crate::{
    AcceptanceContract, AcceptanceDecision, AttemptId, Candidate, DecisionId, DomainError,
    DurableOwnershipVersion, EffectCertainty, EngineId, ExecutionScope, Failure, FailureCause,
    ProjectId, RecoveryAction, RunId, RunScope, StepExecutionId, TaskId, VerificationId,
    VerificationOwner,
};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TaskStatus {
    Draft,
    Active,
    Archived,
}

/// A versioned requirement definition. It has no execution, retry or acceptance
/// state; editing the definition creates a new task version.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Task {
    project_id: ProjectId,
    id: TaskId,
    version: u64,
    contract: AcceptanceContract,
    status: TaskStatus,
}
impl Task {
    pub fn new(
        project_id: ProjectId,
        id: TaskId,
        version: u64,
        contract: AcceptanceContract,
    ) -> Result<Self, DomainError> {
        if version == 0 {
            return Err(DomainError::ZeroVersion);
        }
        Ok(Self {
            project_id,
            id,
            version,
            contract,
            status: TaskStatus::Draft,
        })
    }
    pub fn project_id(&self) -> &ProjectId {
        &self.project_id
    }
    pub fn id(&self) -> &TaskId {
        &self.id
    }
    pub fn version(&self) -> u64 {
        self.version
    }
    pub fn contract(&self) -> &AcceptanceContract {
        &self.contract
    }
    pub fn status(&self) -> TaskStatus {
        self.status
    }
    pub fn activate(&mut self) -> Result<(), DomainError> {
        if self.status != TaskStatus::Draft {
            return Err(transition("task", "activate"));
        }
        self.status = TaskStatus::Active;
        Ok(())
    }
    pub fn archive(&mut self) -> Result<(), DomainError> {
        if self.status == TaskStatus::Archived {
            return Err(transition("task", "archive"));
        }
        self.status = TaskStatus::Archived;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RunStatus {
    Ready,
    Running,
    AwaitingVerification,
    Accepted,
    NeedsRepair,
    Blocked,
    Cancelled,
    OutcomeUnknown,
}

/// The exact execution admitted by a workflow at one ownership epoch. This is
/// a domain identity, not a dispatch credential or proof of process isolation.
/// Durable adapters must independently enforce their persisted fence.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutionOwner {
    scope: ExecutionScope,
    epoch: u64,
    durable_version: Option<DurableOwnershipVersion>,
}
impl ExecutionOwner {
    pub fn scope(&self) -> &ExecutionScope {
        &self.scope
    }
    pub fn epoch(&self) -> u64 {
        self.epoch
    }
    pub fn durable_version(&self) -> Option<DurableOwnershipVersion> {
        self.durable_version
    }
}

/// One workflow invocation over one frozen Task revision. Multiple workflow
/// runs may refer to the same Task without resetting each other's history.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkflowRun {
    scope: RunScope,
    contract: AcceptanceContract,
    status: RunStatus,
    candidate: Option<Candidate>,
    active_execution: Option<ExecutionOwner>,
    active_verification: Option<VerificationOwner>,
    execution_epoch: u64,
    // Retained across every repair, including attempts that failed before a
    // candidate existed. Reconstructing a step cannot reuse a run's identity.
    used_attempt_ids: BTreeSet<AttemptId>,
    used_verification_ids: BTreeSet<VerificationId>,
    decision_id: Option<DecisionId>,
    failure: Option<Failure>,
}
impl WorkflowRun {
    pub fn new(id: RunId, task: &Task) -> Result<Self, DomainError> {
        if task.status() != TaskStatus::Active {
            return Err(transition("run", "start from inactive task"));
        }
        Ok(Self {
            scope: RunScope::new(task.project_id.clone(), task.id.clone(), task.version, id)?,
            contract: task.contract.clone(),
            status: RunStatus::Ready,
            candidate: None,
            active_execution: None,
            active_verification: None,
            execution_epoch: 0,
            used_attempt_ids: BTreeSet::new(),
            used_verification_ids: BTreeSet::new(),
            decision_id: None,
            failure: None,
        })
    }
    /// Restore an already reserved/running execution from one trusted durable
    /// snapshot. The complete attempt history must come from that snapshot;
    /// reconstructing just the latest attempt would permit identity reuse.
    /// The durable fence is the ownership epoch on this path. This does not
    /// claim dispatch, renew a lease or authorize another process after restart.
    pub fn hydrate_running(
        scope: RunScope,
        contract: AcceptanceContract,
        active_scope: ExecutionScope,
        version: DurableOwnershipVersion,
        attempt_history: impl IntoIterator<Item = AttemptId>,
        verification_history: impl IntoIterator<Item = VerificationId>,
    ) -> Result<Self, DomainError> {
        if active_scope.run_scope() != &scope {
            return Err(DomainError::ScopeMismatch);
        }
        let used_attempt_ids = restore_attempt_history(attempt_history, active_scope.attempt_id())?;
        let used_verification_ids = restore_verification_history(verification_history)?;
        Ok(Self {
            scope,
            contract,
            status: RunStatus::Running,
            candidate: None,
            active_execution: Some(ExecutionOwner {
                scope: active_scope,
                epoch: version.fence(),
                durable_version: Some(version),
            }),
            active_verification: None,
            execution_epoch: version.fence(),
            used_attempt_ids,
            used_verification_ids,
            decision_id: None,
            failure: None,
        })
    }
    /// Restore the independently claimed QA owner with its frozen candidate.
    /// Hydration alone is not dispatch authority, and cannot recover a permit.
    pub fn hydrate_awaiting_verification(
        owner: VerificationOwner,
        attempt_history: impl IntoIterator<Item = AttemptId>,
        verification_history: impl IntoIterator<Item = VerificationId>,
    ) -> Result<Self, DomainError> {
        let candidate = owner.candidate().clone();
        let used_attempt_ids =
            restore_attempt_history(attempt_history, candidate.scope().attempt_id())?;
        let version = owner.version();
        let used_verification_ids = restore_verification_history(verification_history)?;
        if !used_verification_ids.contains(&owner.provenance().verification_id) {
            return Err(DomainError::ScopeMismatch);
        }
        Ok(Self {
            scope: candidate.scope().run_scope().clone(),
            contract: owner.contract().clone(),
            status: RunStatus::AwaitingVerification,
            active_execution: Some(ExecutionOwner {
                scope: candidate.scope().clone(),
                epoch: version.fence(),
                durable_version: Some(version),
            }),
            active_verification: Some(owner),
            execution_epoch: version.fence(),
            used_attempt_ids,
            used_verification_ids,
            candidate: Some(candidate),
            decision_id: None,
            failure: None,
        })
    }
    pub fn id(&self) -> &RunId {
        self.scope.run_id()
    }
    pub fn scope(&self) -> &RunScope {
        &self.scope
    }
    pub fn contract(&self) -> &AcceptanceContract {
        &self.contract
    }
    pub fn status(&self) -> RunStatus {
        self.status
    }
    pub fn candidate(&self) -> Option<&Candidate> {
        self.candidate.as_ref()
    }
    pub fn active_execution(&self) -> Option<&ExecutionOwner> {
        self.active_execution.as_ref()
    }
    pub fn active_verification(&self) -> Option<&VerificationOwner> {
        self.active_verification.as_ref()
    }
    pub fn execution_epoch(&self) -> u64 {
        self.execution_epoch
    }
    pub fn decision_id(&self) -> Option<&DecisionId> {
        self.decision_id.as_ref()
    }
    pub fn failure(&self) -> Option<&Failure> {
        self.failure.as_ref()
    }
    pub fn start(&mut self) -> Result<(), DomainError> {
        if self.status != RunStatus::Ready {
            return Err(transition("run", "start"));
        }
        self.status = RunStatus::Running;
        Ok(())
    }
    /// Admit a prepared attempt before it starts. Starting the workflow alone
    /// grants no attempt ownership. The expected epoch prevents a stale caller
    /// from binding a replacement; the counter and identity set survive repair.
    pub fn bind_attempt(
        &mut self,
        attempt: &Attempt,
        expected_epoch: u64,
    ) -> Result<ExecutionOwner, DomainError> {
        if self.status != RunStatus::Running
            || self.active_execution.is_some()
            || attempt.status() != AttemptStatus::Prepared
        {
            return Err(transition("run", "bind attempt"));
        }
        if attempt.scope().run_scope() != &self.scope {
            return Err(DomainError::ScopeMismatch);
        }
        if expected_epoch != self.execution_epoch {
            return Err(DomainError::StaleExecutionEpoch);
        }
        if self.used_attempt_ids.contains(attempt.id()) {
            return Err(DomainError::ReusedAttempt);
        }
        let epoch = self
            .execution_epoch
            .checked_add(1)
            .ok_or(DomainError::ExecutionEpochExhausted)?;
        let owner = ExecutionOwner {
            scope: attempt.scope().clone(),
            epoch,
            durable_version: None,
        };
        self.used_attempt_ids.insert(attempt.id().clone());
        self.execution_epoch = epoch;
        self.active_execution = Some(owner.clone());
        Ok(owner)
    }

    fn assert_owner(&self, owner: &ExecutionOwner) -> Result<(), DomainError> {
        let current = self
            .active_execution
            .as_ref()
            .ok_or(DomainError::MissingAttempt)?;
        if owner.epoch != self.execution_epoch {
            return Err(DomainError::StaleExecutionEpoch);
        }
        if owner != current {
            return Err(DomainError::ScopeMismatch);
        }
        Ok(())
    }

    pub fn await_verification(
        &mut self,
        owner: &ExecutionOwner,
        candidate: Candidate,
        attempt: &Attempt,
    ) -> Result<(), DomainError> {
        if self.status != RunStatus::Running {
            return Err(transition("run", "freeze candidate"));
        }
        self.assert_owner(owner)?;
        if candidate.scope() != owner.scope()
            || candidate.scope() != attempt.scope()
            || attempt.status() != AttemptStatus::Succeeded
            || !candidate.matches_contract(&self.contract)
        {
            return Err(DomainError::ScopeMismatch);
        }
        self.candidate = Some(candidate);
        self.status = RunStatus::AwaitingVerification;
        Ok(())
    }
    pub fn apply_decision(&mut self, decision: &AcceptanceDecision) -> Result<(), DomainError> {
        if self.active_verification.is_some()
            || self
                .active_execution
                .as_ref()
                .and_then(ExecutionOwner::durable_version)
                .is_some()
        {
            return Err(transition(
                "run",
                "apply decision without verifier ownership",
            ));
        }
        self.apply_decision_inner(decision)
    }
    fn apply_decision_inner(&mut self, decision: &AcceptanceDecision) -> Result<(), DomainError> {
        if self.status != RunStatus::AwaitingVerification {
            return Err(transition("run", "apply acceptance decision"));
        }
        if self.candidate.as_ref() != Some(decision.candidate()) {
            return Err(DomainError::ScopeMismatch);
        }
        self.status = match decision.gate().recovery_action() {
            None => RunStatus::Accepted,
            Some(RecoveryAction::Repair) => RunStatus::NeedsRepair,
            _ => RunStatus::Blocked,
        };
        if matches!(self.status, RunStatus::Accepted | RunStatus::NeedsRepair) {
            self.decision_id = Some(decision.id().clone());
        }
        Ok(())
    }
    /// The durable native path must bind the independently claimed QA owner
    /// before running a checker. Reloading this identity does not mint a permit.
    pub fn bind_verification(&mut self, owner: VerificationOwner) -> Result<(), DomainError> {
        if self.status != RunStatus::AwaitingVerification || self.active_verification.is_some() {
            return Err(transition("run", "bind verification"));
        }
        if self.candidate.as_ref() != Some(owner.candidate()) || &self.contract != owner.contract()
        {
            return Err(DomainError::ScopeMismatch);
        }
        if let Some(version) = self
            .active_execution
            .as_ref()
            .and_then(ExecutionOwner::durable_version)
        {
            if owner.version().fence() != version.fence()
                || owner.version().revision() < version.revision()
            {
                return Err(DomainError::StaleExecutionEpoch);
            }
        }
        if !self
            .used_verification_ids
            .insert(owner.provenance().verification_id.clone())
        {
            return Err(DomainError::ReusedVerification);
        }
        self.active_verification = Some(owner);
        Ok(())
    }
    pub fn apply_verification_decision(
        &mut self,
        owner: &VerificationOwner,
        decision: &AcceptanceDecision,
    ) -> Result<(), DomainError> {
        self.assert_verification_owner(owner)?;
        self.apply_decision_inner(decision)
    }
    fn assert_verification_owner(&self, owner: &VerificationOwner) -> Result<(), DomainError> {
        match self.active_verification.as_ref() {
            Some(current) if current == owner => Ok(()),
            Some(current) if current.version() != owner.version() => {
                Err(DomainError::StaleExecutionEpoch)
            }
            _ => Err(DomainError::ScopeMismatch),
        }
    }
    pub fn record_verification_failure(
        &mut self,
        owner: &VerificationOwner,
        failure: Failure,
    ) -> Result<(), DomainError> {
        if self.status != RunStatus::AwaitingVerification {
            return Err(transition("run", "record verification failure"));
        }
        self.assert_verification_owner(owner)?;
        self.status = if failure.recovery_action() == RecoveryAction::Reconcile {
            RunStatus::OutcomeUnknown
        } else {
            RunStatus::Blocked
        };
        self.failure = Some(failure);
        Ok(())
    }
    /// Recheck a frozen candidate after an inconclusive verification. No builder
    /// is restarted and no final acceptance decision is replaced. The durable
    /// executor must separately enforce verification ownership and retry limits.
    pub fn retry_verification(&mut self) -> Result<(), DomainError> {
        if self.status != RunStatus::Blocked
            || self.candidate.is_none()
            || self.decision_id.is_some()
        {
            return Err(transition("run", "retry verification"));
        }
        self.failure = None;
        self.active_verification = None;
        self.status = RunStatus::AwaitingVerification;
        Ok(())
    }
    pub fn record_failure(
        &mut self,
        owner: &ExecutionOwner,
        failure: Failure,
    ) -> Result<(), DomainError> {
        if !matches!(
            self.status,
            RunStatus::Running | RunStatus::AwaitingVerification
        ) {
            return Err(transition("run", "record failure"));
        }
        self.assert_owner(owner)?;
        if self.active_verification.is_some() {
            return Err(transition(
                "run",
                "record builder failure during owned verification",
            ));
        }
        // Once a candidate is frozen, a product rejection must be an
        // AcceptanceDecision backed by verification evidence. A generic port
        // failure cannot bypass that gate by merely labelling itself Product.
        let during_verification = self.status == RunStatus::AwaitingVerification;
        self.status = match failure.recovery_action() {
            RecoveryAction::Reconcile => RunStatus::OutcomeUnknown,
            RecoveryAction::Repair if !during_verification => RunStatus::NeedsRepair,
            RecoveryAction::Cancelled if !during_verification => RunStatus::Cancelled,
            _ => RunStatus::Blocked,
        };
        self.failure = Some(failure);
        Ok(())
    }
    /// Product repairs keep the previous decision immutable in the store, but
    /// produce a new attempt/candidate and a new decision on the next pass.
    pub fn begin_repair(&mut self) -> Result<(), DomainError> {
        if self.status != RunStatus::NeedsRepair {
            return Err(transition("run", "begin repair"));
        }
        self.candidate = None;
        self.decision_id = None;
        self.failure = None;
        self.active_execution = None;
        self.active_verification = None;
        self.status = RunStatus::Running;
        Ok(())
    }
    // OutcomeUnknown intentionally has no retry method. A future reconciliation
    // use case must establish the old invocation's outcome before proceeding.
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StepStatus {
    Pending,
    Running,
    Succeeded,
    Retryable,
    Blocked,
    Cancelled,
    OutcomeUnknown,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StepExecution {
    id: StepExecutionId,
    run: RunScope,
    status: StepStatus,
    current_attempt: Option<AttemptId>,
    used_attempt_ids: BTreeSet<AttemptId>,
}
impl StepExecution {
    pub fn new(id: StepExecutionId, run: &WorkflowRun) -> Result<Self, DomainError> {
        if run.status() != RunStatus::Running {
            return Err(transition("step", "create outside running workflow"));
        }
        Ok(Self {
            id,
            run: run.scope.clone(),
            status: StepStatus::Pending,
            current_attempt: None,
            used_attempt_ids: BTreeSet::new(),
        })
    }
    pub fn id(&self) -> &StepExecutionId {
        &self.id
    }
    pub fn run_scope(&self) -> &RunScope {
        &self.run
    }
    pub fn status(&self) -> StepStatus {
        self.status
    }
    pub fn current_attempt(&self) -> Option<&AttemptId> {
        self.current_attempt.as_ref()
    }
    pub fn start_attempt(
        &mut self,
        id: AttemptId,
        engine_id: EngineId,
    ) -> Result<Attempt, DomainError> {
        if !matches!(self.status, StepStatus::Pending | StepStatus::Retryable) {
            return Err(transition("step", "start attempt"));
        }
        if !self.used_attempt_ids.insert(id.clone()) {
            return Err(DomainError::ReusedAttempt);
        }
        self.current_attempt = Some(id.clone());
        self.status = StepStatus::Running;
        Ok(Attempt {
            scope: ExecutionScope::for_run(self.run.clone(), self.id.clone(), id),
            engine_id,
            status: AttemptStatus::Prepared,
            failure: None,
        })
    }
    /// A completed implementation step may be reopened only for a concrete
    /// product rejection applied to its exact frozen candidate. The successful
    /// builder attempt remains immutable; the repair uses a new AttemptId.
    pub fn request_repair(
        &mut self,
        decision: &AcceptanceDecision,
        run: &WorkflowRun,
    ) -> Result<(), DomainError> {
        if self.status != StepStatus::Succeeded
            || decision.gate().recovery_action() != Some(RecoveryAction::Repair)
            || run.status() != RunStatus::NeedsRepair
        {
            return Err(transition("step", "request product repair"));
        }
        let candidate = decision.candidate();
        if run.scope() != &self.run
            || run.candidate() != Some(candidate)
            || run.decision_id() != Some(decision.id())
            || candidate.scope().run_scope() != &self.run
            || candidate.scope().step_id() != &self.id
            || self.current_attempt.as_ref() != Some(candidate.scope().attempt_id())
        {
            return Err(DomainError::ScopeMismatch);
        }
        self.status = StepStatus::Retryable;
        Ok(())
    }
    pub fn finish_attempt(&mut self, attempt: &Attempt) -> Result<(), DomainError> {
        if self.status != StepStatus::Running {
            return Err(transition("step", "finish attempt"));
        }
        if attempt.scope().run_scope() != &self.run
            || attempt.scope().step_id() != &self.id
            || self.current_attempt.as_ref() != Some(attempt.id())
        {
            return Err(DomainError::ScopeMismatch);
        }
        self.status = match attempt.status() {
            AttemptStatus::Succeeded => StepStatus::Succeeded,
            AttemptStatus::Cancelled => StepStatus::Cancelled,
            AttemptStatus::OutcomeUnknown => StepStatus::OutcomeUnknown,
            AttemptStatus::Failed => match attempt.failure.as_ref().map(Failure::recovery_action) {
                Some(RecoveryAction::Repair | RecoveryAction::RetryAfterBackoff) => {
                    StepStatus::Retryable
                }
                _ => StepStatus::Blocked,
            },
            _ => return Err(transition("step", "finish active attempt")),
        };
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AttemptStatus {
    Prepared,
    Running,
    CancelRequested,
    Succeeded,
    Failed,
    Cancelled,
    OutcomeUnknown,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Attempt {
    scope: ExecutionScope,
    engine_id: EngineId,
    status: AttemptStatus,
    failure: Option<Failure>,
}
impl Attempt {
    /// Restore the attempt state paired with a validated running workflow. A
    /// running attempt still has no permission to spawn without a durable claim.
    pub fn hydrate_running(scope: ExecutionScope, engine_id: EngineId) -> Self {
        Self {
            scope,
            engine_id,
            status: AttemptStatus::Running,
            failure: None,
        }
    }
    pub fn id(&self) -> &AttemptId {
        self.scope.attempt_id()
    }
    pub fn scope(&self) -> &ExecutionScope {
        &self.scope
    }
    pub fn engine_id(&self) -> &EngineId {
        &self.engine_id
    }
    pub fn status(&self) -> AttemptStatus {
        self.status
    }
    pub fn failure(&self) -> Option<&Failure> {
        self.failure.as_ref()
    }
    /// Application dispatches only after durable intent + authorization +
    /// reservation. The domain transition does not itself perform those I/O.
    pub fn start(&mut self) -> Result<(), DomainError> {
        if self.status != AttemptStatus::Prepared {
            return Err(transition("attempt", "start"));
        }
        self.status = AttemptStatus::Running;
        Ok(())
    }
    /// Caller must confirm the entire execution boundary is quiescent first.
    pub fn succeed(&mut self) -> Result<(), DomainError> {
        if self.status != AttemptStatus::Running {
            return Err(transition("attempt", "succeed"));
        }
        self.status = AttemptStatus::Succeeded;
        Ok(())
    }
    pub fn request_cancel(&mut self) -> Result<(), DomainError> {
        if self.status != AttemptStatus::Running {
            return Err(transition("attempt", "request cancellation"));
        }
        self.status = AttemptStatus::CancelRequested;
        Ok(())
    }
    /// This records an acknowledged stop. A cancel request alone is not proof
    /// of termination; late results cannot turn it into success.
    pub fn confirm_cancelled(&mut self, certainty: EffectCertainty) -> Result<(), DomainError> {
        if self.status != AttemptStatus::CancelRequested {
            return Err(transition("attempt", "confirm cancellation"));
        }
        let failure = Failure::new(
            FailureCause::Cancelled,
            certainty,
            "execution stopped after cancellation acknowledgement",
        );
        self.status = if failure.recovery_action() == RecoveryAction::Reconcile {
            AttemptStatus::OutcomeUnknown
        } else {
            AttemptStatus::Cancelled
        };
        self.failure = Some(failure);
        Ok(())
    }
    pub fn fail(&mut self, failure: Failure) -> Result<(), DomainError> {
        if !matches!(
            self.status,
            AttemptStatus::Prepared | AttemptStatus::Running | AttemptStatus::CancelRequested
        ) {
            return Err(transition("attempt", "record failure"));
        }
        if self.status == AttemptStatus::Prepared
            && failure.certainty() != EffectCertainty::NoEffect
        {
            return Err(transition("attempt", "record effects before dispatch"));
        }
        self.status = match failure.recovery_action() {
            RecoveryAction::Reconcile => AttemptStatus::OutcomeUnknown,
            RecoveryAction::Cancelled => AttemptStatus::Cancelled,
            _ => AttemptStatus::Failed,
        };
        self.failure = Some(failure);
        Ok(())
    }
}

fn transition(aggregate: &'static str, action: &'static str) -> DomainError {
    DomainError::InvalidTransition { aggregate, action }
}

fn restore_attempt_history(
    history: impl IntoIterator<Item = AttemptId>,
    current: &AttemptId,
) -> Result<BTreeSet<AttemptId>, DomainError> {
    let mut restored = BTreeSet::new();
    for id in history {
        if !restored.insert(id) {
            return Err(DomainError::ReusedAttempt);
        }
    }
    if !restored.contains(current) {
        return Err(DomainError::MissingAttempt);
    }
    Ok(restored)
}

fn restore_verification_history(
    history: impl IntoIterator<Item = VerificationId>,
) -> Result<BTreeSet<VerificationId>, DomainError> {
    let mut restored = BTreeSet::new();
    for id in history {
        if !restored.insert(id) {
            return Err(DomainError::ReusedVerification);
        }
    }
    Ok(restored)
}
