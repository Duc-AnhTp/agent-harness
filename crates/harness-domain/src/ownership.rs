//! Identities restored from the durable journal. These values describe current
//! ownership; they are not authorization credentials or permission to spawn.
use crate::scope::nonempty;
use crate::{
    AcceptanceContract, Candidate, DomainError, TrustedInvocation, VerificationProvenance,
};

/// The exact persisted version at which an owner was observed. A journal must
/// compare both fields in its mutation transaction, even after domain validation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DurableOwnershipVersion {
    revision: u64,
    fence: u64,
}
impl DurableOwnershipVersion {
    pub fn new(revision: u64, fence: u64) -> Result<Self, DomainError> {
        if revision == 0 || fence == 0 {
            return Err(DomainError::ZeroVersion);
        }
        Ok(Self { revision, fence })
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn fence(&self) -> u64 {
        self.fence
    }
}

/// A verifier owns an exact frozen candidate and contract under its own
/// verification/invocation identity. Builder ownership cannot substitute for it.
/// Construction is for trusted storage hydration only; storage and the native
/// supervisor must still enforce a one-time durable dispatch claim.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VerificationOwner {
    provenance: VerificationProvenance,
    candidate: Candidate,
    contract: AcceptanceContract,
    verifier_profile: String,
    version: DurableOwnershipVersion,
}
impl VerificationOwner {
    pub fn hydrate(
        provenance: VerificationProvenance,
        candidate: Candidate,
        contract: AcceptanceContract,
        verifier_profile: impl Into<String>,
        version: DurableOwnershipVersion,
    ) -> Result<Self, DomainError> {
        let verifier_profile = verifier_profile.into();
        nonempty(&verifier_profile, "verifier profile")?;
        if !candidate.matches_contract(&contract) {
            return Err(DomainError::ScopeMismatch);
        }
        Ok(Self {
            provenance,
            candidate,
            contract,
            verifier_profile,
            version,
        })
    }
    pub fn provenance(&self) -> &VerificationProvenance {
        &self.provenance
    }
    pub fn candidate(&self) -> &Candidate {
        &self.candidate
    }
    pub fn contract(&self) -> &AcceptanceContract {
        &self.contract
    }
    pub fn verifier_profile(&self) -> &str {
        &self.verifier_profile
    }
    pub fn version(&self) -> DurableOwnershipVersion {
        self.version
    }
    /// Validate an independently collected invocation before evidence ingestion.
    /// An invocation without the exact QA provenance is never a verifier result.
    pub fn assert_invocation(&self, invocation: &TrustedInvocation) -> Result<(), DomainError> {
        if invocation.verification() != Some(&self.provenance)
            || invocation.candidate() != &self.candidate
        {
            return Err(DomainError::ScopeMismatch);
        }
        let requirement = self
            .contract
            .requirement(invocation.criterion_id())
            .ok_or(DomainError::ScopeMismatch)?;
        if requirement.checker() != invocation.checker() {
            return Err(DomainError::ScopeMismatch);
        }
        Ok(())
    }
}
