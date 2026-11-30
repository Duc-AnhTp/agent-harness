use crate::authorization::{AuthenticatedPrincipal, AuthorizedAttempt, ExecutionBoundary};
use crate::execution::{BoxFuture, SessionScope};
use crate::verification::VerificationCommit;
use harness_domain::{
    AcceptanceContract, Attempt, AttemptId, Candidate, CandidateId, Digest,
    DurableOwnershipVersion, EngineId, ExecutionOwner, ExecutionScope, Failure, RunId, RunScope,
    VerificationId, VerificationOwner, WorkflowRun,
};
use std::fmt;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StoreError {
    NotFound,
    Conflict,
    Invalid(String),
    AuthorizationChanged,
    AuthorizationDenied(&'static str),
    BudgetExceeded,
    AttemptLimitExceeded,
    /// Admission was refused before any database work was queued or started.
    Busy,
    Unavailable(String),
}
impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "state store: {self:?}")
    }
}
impl std::error::Error for StoreError {}

#[derive(Clone, Debug)]
pub struct RunRegistration {
    pub scope: RunScope,
    pub title: String,
    pub contract: AcceptanceContract,
}
#[derive(Clone, Debug)]
pub struct AttemptLease {
    scope: ExecutionScope,
    revision: u64,
    fence: u64,
}
/// Validated domain projection of an atomic durable running snapshot. It is
/// useful for transitions but deliberately contains no process dispatch permit.
pub struct HydratedExecution {
    pub run: WorkflowRun,
    pub attempt: Attempt,
    pub owner: ExecutionOwner,
}
impl AttemptLease {
    /// Trusted storage adapter constructor. The DB revalidates every use; this
    /// is not a credential and does not authorize dispatch after a lost ACK.
    pub fn from_store(scope: ExecutionScope, revision: u64, fence: u64) -> Self {
        Self {
            scope,
            revision,
            fence,
        }
    }
    pub fn scope(&self) -> &ExecutionScope {
        &self.scope
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn fence(&self) -> u64 {
        self.fence
    }
    /// `view`, `contract`, engine and complete attempt history must be read from
    /// the same storage snapshot. Journal mutations still revalidate CAS; this
    /// projection must never be interpreted as permission to replay dispatch.
    pub fn hydrate_running(
        &self,
        view: &RunView,
        contract: AcceptanceContract,
        engine: EngineId,
        attempt_history: impl IntoIterator<Item = AttemptId>,
        verification_history: impl IntoIterator<Item = VerificationId>,
    ) -> Result<HydratedExecution, StoreError> {
        if view.state != PersistedRunState::Running
            || &view.scope != self.scope.run_scope()
            || view.revision != self.revision
            || view.fence != self.fence
            || view.current_candidate.is_some()
            || &view.contract_digest != contract.digest()
        {
            return Err(StoreError::Conflict);
        }
        let version = DurableOwnershipVersion::new(self.revision, self.fence)
            .map_err(|error| StoreError::Invalid(error.to_string()))?;
        let run = WorkflowRun::hydrate_running(
            view.scope.clone(),
            contract,
            self.scope.clone(),
            version,
            attempt_history,
            verification_history,
        )
        .map_err(|error| StoreError::Invalid(error.to_string()))?;
        let owner = run
            .active_execution()
            .cloned()
            .ok_or(StoreError::Conflict)?;
        Ok(HydratedExecution {
            run,
            attempt: Attempt::hydrate_running(self.scope.clone(), engine),
            owner,
        })
    }
}
/// A durable claim is not proof that a process actually started or stopped.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DispatchStatus {
    Reserved,
    Claimed,
}
#[derive(Clone, Debug)]
pub struct VerificationRequest {
    pub id: harness_domain::VerificationId,
    pub candidate_id: CandidateId,
    pub verifier_execution_id: harness_domain::InvocationId,
    pub verifier_profile: String,
    pub reserved_tokens: u64,
}
/// A queued reservation and an immediate dispatch share the same durable
/// transaction implementation. Immediate claims commit both records before
/// a permit is issued; queued reservations require a separate claim later.
pub enum VerificationStart<'a> {
    ReserveOnly,
    Claim {
        candidate: &'a Candidate,
        contract: &'a AcceptanceContract,
    },
}
#[derive(Clone, Debug)]
pub struct VerificationLease {
    provenance: harness_domain::VerificationProvenance,
    run: RunId,
    candidate: CandidateId,
    revision: u64,
    fence: u64,
}
impl VerificationLease {
    pub fn from_store(
        provenance: harness_domain::VerificationProvenance,
        run: RunId,
        candidate: CandidateId,
        revision: u64,
        fence: u64,
    ) -> Self {
        Self {
            provenance,
            run,
            candidate,
            revision,
            fence,
        }
    }
    pub fn id(&self) -> &harness_domain::VerificationId {
        &self.provenance.verification_id
    }
    pub fn provenance(&self) -> &harness_domain::VerificationProvenance {
        &self.provenance
    }
    pub fn run_id(&self) -> &RunId {
        &self.run
    }
    pub fn candidate_id(&self) -> &CandidateId {
        &self.candidate
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn fence(&self) -> u64 {
        self.fence
    }
    /// Hydrate QA ownership separately from the builder lease. An exact current
    /// candidate, contract, revision and fence are mandatory. The verifier
    /// profile is trusted persisted configuration, not worker-supplied input.
    pub fn hydrate_owner(
        &self,
        view: &RunView,
        candidate: Candidate,
        contract: AcceptanceContract,
        verifier_profile: impl Into<String>,
    ) -> Result<VerificationOwner, StoreError> {
        if view.state != PersistedRunState::AwaitingVerification
            || view.scope.run_id() != &self.run
            || candidate.scope().run_scope() != &view.scope
            || candidate.id() != &self.candidate
            || view.current_candidate.as_ref() != Some(&self.candidate)
            || view.revision != self.revision
            || view.fence != self.fence
            || &view.contract_digest != contract.digest()
        {
            return Err(StoreError::Conflict);
        }
        let version = DurableOwnershipVersion::new(self.revision, self.fence)
            .map_err(|error| StoreError::Invalid(error.to_string()))?;
        VerificationOwner::hydrate(
            self.provenance.clone(),
            candidate,
            contract,
            verifier_profile,
            version,
        )
        .map_err(|error| StoreError::Invalid(error.to_string()))
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PersistedRunState {
    Ready,
    Running,
    AwaitingVerification,
    Accepted,
    NeedsRepair,
    Blocked,
    OutcomeUnknown,
    Cancelled,
}

#[derive(Clone, Debug)]
pub struct RunView {
    pub scope: RunScope,
    pub state: PersistedRunState,
    pub revision: u64,
    pub fence: u64,
    pub contract_digest: Digest,
    pub current_candidate: Option<CandidateId>,
    pub token_limit: u64,
    /// Settled usage (including a separate authorized synthetic attestation)
    /// plus max(reserved, observed) for remaining held/unknown executions.
    pub charged_tokens: u64,
    pub event_count: u64,
    pub evidence_count: u64,
    pub decision_count: u64,
}

/// Read-only run projection. Reading never issues dispatch authority.
pub trait RunReader: Send + Sync {
    fn load_run(&self, run: &RunId) -> BoxFuture<'_, Result<RunView, StoreError>>;
}

/// Read-only contract and reloadable lease details for recovery and inspection.
pub trait RunDetailReader: Send + Sync {
    fn load_contract(&self, run: &RunId) -> BoxFuture<'_, Result<AcceptanceContract, StoreError>>;
    /// Reacquire the current lease only for reconciliation. Never respawn on
    /// reload: dispatch is independently claimed exactly once in the journal.
    fn load_attempt_lease(
        &self,
        scope: &ExecutionScope,
    ) -> BoxFuture<'_, Result<AttemptLease, StoreError>>;
    fn inspect_dispatch(
        &self,
        lease: &AttemptLease,
    ) -> BoxFuture<'_, Result<DispatchStatus, StoreError>>;
    fn load_verification_lease(
        &self,
        run: &RunId,
        id: &harness_domain::VerificationId,
    ) -> BoxFuture<'_, Result<VerificationLease, StoreError>>;
    fn inspect_verification_dispatch(
        &self,
        lease: &VerificationLease,
    ) -> BoxFuture<'_, Result<DispatchStatus, StoreError>>;
}

/// Authorized registration of durable workflow state.
pub trait RunRegistrationStore: Send + Sync {
    fn create_run(
        &self,
        principal: &AuthenticatedPrincipal,
        registration: RunRegistration,
    ) -> BoxFuture<'_, Result<RunView, StoreError>>;
}

/// Legacy Builder claim and failure commands.
pub trait BuilderStore: Send + Sync {
    fn claim_dispatch(
        &self,
        lease: &AttemptLease,
        binding: &SessionScope,
    ) -> BoxFuture<'_, Result<ExecutionBoundary, StoreError>>;
    fn record_failure(
        &self,
        lease: AttemptLease,
        failure: Failure,
        observed_tokens: Option<u64>,
    ) -> BoxFuture<'_, Result<RunView, StoreError>>;
}

/// Builder reservation and candidate freeze shared by real fresh-run callers.
pub trait BuilderLifecycleStore: Send + Sync {
    fn begin_attempt(
        &self,
        grant: AuthorizedAttempt,
        expected_revision: u64,
        expected_fence: u64,
    ) -> BoxFuture<'_, Result<AttemptLease, StoreError>>;
    fn freeze_candidate(
        &self,
        lease: AttemptLease,
        candidate: Candidate,
        manifest: Vec<u8>,
        observed_builder_tokens: Option<u64>,
    ) -> BoxFuture<'_, Result<RunView, StoreError>>;
}

/// Legacy verification claim and interruption commands.
pub trait VerificationStore: Send + Sync {
    /// Atomically claim a reserved QA execution exactly once. Reload is not dispatch.
    fn claim_verification_dispatch(
        &self,
        principal: &AuthenticatedPrincipal,
        lease: &VerificationLease,
        candidate: &Candidate,
        contract: &AcceptanceContract,
    ) -> BoxFuture<'_, Result<(), StoreError>>;
    fn interrupt_verification(
        &self,
        lease: VerificationLease,
        failure: Failure,
        observed_tokens: Option<u64>,
    ) -> BoxFuture<'_, Result<RunView, StoreError>>;
}

/// Verification reservation, preclaim abandonment and atomic decisions.
pub trait VerificationLifecycleStore: Send + Sync {
    fn begin_verification(
        &self,
        principal: &AuthenticatedPrincipal,
        run: &RunId,
        expected_revision: u64,
        request: VerificationRequest,
        start: VerificationStart<'_>,
    ) -> BoxFuture<'_, Result<VerificationLease, StoreError>>;
    /// Safe only before any claim; never used to resolve a claimed/unknown execution.
    fn abandon_unclaimed_verification(
        &self,
        principal: &AuthenticatedPrincipal,
        lease: VerificationLease,
        reason: String,
    ) -> BoxFuture<'_, Result<RunView, StoreError>>;
    fn commit_verification(
        &self,
        lease: VerificationLease,
        commit: VerificationCommit,
        observed_tokens: Option<u64>,
    ) -> BoxFuture<'_, Result<RunView, StoreError>>;
}

/// Explicit retry acknowledgement; not needed by a fresh-run coordinator.
pub trait RetryStore: Send + Sync {
    fn acknowledge_retry(
        &self,
        principal: &AuthenticatedPrincipal,
        run: &RunId,
        expected_revision: u64,
        reason: String,
    ) -> BoxFuture<'_, Result<RunView, StoreError>>;
}

/// Seven methods used by the native fresh-run coordinator. No direct legacy claim,
/// failure, retry, lease inspection or synthetic accounting authority.
pub trait NativeWorkflowStore:
    RunReader + RunRegistrationStore + BuilderLifecycleStore + VerificationLifecycleStore
{
}
impl<
        T: RunReader
            + RunRegistrationStore
            + BuilderLifecycleStore
            + VerificationLifecycleStore
            + ?Sized,
    > NativeWorkflowStore for T
{
}

/// Synthetic coordinator also needs its legacy dispatch/failure commands.
/// Related records and journal commit atomically; no engine I/O in a transaction.
pub trait StateStore: NativeWorkflowStore + BuilderStore + VerificationStore {}
impl<T: NativeWorkflowStore + BuilderStore + VerificationStore + ?Sized> StateStore for T {}

#[cfg(test)]
mod hydration_tests {
    use super::*;
    use harness_domain::{
        CheckerSpec, ContractId, Coverage, CriterionId, ExpectedResult, InvocationId, ProjectId,
        Requirement, StepExecutionId, TaskId, VerificationProvenance, VerifierId,
    };
    fn digest(c: char) -> Digest {
        Digest::new(c.to_string().repeat(64)).unwrap()
    }
    fn contract() -> AcceptanceContract {
        AcceptanceContract::new(
            ContractId::new("contract").unwrap(),
            1,
            digest('c'),
            [Requirement::new(
                CriterionId::new("test").unwrap(),
                "Required test",
                CheckerSpec::new(VerifierId::new("checker").unwrap(), "1", digest('a')).unwrap(),
                ExpectedResult::ExitCode(0),
                Coverage::new(["test:fixture".into()]).unwrap(),
            )
            .unwrap()],
        )
        .unwrap()
    }
    fn scope() -> ExecutionScope {
        ExecutionScope::new(
            ProjectId::new("project").unwrap(),
            TaskId::new("task").unwrap(),
            1,
            RunId::new("run").unwrap(),
            StepExecutionId::new("step").unwrap(),
            AttemptId::new("attempt").unwrap(),
        )
        .unwrap()
    }
    fn view() -> RunView {
        RunView {
            scope: scope().run_scope().clone(),
            state: PersistedRunState::Running,
            revision: 1,
            fence: 2,
            contract_digest: contract().digest().clone(),
            current_candidate: None,
            token_limit: 100,
            charged_tokens: 20,
            event_count: 2,
            evidence_count: 0,
            decision_count: 0,
        }
    }
    fn candidate() -> Candidate {
        Candidate::new(
            CandidateId::new("candidate").unwrap(),
            scope(),
            digest('b'),
            contract().id().clone(),
            1,
            contract().digest().clone(),
        )
        .unwrap()
    }
    fn hydrate(lease: &AttemptLease, view: &RunView) -> Result<HydratedExecution, StoreError> {
        lease.hydrate_running(
            view,
            contract(),
            EngineId::new("codex").unwrap(),
            [scope().attempt_id().clone()],
            [],
        )
    }
    #[test]
    fn builder_hydration_requires_one_current_scope_revision_fence_and_contract() {
        let lease = AttemptLease::from_store(scope(), 1, 2);
        let owned = hydrate(&lease, &view()).unwrap();
        assert_eq!(owned.owner.scope(), &scope());
        assert_eq!(owned.attempt.scope(), &scope());
        assert_eq!(owned.owner.durable_version().unwrap().revision(), 1);
        let mut drifted = Vec::new();
        let mut wrong = view();
        wrong.revision += 1;
        drifted.push(wrong);
        let mut wrong = view();
        wrong.fence += 1;
        drifted.push(wrong);
        let mut wrong = view();
        wrong.contract_digest = digest('d');
        drifted.push(wrong);
        let mut wrong = view();
        wrong.current_candidate = Some(candidate().id().clone());
        drifted.push(wrong);
        let mut wrong = view();
        wrong.state = PersistedRunState::OutcomeUnknown;
        drifted.push(wrong);
        for wrong in drifted {
            assert!(matches!(hydrate(&lease, &wrong), Err(StoreError::Conflict)));
        }
    }
    #[test]
    fn builder_hydration_rejects_attempt_history_loss_after_restart() {
        let lease = AttemptLease::from_store(scope(), 1, 2);
        assert!(lease
            .hydrate_running(&view(), contract(), EngineId::new("codex").unwrap(), [], [],)
            .is_err());
    }
    #[test]
    fn verifier_hydration_is_scoped_to_current_candidate_and_qa_version() {
        let mut view = view();
        view.state = PersistedRunState::AwaitingVerification;
        view.revision = 3;
        view.current_candidate = Some(candidate().id().clone());
        let lease = VerificationLease::from_store(
            VerificationProvenance {
                verification_id: VerificationId::new("qa").unwrap(),
                verifier_execution_id: InvocationId::new("qa-execution").unwrap(),
            },
            scope().run_id().clone(),
            candidate().id().clone(),
            3,
            2,
        );
        let owner = lease
            .hydrate_owner(&view, candidate(), contract(), "native-checker-v1")
            .unwrap();
        assert_eq!(owner.provenance(), lease.provenance());
        let mut stale = view.clone();
        stale.revision += 1;
        assert!(matches!(
            lease.hydrate_owner(&stale, candidate(), contract(), "native-checker-v1"),
            Err(StoreError::Conflict)
        ));
        let mut stale = view.clone();
        stale.current_candidate = Some(CandidateId::new("other").unwrap());
        assert!(matches!(
            lease.hydrate_owner(&stale, candidate(), contract(), "native-checker-v1"),
            Err(StoreError::Conflict)
        ));
        assert!(lease
            .hydrate_owner(&view, candidate(), contract(), " ")
            .is_err());
    }
}
