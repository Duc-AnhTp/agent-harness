//! Single application orchestration entry point for the sequential S1.1 slice.
//! UI/transport code supplies commands and trusted providers, not transitions.
use crate::authorization::{
    AuthenticatedPrincipal, AuthorizationError, Authorizer, ExecutionBoundary, PolicyRepository,
};
use crate::execution::{BoxFuture, DispatchPermit, ExecutionRequest};
use crate::persistence::{
    RunRegistration, RunView, StateStore, StoreError, VerificationLease,
    VerificationLifecycleStore, VerificationRequest, VerificationStart, VerificationStore,
};
use crate::verification::VerificationCommit;
use harness_domain::{AcceptanceContract, Candidate, Failure, InvocationId, VerificationId};

pub struct BuiltCandidate {
    pub candidate: Candidate,
    pub manifest: Vec<u8>,
    pub observed_tokens: Option<u64>,
}
pub trait ImplementationStage: Send + Sync {
    fn build(
        &self,
        permit: DispatchPermit,
        contract: AcceptanceContract,
    ) -> BoxFuture<'_, Result<BuiltCandidate, Failure>>;
}
/// Move-only authority for a single verification dispatch, minted after commit.
/// Only synthetic verification is enabled at this stage. A reloadable lease
/// carries identity for persistence, not permission to execute a checker.
pub struct VerificationPermit {
    lease: VerificationLease,
    candidate: Candidate,
    contract: AcceptanceContract,
}
impl VerificationPermit {
    pub async fn claim(
        store: &(impl VerificationStore + ?Sized),
        principal: &AuthenticatedPrincipal,
        lease: &VerificationLease,
        candidate: Candidate,
        contract: AcceptanceContract,
    ) -> Result<Self, StoreError> {
        store
            .claim_verification_dispatch(principal, lease, &candidate, &contract)
            .await?;
        Ok(Self {
            lease: lease.clone(),
            candidate,
            contract,
        })
    }
    /// Reserve and claim in one durable transaction for immediate execution.
    /// Both records are committed before returning; losing the response still
    /// requires reconciliation and never permits a blind second dispatch.
    pub async fn reserve_and_claim(
        store: &(impl VerificationLifecycleStore + ?Sized),
        principal: &AuthenticatedPrincipal,
        run: &harness_domain::RunId,
        revision: u64,
        request: VerificationRequest,
        candidate: Candidate,
        contract: AcceptanceContract,
    ) -> Result<(VerificationLease, Self), StoreError> {
        let lease = store
            .begin_verification(
                principal,
                run,
                revision,
                request,
                VerificationStart::Claim {
                    candidate: &candidate,
                    contract: &contract,
                },
            )
            .await?;
        Ok((
            lease.clone(),
            Self {
                lease,
                candidate,
                contract,
            },
        ))
    }
    pub fn into_inputs(
        self,
    ) -> (
        harness_domain::VerificationProvenance,
        Candidate,
        AcceptanceContract,
    ) {
        (
            self.lease.provenance().clone(),
            self.candidate,
            self.contract,
        )
    }
}
pub trait VerificationStage: Send + Sync {
    fn collect(
        &self,
        permit: VerificationPermit,
    ) -> BoxFuture<'_, Result<(VerificationCommit, Option<u64>), Failure>>;
}
pub struct RunCommand {
    pub registration: RunRegistration,
    pub request: ExecutionRequest,
    pub boundary: ExecutionBoundary,
    pub builder_tokens: u64,
    pub verification_tokens: u64,
    pub verification_id: VerificationId,
    pub verifier_execution_id: InvocationId,
    pub verifier_profile: String,
}
pub struct RunResult {
    pub view: RunView,
    pub detail: Option<String>,
}
pub struct RunExecutor<'a> {
    store: &'a dyn StateStore,
    policies: &'a dyn PolicyRepository,
}
impl<'a> RunExecutor<'a> {
    pub fn new(store: &'a dyn StateStore, policies: &'a dyn PolicyRepository) -> Self {
        Self { store, policies }
    }

    /// One sequential implementation + verification. It does not auto-retry,
    /// infer completion, or implement a live process supervisor.
    pub async fn run_once(
        &self,
        principal: &AuthenticatedPrincipal,
        command: RunCommand,
        builder: &dyn ImplementationStage,
        verifier: &dyn VerificationStage,
    ) -> Result<RunResult, StoreError> {
        if command.registration.scope != *command.request.scope.run_scope() {
            return Err(StoreError::Conflict);
        }
        command
            .request
            .validate()
            .map_err(|e| StoreError::Invalid(e.to_string()))?;
        let contract = command.registration.contract.clone();
        let scope = command.request.scope.clone();
        // Reject an unauthorized execution request before registering any business
        // state. The store independently checks intake authority in its transaction.
        let grant = Authorizer::new(self.policies)
            .authorize_attempt(
                principal,
                scope,
                command.request.selection.engine_id.clone(),
                command.builder_tokens,
                command.boundary,
            )
            .await
            .map_err(|error| match error {
                AuthorizationError::Store(error) => error,
                AuthorizationError::Denied(reason) => StoreError::AuthorizationDenied(reason),
            })?;
        let view = self
            .store
            .create_run(principal, command.registration)
            .await?;
        let lease = self
            .store
            .begin_attempt(grant, view.revision, view.fence)
            .await?;
        // A failed claim may have lost its acknowledgement. Do not start a
        // second invocation; the caller must load durable state and reconcile.
        let permit = DispatchPermit::claim(self.store, &lease, command.request).await?;
        let built = match builder.build(permit, contract.clone()).await {
            Ok(built) => built,
            Err(error) => {
                let detail = error.to_string();
                let view = self.store.record_failure(lease, error, None).await?;
                return Ok(RunResult {
                    view,
                    detail: Some(detail),
                });
            }
        };
        let candidate = built.candidate;
        let view = self
            .store
            .freeze_candidate(
                lease,
                candidate.clone(),
                built.manifest,
                built.observed_tokens,
            )
            .await?;
        let request = VerificationRequest {
            id: command.verification_id,
            candidate_id: candidate.id().clone(),
            verifier_execution_id: command.verifier_execution_id,
            verifier_profile: command.verifier_profile,
            reserved_tokens: command.verification_tokens,
        };
        let (verification, permit) = VerificationPermit::reserve_and_claim(
            self.store,
            principal,
            view.scope.run_id(),
            view.revision,
            request,
            candidate,
            contract,
        )
        .await?;
        let (commit, observed) = match verifier.collect(permit).await {
            Ok(result) => result,
            Err(error) => {
                let detail = error.to_string();
                let view = self
                    .store
                    .interrupt_verification(verification, error, None)
                    .await?;
                return Ok(RunResult {
                    view,
                    detail: Some(detail),
                });
            }
        };
        let failures = commit
            .decision()
            .gate()
            .failures()
            .iter()
            .map(|f| format!("{f:?}"))
            .collect::<Vec<_>>()
            .join(", ");
        let view = self
            .store
            .commit_verification(verification, commit, observed)
            .await?;
        Ok(RunResult {
            view,
            detail: (!failures.is_empty()).then_some(failures),
        })
    }
}
