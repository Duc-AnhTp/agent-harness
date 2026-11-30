//! Explicit demonstration data, never a production checker or engine adapter.
//! Bytes really are hashed and persisted; observations remain synthetic.
use crate::records::{digest_bytes, invalid, parse_contract, PolicyConfiguration};
use harness_application::persistence::{RunRegistration, StoreError};
use harness_application::verification::{CollectedEvidence, VerificationCommit};
use harness_domain::*;
use serde_json::json;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Scenario {
    Pass,
    Fail,
    Missing,
    Stale,
    Unknown,
    Denied,
}

pub fn policy() -> PolicyConfiguration {
    PolicyConfiguration {
        schema_version: 1,
        project_id: "demo-project".into(),
        revision: 1,
        owner: "local-owner".into(),
        allowed_engines: vec!["synthetic".into()],
        require_sandbox: false,
        run_token_limit: 1000,
        attempt_token_limit: 500,
    }
}
pub fn contract() -> Result<AcceptanceContract, StoreError> {
    parse_contract(&serde_json::to_vec(&json!({"schema_version":2,"id":"demo-contract","version":1,"requirements":[{"criterion_id":"behavior","description":"Synthetic behavior must return exit code zero","checker":{"verifier_id":"synthetic-checker","version":"1","digest":digest_bytes(b"synthetic checker v1")?.as_str()},"expected":{"kind":"exit_code","value":0},"coverage":["synthetic:behavior"]}]})).map_err(invalid)?)
}
pub fn scope(run_id: &str, attempt_id: &str) -> Result<ExecutionScope, StoreError> {
    ExecutionScope::new(
        ProjectId::new("demo-project").map_err(invalid)?,
        TaskId::new("demo-task").map_err(invalid)?,
        1,
        RunId::new(run_id).map_err(invalid)?,
        StepExecutionId::new(format!("{run_id}:implementation")).map_err(invalid)?,
        AttemptId::new(attempt_id).map_err(invalid)?,
    )
    .map_err(invalid)
}
pub fn registration(scope: &ExecutionScope, contract: AcceptanceContract) -> RunRegistration {
    RunRegistration {
        scope: scope.run_scope().clone(),
        title: "Synthetic acceptance fixture".into(),
        contract,
    }
}
pub fn candidate(
    scope: &ExecutionScope,
    contract: &AcceptanceContract,
) -> Result<(Candidate, Vec<u8>), StoreError> {
    let bytes=serde_json::to_vec(&json!({"synthetic":true,"attempt_id":scope.attempt_id().as_str(),"files":[{"path":"fixture.txt","sha256":digest_bytes(b"synthetic source bytes")?.as_str()}]})).map_err(invalid)?;
    let candidate = Candidate::new(
        CandidateId::new(format!("{}:candidate", scope.attempt_id())).map_err(invalid)?,
        scope.clone(),
        digest_bytes(&bytes)?,
        contract.id().clone(),
        contract.version(),
        contract.digest().clone(),
    )
    .map_err(invalid)?;
    Ok((candidate, bytes))
}
pub fn verification(
    candidate: &Candidate,
    contract: &AcceptanceContract,
    provenance: &VerificationProvenance,
    scenario: Scenario,
) -> Result<VerificationCommit, StoreError> {
    let mut collected = Vec::new();
    if scenario != Scenario::Missing {
        for requirement in contract.requirements() {
            let result = ObservedResult::ExitCode(if scenario == Scenario::Fail { 1 } else { 0 });
            let bytes=serde_json::to_vec(&json!({"synthetic":true,"candidate":candidate.id().as_str(),"criterion":requirement.criterion_id().as_str(),"result":if scenario==Scenario::Fail {"failed"} else {"passed"}})).map_err(invalid)?;
            let digest = digest_bytes(&bytes)?;
            let invocation = TrustedInvocation::completed(
                InvocationId::new(format!(
                    "{}:{}:invocation",
                    provenance.verification_id,
                    requirement.criterion_id()
                ))
                .map_err(invalid)?,
                candidate.clone(),
                requirement.criterion_id().clone(),
                requirement.checker().clone(),
                result.clone(),
                requirement.coverage().clone(),
                digest.clone(),
            )
            .with_verification(provenance.clone());
            let raw = RawEvidence {
                id: EvidenceId::new(format!(
                    "{}:{}:evidence",
                    provenance.verification_id,
                    requirement.criterion_id()
                ))
                .map_err(invalid)?,
                scope: candidate.scope().clone(),
                invocation_id: invocation.id().clone(),
                candidate_id: candidate.id().clone(),
                candidate_digest: if scenario == Scenario::Stale {
                    digest_bytes(b"stale candidate")?
                } else {
                    candidate.manifest_digest().clone()
                },
                contract_id: contract.id().clone(),
                contract_version: contract.version(),
                contract_digest: contract.digest().clone(),
                criterion_id: requirement.criterion_id().clone(),
                checker: requirement.checker().clone(),
                observed: result,
                coverage: requirement.coverage().clone(),
                artifact_digest: digest.clone(),
            };
            collected.push(
                CollectedEvidence::ingest(
                    raw,
                    invocation,
                    ArtifactReceipt::new(digest, bytes.len() as u64),
                    bytes,
                    candidate,
                    contract,
                )
                .map_err(invalid)?,
            );
        }
    }
    Ok(VerificationCommit::evaluate(
        DecisionId::new(format!("{}:decision", provenance.verification_id)).map_err(invalid)?,
        provenance.clone(),
        contract.clone(),
        candidate.clone(),
        collected,
    ))
}

/// Explicitly synthetic stages implementing the same application orchestration
/// boundary. No OS process, agent, checker or real credentials are accessed.
pub struct SyntheticStages(pub Scenario);
impl harness_application::run_executor::ImplementationStage for SyntheticStages {
    fn build(
        &self,
        permit: harness_application::execution::DispatchPermit,
        contract: AcceptanceContract,
    ) -> harness_application::execution::BoxFuture<
        '_,
        Result<harness_application::run_executor::BuiltCandidate, Failure>,
    > {
        Box::pin(async move {
            if permit.boundary() != harness_application::authorization::ExecutionBoundary::Synthetic
            {
                return Err(Failure::new(
                    FailureCause::Policy,
                    EffectCertainty::NoEffect,
                    "synthetic stage requires synthetic boundary",
                ));
            }
            let request = permit.into_request();
            request.validate()?;
            if self.0 == Scenario::Unknown {
                return Err(Failure::new(
                    FailureCause::Infrastructure,
                    EffectCertainty::Unknown,
                    "injected lost execution response",
                ));
            }
            let (candidate, manifest) = candidate(&request.scope, &contract).map_err(|e| {
                Failure::new(
                    FailureCause::Infrastructure,
                    EffectCertainty::NoEffect,
                    e.to_string(),
                )
            })?;
            Ok(harness_application::run_executor::BuiltCandidate {
                candidate,
                manifest,
                observed_tokens: Some(100),
            })
        })
    }
}
impl harness_application::run_executor::VerificationStage for SyntheticStages {
    fn collect(
        &self,
        permit: harness_application::run_executor::VerificationPermit,
    ) -> harness_application::execution::BoxFuture<
        '_,
        Result<(VerificationCommit, Option<u64>), Failure>,
    > {
        Box::pin(async move {
            let (provenance, candidate, contract) = permit.into_inputs();
            let commit = verification(&candidate, &contract, &provenance, self.0).map_err(|e| {
                Failure::new(
                    FailureCause::Protocol,
                    EffectCertainty::Confirmed,
                    e.to_string(),
                )
            })?;
            Ok((commit, Some(20)))
        })
    }
}
