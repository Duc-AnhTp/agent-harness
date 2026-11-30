//! The collector reads actual artifact bytes; the gate never consumes agent text.
use harness_domain::{
    AcceptanceContract, AcceptanceDecision, ArtifactReceipt, Candidate, DecisionId, EvidenceError,
    RawEvidence, TrustedInvocation, VerificationProvenance, VerifiedEvidence,
};

#[derive(Clone, Debug)]
pub struct CollectedEvidence {
    invocation: TrustedInvocation,
    evidence: VerifiedEvidence,
    bytes: Vec<u8>,
}
impl CollectedEvidence {
    /// Trusted adapter must calculate receipt from `bytes`. Persistence checks
    /// that digest again before storing; user-facing DTOs cannot create a commit.
    pub fn ingest(
        raw: RawEvidence,
        invocation: TrustedInvocation,
        receipt: ArtifactReceipt,
        bytes: Vec<u8>,
        candidate: &Candidate,
        contract: &AcceptanceContract,
    ) -> Result<Self, EvidenceError> {
        if receipt.byte_count() != bytes.len() as u64 {
            return Err(EvidenceError::ArtifactMismatch);
        }
        let evidence = VerifiedEvidence::validate(raw, &invocation, &receipt, candidate, contract)?;
        Ok(Self {
            invocation,
            evidence,
            bytes,
        })
    }
    pub fn invocation(&self) -> &TrustedInvocation {
        &self.invocation
    }
    pub fn evidence(&self) -> &VerifiedEvidence {
        &self.evidence
    }
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

#[derive(Clone, Debug)]
pub struct VerificationCommit {
    provenance: VerificationProvenance,
    contract: AcceptanceContract,
    candidate: Candidate,
    collected: Vec<CollectedEvidence>,
    decision: AcceptanceDecision,
}
impl VerificationCommit {
    pub fn evaluate(
        id: DecisionId,
        provenance: VerificationProvenance,
        contract: AcceptanceContract,
        candidate: Candidate,
        collected: Vec<CollectedEvidence>,
    ) -> Self {
        let evidence: Vec<_> = collected.iter().map(|item| item.evidence.clone()).collect();
        let decision = AcceptanceDecision::new(id, &contract, &candidate, &evidence);
        Self {
            provenance,
            contract,
            candidate,
            collected,
            decision,
        }
    }
    pub fn provenance(&self) -> &VerificationProvenance {
        &self.provenance
    }
    pub fn contract(&self) -> &AcceptanceContract {
        &self.contract
    }
    pub fn candidate(&self) -> &Candidate {
        &self.candidate
    }
    pub fn collected(&self) -> &[CollectedEvidence] {
        &self.collected
    }
    pub fn decision(&self) -> &AcceptanceDecision {
        &self.decision
    }
}
