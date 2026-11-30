use crate::{
    AcceptanceContract, Candidate, CandidateId, CheckerSpec, ContractId, Coverage, CriterionId,
    Digest, EvidenceId, ExecutionScope, InvocationId, ObservedResult, VerificationId,
};
use std::fmt;

/// Untrusted claim decoded from a worker/runner. It is never accepted directly
/// by the gate, even when all claimed fields appear well formed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RawEvidence {
    pub id: EvidenceId,
    pub scope: ExecutionScope,
    pub invocation_id: InvocationId,
    pub candidate_id: CandidateId,
    pub candidate_digest: Digest,
    pub contract_id: ContractId,
    pub contract_version: u64,
    pub contract_digest: Digest,
    pub criterion_id: CriterionId,
    pub checker: CheckerSpec,
    pub observed: ObservedResult,
    pub coverage: Coverage,
    pub artifact_digest: Digest,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VerificationProvenance {
    pub verification_id: VerificationId,
    pub verifier_execution_id: InvocationId,
}

/// Receipt made by the trusted collector after an invocation has terminated.
/// Callers inside the control plane are trusted; this constructor is NOT an
/// authentication mechanism and must never be exposed as a client command.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TrustedInvocation {
    id: InvocationId,
    verification: Option<VerificationProvenance>,
    candidate: Candidate,
    criterion_id: CriterionId,
    checker: CheckerSpec,
    observed: ObservedResult,
    coverage: Coverage,
    artifact_digest: Digest,
}
impl TrustedInvocation {
    pub fn completed(
        id: InvocationId,
        candidate: Candidate,
        criterion_id: CriterionId,
        checker: CheckerSpec,
        observed: ObservedResult,
        coverage: Coverage,
        artifact_digest: Digest,
    ) -> Self {
        Self {
            id,
            verification: None,
            candidate,
            criterion_id,
            checker,
            observed,
            coverage,
            artifact_digest,
        }
    }
    /// Trusted collector binds the invocation before evidence ingestion.
    pub fn with_verification(mut self, provenance: VerificationProvenance) -> Self {
        self.verification = Some(provenance);
        self
    }
    pub fn verification(&self) -> Option<&VerificationProvenance> {
        self.verification.as_ref()
    }
    pub fn id(&self) -> &InvocationId {
        &self.id
    }
    pub fn candidate(&self) -> &Candidate {
        &self.candidate
    }
    pub fn criterion_id(&self) -> &CriterionId {
        &self.criterion_id
    }
    pub fn checker(&self) -> &CheckerSpec {
        &self.checker
    }
    pub fn observed(&self) -> &ObservedResult {
        &self.observed
    }
    pub fn coverage(&self) -> &Coverage {
        &self.coverage
    }
    pub fn artifact_digest(&self) -> &Digest {
        &self.artifact_digest
    }
}

/// Actual digest and length from the trusted artifact store's byte ingestion.
/// A client-supplied digest alone is not an ArtifactReceipt.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArtifactReceipt {
    digest: Digest,
    byte_count: u64,
}
impl ArtifactReceipt {
    pub fn new(digest: Digest, byte_count: u64) -> Self {
        Self { digest, byte_count }
    }
    pub fn digest(&self) -> &Digest {
        &self.digest
    }
    pub fn byte_count(&self) -> u64 {
        self.byte_count
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EvidenceError {
    WrongScope,
    WrongCandidate,
    WrongContract,
    UnknownCriterion,
    WrongInvocation,
    WrongChecker,
    ResultMismatch,
    CoverageMismatch,
    ArtifactMismatch,
}
impl fmt::Display for EvidenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "evidence ingestion rejected: {self:?}")
    }
}
impl std::error::Error for EvidenceError {}

/// Validated provenance, not necessarily a passing result. Private fields keep
/// protocol decoders from constructing this type without the ingestion checks.
///
/// ```compile_fail
/// use harness_domain::{RawEvidence, VerifiedEvidence};
/// fn forge(raw: RawEvidence) -> VerifiedEvidence {
///     VerifiedEvidence { raw, artifact_bytes: 0 }
/// }
/// ```
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VerifiedEvidence {
    raw: RawEvidence,
    artifact_bytes: u64,
}
impl VerifiedEvidence {
    pub fn validate(
        raw: RawEvidence,
        invocation: &TrustedInvocation,
        artifact: &ArtifactReceipt,
        candidate: &Candidate,
        contract: &AcceptanceContract,
    ) -> Result<Self, EvidenceError> {
        if &raw.scope != candidate.scope() || invocation.candidate.scope() != candidate.scope() {
            return Err(EvidenceError::WrongScope);
        }
        if &raw.candidate_id != candidate.id()
            || &raw.candidate_digest != candidate.manifest_digest()
            || &invocation.candidate != candidate
        {
            return Err(EvidenceError::WrongCandidate);
        }
        if !candidate.matches_contract(contract)
            || raw.contract_id != *contract.id()
            || raw.contract_version != contract.version()
            || raw.contract_digest != *contract.digest()
        {
            return Err(EvidenceError::WrongContract);
        }
        let requirement = contract
            .requirement(&raw.criterion_id)
            .ok_or(EvidenceError::UnknownCriterion)?;
        if raw.invocation_id != invocation.id || raw.criterion_id != invocation.criterion_id {
            return Err(EvidenceError::WrongInvocation);
        }
        if &raw.checker != requirement.checker() || raw.checker != invocation.checker {
            return Err(EvidenceError::WrongChecker);
        }
        if raw.observed != invocation.observed {
            return Err(EvidenceError::ResultMismatch);
        }
        if raw.coverage != invocation.coverage {
            return Err(EvidenceError::CoverageMismatch);
        }
        if raw.artifact_digest != *artifact.digest()
            || raw.artifact_digest != invocation.artifact_digest
        {
            return Err(EvidenceError::ArtifactMismatch);
        }
        Ok(Self {
            raw,
            artifact_bytes: artifact.byte_count,
        })
    }
    pub fn id(&self) -> &EvidenceId {
        &self.raw.id
    }
    pub fn scope(&self) -> &ExecutionScope {
        &self.raw.scope
    }
    pub fn invocation_id(&self) -> &InvocationId {
        &self.raw.invocation_id
    }
    pub fn candidate_id(&self) -> &CandidateId {
        &self.raw.candidate_id
    }
    pub fn candidate_digest(&self) -> &Digest {
        &self.raw.candidate_digest
    }
    pub fn contract_id(&self) -> &ContractId {
        &self.raw.contract_id
    }
    pub fn contract_version(&self) -> u64 {
        self.raw.contract_version
    }
    pub fn contract_digest(&self) -> &Digest {
        &self.raw.contract_digest
    }
    pub fn criterion_id(&self) -> &CriterionId {
        &self.raw.criterion_id
    }
    pub fn checker(&self) -> &CheckerSpec {
        &self.raw.checker
    }
    pub fn observed(&self) -> &ObservedResult {
        &self.raw.observed
    }
    pub fn coverage(&self) -> &Coverage {
        &self.raw.coverage
    }
    pub fn artifact_digest(&self) -> &Digest {
        &self.raw.artifact_digest
    }
    pub fn artifact_bytes(&self) -> u64 {
        self.artifact_bytes
    }
}
