//! One native run through durable ownership, supervised processes and a separate
//! checker. Ports keep process/filesystem/hash implementations outside core.
mod driver;
mod stages;

pub use crate::native_process::identity_text;
pub use driver::NativeExecutionDriver;
pub use stages::{
    NativeBuilderStage, NativeBuiltCandidate, NativeCheckerStage, NativeExecutionSpec,
    NativeVerifiedCandidate, ProcessReceiptCodec,
};

use crate::authorization::{
    AuthenticatedPrincipal, Authorizer, ExecutionBoundary, PolicyRepository,
};
use crate::native_journal::NativeOwner;
use crate::native_process::IsolationProfile;
use crate::persistence::{
    NativeWorkflowStore, RunRegistration, RunView, StoreError, VerificationRequest,
    VerificationStart,
};
use harness_domain::{EngineId, ExecutionScope, InvocationId, VerificationId};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeCheckpoint {
    AfterIntent,
    AfterClaim,
    AfterSpawn,
    AfterExit,
    AfterEffect,
    AfterUsage,
    AfterFreeze,
    AfterDecision,
}
pub trait NativeCheckpoints: Send + Sync {
    /// Fault testing only. A production composition uses NoNativeFaults.
    fn reached(&self, role: &str, checkpoint: NativeCheckpoint);
}
pub struct NoNativeFaults;
impl NativeCheckpoints for NoNativeFaults {
    fn reached(&self, _: &str, _: NativeCheckpoint) {}
}

pub struct NativeRunCommand {
    pub registration: RunRegistration,
    pub scope: ExecutionScope,
    pub engine: EngineId,
    pub boundary: ExecutionBoundary,
    pub builder_tokens: u64,
    pub verification_tokens: u64,
    pub verification_id: VerificationId,
    pub verifier_execution_id: InvocationId,
    pub verifier_profile: String,
}
pub struct NativeRunResult {
    pub view: RunView,
    pub native_complete: bool,
    pub detail_code: Option<String>,
}
pub struct NativeRunExecutor<'a> {
    pub store: &'a dyn NativeWorkflowStore,
    pub maintenance: &'a dyn crate::maintenance::BuilderAbandonmentStore,
    pub policies: &'a dyn PolicyRepository,
    pub builder: &'a dyn NativeBuilderStage,
    pub checker: &'a dyn NativeCheckerStage,
    pub execution: NativeExecutionDriver<'a>,
}
impl NativeRunExecutor<'_> {
    pub async fn run_once(
        &self,
        principal: &AuthenticatedPrincipal,
        command: NativeRunCommand,
    ) -> Result<NativeRunResult, StoreError> {
        if command.registration.scope != *command.scope.run_scope()
            || command.boundary == ExecutionBoundary::Synthetic
        {
            return Err(StoreError::Conflict);
        }
        let grant = Authorizer::new(self.policies)
            .authorize_attempt(
                principal,
                command.scope.clone(),
                command.engine.clone(),
                command.builder_tokens,
                command.boundary,
            )
            .await
            .map_err(|_| StoreError::AuthorizationDenied("native attempt authorization denied"))?;
        let profile = if command.boundary == ExecutionBoundary::VerifiedSandbox {
            IsolationProfile::Restricted
        } else {
            IsolationProfile::ControlledFixture
        };
        let capability = self.execution.capability(profile).await;
        if !capability.available
            || (profile == IsolationProfile::Restricted
                && (!capability.protects_control_state || !capability.contains_descendants))
        {
            return Err(StoreError::AuthorizationDenied(
                "native isolation capability unavailable",
            ));
        }
        let contract = command.registration.contract.clone();
        let initial = self
            .store
            .create_run(principal, command.registration)
            .await?;
        let lease = self
            .store
            .begin_attempt(grant, initial.revision, initial.fence)
            .await?;
        // This use case creates a fresh run and never retries or resumes it.
        // Its full durable history is exactly the successfully reserved attempt.
        let current = self.store.load_run(command.scope.run_id()).await?;
        let mut hydrated = lease.hydrate_running(
            &current,
            contract.clone(),
            command.engine,
            [command.scope.attempt_id().clone()],
            [],
        )?;
        let builder_id = format!("{}:native-builder", command.scope.attempt_id());
        let builder = match self
            .builder
            .prepare_builder(&command.scope, &contract)
            .await
        {
            Ok(spec) => spec,
            Err(error) => {
                self.maintenance
                    .abandon_unclaimed_builder(
                        principal,
                        lease,
                        "native_preparation_failed_before_claim".into(),
                    )
                    .await?;
                return self.incomplete(command.scope.run_id(), error).await;
            }
        };
        let builder_receipt = match self
            .execution
            .execute(
                principal,
                &builder_id,
                NativeOwner::Builder(lease.clone()),
                builder,
            )
            .await
        {
            Ok(receipt) => receipt,
            Err(error) => return self.incomplete(command.scope.run_id(), error).await,
        };
        let built = match self
            .builder
            .collect_builder(&command.scope, &contract, &builder_receipt)
            .await
        {
            Ok(result) => result,
            Err(error) => {
                self.execution
                    .quarantine(principal, &builder_id, "builder_collection_failed")
                    .await?;
                return self.incomplete(command.scope.run_id(), error).await;
            }
        };
        let tokens = self
            .execution
            .complete(
                principal,
                &builder_id,
                "builder",
                built.candidate.manifest_digest().clone(),
                built.usage,
            )
            .await?;
        hydrated
            .attempt
            .succeed()
            .map_err(|error| StoreError::Invalid(error.to_string()))?;
        hydrated
            .run
            .await_verification(&hydrated.owner, built.candidate.clone(), &hydrated.attempt)
            .map_err(|error| StoreError::Invalid(error.to_string()))?;
        let view = self
            .store
            .freeze_candidate(lease, built.candidate.clone(), built.manifest, Some(tokens))
            .await?;
        self.execution
            .checkpoint("builder", NativeCheckpoint::AfterFreeze);
        let candidate = built.candidate;
        let verification = self
            .store
            .begin_verification(
                principal,
                view.scope.run_id(),
                view.revision,
                VerificationRequest {
                    id: command.verification_id,
                    candidate_id: candidate.id().clone(),
                    verifier_execution_id: command.verifier_execution_id,
                    verifier_profile: command.verifier_profile.clone(),
                    reserved_tokens: command.verification_tokens,
                },
                VerificationStart::ReserveOnly,
            )
            .await?;
        let current = self.store.load_run(command.scope.run_id()).await?;
        let owner = verification.hydrate_owner(
            &current,
            candidate.clone(),
            contract.clone(),
            command.verifier_profile,
        )?;
        let checker_id = format!("{}:native-checker", verification.id());
        let checker = match self
            .checker
            .prepare_checker(&candidate, &contract, verification.provenance())
            .await
        {
            Ok(spec) => spec,
            Err(error) => {
                self.store
                    .abandon_unclaimed_verification(
                        principal,
                        verification,
                        "native_checker_preparation_failed_before_claim".into(),
                    )
                    .await?;
                return self.incomplete(command.scope.run_id(), error).await;
            }
        };
        let checker_receipt = match self
            .execution
            .execute(
                principal,
                &checker_id,
                NativeOwner::Verification(verification.clone()),
                checker,
            )
            .await
        {
            Ok(receipt) => receipt,
            Err(error) => return self.incomplete(command.scope.run_id(), error).await,
        };
        let verified = match self
            .checker
            .collect_checker(
                &candidate,
                &contract,
                verification.provenance(),
                &checker_receipt,
            )
            .await
        {
            Ok(value) => value,
            Err(error) => {
                self.execution
                    .quarantine(principal, &checker_id, "checker_collection_failed")
                    .await?;
                return self.incomplete(command.scope.run_id(), error).await;
            }
        };
        for evidence in verified.commit.collected() {
            owner
                .assert_invocation(evidence.invocation())
                .map_err(|error| StoreError::Invalid(error.to_string()))?;
        }
        let tokens = self
            .execution
            .complete(
                principal,
                &checker_id,
                "verification",
                verified.effect_digest,
                verified.usage,
            )
            .await?;
        let mut qa = harness_domain::WorkflowRun::hydrate_awaiting_verification(
            owner.clone(),
            [command.scope.attempt_id().clone()],
            [verification.id().clone()],
        )
        .map_err(|error| StoreError::Invalid(error.to_string()))?;
        qa.apply_verification_decision(&owner, verified.commit.decision())
            .map_err(|error| StoreError::Invalid(error.to_string()))?;
        let view = self
            .store
            .commit_verification(verification, verified.commit, Some(tokens))
            .await?;
        self.execution
            .checkpoint("verification", NativeCheckpoint::AfterDecision);
        Ok(NativeRunResult {
            view,
            native_complete: true,
            detail_code: None,
        })
    }

    async fn incomplete(
        &self,
        run: &harness_domain::RunId,
        error: StoreError,
    ) -> Result<NativeRunResult, StoreError> {
        Ok(NativeRunResult {
            view: self.store.load_run(run).await?,
            native_complete: false,
            detail_code: Some(error.to_string()),
        })
    }
}
