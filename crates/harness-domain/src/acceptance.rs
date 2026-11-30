use crate::scope::nonempty;
use crate::{
    CandidateId, ContractId, CriterionId, DecisionId, Digest, DomainError, ExecutionScope,
    VerifiedEvidence, VerifierId,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckerSpec {
    verifier_id: VerifierId,
    version: String,
    digest: Digest,
}
impl CheckerSpec {
    pub fn new(
        verifier_id: VerifierId,
        version: impl Into<String>,
        digest: Digest,
    ) -> Result<Self, DomainError> {
        let version = version.into();
        nonempty(&version, "checker version")?;
        Ok(Self {
            verifier_id,
            version,
            digest,
        })
    }
    pub fn verifier_id(&self) -> &VerifierId {
        &self.verifier_id
    }
    pub fn version(&self) -> &str {
        &self.version
    }
    pub fn digest(&self) -> &Digest {
        &self.digest
    }
}

/// Intentionally small deterministic vocabulary. Domain-specific runners may
/// normalize richer reports to these values; they cannot invent a new DSL here.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExpectedResult {
    ExitCode(i32),
    Boolean(bool),
    ExactText(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ObservedResult {
    ExitCode(i32),
    Boolean(bool),
    ExactText(String),
    Skipped,
    Error(String),
}
impl ExpectedResult {
    pub fn matches(&self, actual: &ObservedResult) -> bool {
        match (self, actual) {
            (Self::ExitCode(expected), ObservedResult::ExitCode(actual)) => expected == actual,
            (Self::Boolean(expected), ObservedResult::Boolean(actual)) => expected == actual,
            (Self::ExactText(expected), ObservedResult::ExactText(actual)) => expected == actual,
            _ => false,
        }
    }
}

/// Named coverage obligations, e.g. `unit:payment` or `api:POST /orders`.
/// These are semantic targets interpreted by a pinned checker, not percentages.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Coverage(BTreeSet<String>);
impl Coverage {
    pub fn new(targets: impl IntoIterator<Item = String>) -> Result<Self, ContractError> {
        let mut indexed = BTreeSet::new();
        for target in targets {
            nonempty(&target, "coverage target").map_err(ContractError::InvalidValue)?;
            if !indexed.insert(target) {
                return Err(ContractError::DuplicateCoverage);
            }
        }
        if indexed.is_empty() {
            return Err(ContractError::EmptyCoverage);
        }
        Ok(Self(indexed))
    }
    pub fn targets(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(String::as_str)
    }
    pub fn contains_all(&self, required: &Self) -> bool {
        self.0.is_superset(&required.0)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Requirement {
    criterion_id: CriterionId,
    description: String,
    checker: CheckerSpec,
    expected: ExpectedResult,
    coverage: Coverage,
}
impl Requirement {
    pub fn new(
        criterion_id: CriterionId,
        description: impl Into<String>,
        checker: CheckerSpec,
        expected: ExpectedResult,
        coverage: Coverage,
    ) -> Result<Self, ContractError> {
        let description = description.into();
        nonempty(&description, "criterion description").map_err(ContractError::InvalidValue)?;
        Ok(Self {
            criterion_id,
            description,
            checker,
            expected,
            coverage,
        })
    }
    pub fn criterion_id(&self) -> &CriterionId {
        &self.criterion_id
    }
    pub fn description(&self) -> &str {
        &self.description
    }
    pub fn checker(&self) -> &CheckerSpec {
        &self.checker
    }
    pub fn expected(&self) -> &ExpectedResult {
        &self.expected
    }
    pub fn coverage(&self) -> &Coverage {
        &self.coverage
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ContractError {
    ZeroVersion,
    EmptyRequirements,
    DuplicateCriterion(CriterionId),
    EmptyCoverage,
    DuplicateCoverage,
    InvalidValue(DomainError),
}
impl fmt::Display for ContractError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroVersion => f.write_str("contract version must be at least one"),
            Self::EmptyRequirements => f.write_str("contract must require at least one criterion"),
            Self::DuplicateCriterion(id) => write!(f, "duplicate criterion: {id}"),
            Self::EmptyCoverage => f.write_str("coverage must include at least one target"),
            Self::DuplicateCoverage => f.write_str("duplicate coverage target"),
            Self::InvalidValue(error) => error.fmt(f),
        }
    }
}
impl std::error::Error for ContractError {}

/// Immutable, versioned requirements. The trusted contract registry calculates
/// `digest` from its canonical stored bytes and freezes it before execution.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AcceptanceContract {
    id: ContractId,
    version: u64,
    digest: Digest,
    requirements: BTreeMap<CriterionId, Requirement>,
}
impl AcceptanceContract {
    pub fn new(
        id: ContractId,
        version: u64,
        digest: Digest,
        requirements: impl IntoIterator<Item = Requirement>,
    ) -> Result<Self, ContractError> {
        if version == 0 {
            return Err(ContractError::ZeroVersion);
        }
        let mut indexed = BTreeMap::new();
        for requirement in requirements {
            let key = requirement.criterion_id.clone();
            if indexed.insert(key.clone(), requirement).is_some() {
                return Err(ContractError::DuplicateCriterion(key));
            }
        }
        if indexed.is_empty() {
            return Err(ContractError::EmptyRequirements);
        }
        Ok(Self {
            id,
            version,
            digest,
            requirements: indexed,
        })
    }
    pub fn id(&self) -> &ContractId {
        &self.id
    }
    pub fn version(&self) -> u64 {
        self.version
    }
    pub fn digest(&self) -> &Digest {
        &self.digest
    }
    pub fn requirements(&self) -> impl Iterator<Item = &Requirement> {
        self.requirements.values()
    }
    pub fn requirement(&self, id: &CriterionId) -> Option<&Requirement> {
        self.requirements.get(id)
    }

    /// Only typed, ingested evidence is accepted here. Builder reports and raw
    /// engine events have no conversion to a successful gate.
    pub fn evaluate(&self, candidate: &Candidate, evidence: &[VerifiedEvidence]) -> GateReport {
        let mut failures = Vec::new();
        if !candidate.matches_contract(self) {
            failures.push(GateFailure::WrongContract);
        }
        let mut seen = BTreeSet::new();
        let mut evidence_ids = BTreeSet::new();
        let mut invocation_ids = BTreeSet::new();
        for item in evidence {
            if !evidence_ids.insert(item.id().clone()) {
                failures.push(GateFailure::DuplicateEvidenceIdentity(item.id().clone()));
            }
            if !invocation_ids.insert(item.invocation_id().clone()) {
                failures.push(GateFailure::ReusedInvocation(item.invocation_id().clone()));
            }
            let criterion = item.criterion_id().clone();
            if !seen.insert(criterion.clone()) {
                failures.push(GateFailure::DuplicateEvidence(criterion.clone()));
            }
            let Some(requirement) = self.requirement(&criterion) else {
                failures.push(GateFailure::UnknownCriterion(criterion));
                continue;
            };
            if item.scope() != candidate.scope()
                || item.candidate_id() != candidate.id()
                || item.candidate_digest() != candidate.manifest_digest()
            {
                failures.push(GateFailure::WrongCandidate(criterion.clone()));
            }
            if item.contract_id() != self.id()
                || item.contract_version() != self.version()
                || item.contract_digest() != self.digest()
            {
                failures.push(GateFailure::WrongContract);
            }
            if item.checker() != requirement.checker() {
                failures.push(GateFailure::WrongChecker(criterion.clone()));
            }
            match item.observed() {
                ObservedResult::Skipped => failures.push(GateFailure::Skipped(criterion.clone())),
                ObservedResult::Error(_) => {
                    failures.push(GateFailure::CheckerError(criterion.clone()))
                }
                actual if !requirement.expected().matches(actual) => {
                    failures.push(GateFailure::UnexpectedResult(criterion.clone()))
                }
                _ => {}
            }
            if !item.coverage().contains_all(requirement.coverage()) {
                failures.push(GateFailure::InsufficientCoverage(criterion));
            }
        }
        for criterion in self.requirements.keys() {
            if !seen.contains(criterion) {
                failures.push(GateFailure::MissingEvidence(criterion.clone()));
            }
        }
        GateReport { failures }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Candidate {
    id: CandidateId,
    scope: ExecutionScope,
    manifest_digest: Digest,
    contract_id: ContractId,
    contract_version: u64,
    contract_digest: Digest,
}
impl Candidate {
    pub fn new(
        id: CandidateId,
        scope: ExecutionScope,
        manifest_digest: Digest,
        contract_id: ContractId,
        contract_version: u64,
        contract_digest: Digest,
    ) -> Result<Self, DomainError> {
        if contract_version == 0 {
            return Err(DomainError::ZeroVersion);
        }
        Ok(Self {
            id,
            scope,
            manifest_digest,
            contract_id,
            contract_version,
            contract_digest,
        })
    }
    pub fn id(&self) -> &CandidateId {
        &self.id
    }
    pub fn scope(&self) -> &ExecutionScope {
        &self.scope
    }
    pub fn manifest_digest(&self) -> &Digest {
        &self.manifest_digest
    }
    pub fn contract_id(&self) -> &ContractId {
        &self.contract_id
    }
    pub fn contract_version(&self) -> u64 {
        self.contract_version
    }
    pub fn contract_digest(&self) -> &Digest {
        &self.contract_digest
    }
    pub fn matches_contract(&self, contract: &AcceptanceContract) -> bool {
        self.contract_id == contract.id
            && self.contract_version == contract.version
            && self.contract_digest == contract.digest
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GateFailure {
    WrongContract,
    DuplicateEvidenceIdentity(crate::EvidenceId),
    ReusedInvocation(crate::InvocationId),
    MissingEvidence(CriterionId),
    DuplicateEvidence(CriterionId),
    UnknownCriterion(CriterionId),
    WrongCandidate(CriterionId),
    WrongChecker(CriterionId),
    UnexpectedResult(CriterionId),
    Skipped(CriterionId),
    CheckerError(CriterionId),
    InsufficientCoverage(CriterionId),
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GateReport {
    failures: Vec<GateFailure>,
}
impl GateReport {
    pub fn passed(&self) -> bool {
        self.failures.is_empty()
    }
    pub fn failures(&self) -> &[GateFailure] {
        &self.failures
    }
    /// Missing checks, skipped checks and checker infrastructure errors do not
    /// prove a product defect. Only concrete expected-result mismatches justify
    /// proposing a builder repair; budget/authorization still apply separately.
    pub fn recovery_action(&self) -> Option<crate::RecoveryAction> {
        if self.passed() {
            None
        } else if self
            .failures
            .iter()
            .all(|failure| matches!(failure, GateFailure::UnexpectedResult(_)))
        {
            Some(crate::RecoveryAction::Repair)
        } else {
            Some(crate::RecoveryAction::Blocked)
        }
    }
}

/// Quality decision only: this is not permission to commit, push or deploy.
/// Persist this and its evidence atomically; never update an existing decision.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AcceptanceDecision {
    id: DecisionId,
    candidate: Candidate,
    evidence_ids: Vec<crate::EvidenceId>,
    gate: GateReport,
}
impl AcceptanceDecision {
    pub fn new(
        id: DecisionId,
        contract: &AcceptanceContract,
        candidate: &Candidate,
        evidence: &[VerifiedEvidence],
    ) -> Self {
        Self {
            id,
            candidate: candidate.clone(),
            evidence_ids: evidence.iter().map(|item| item.id().clone()).collect(),
            gate: contract.evaluate(candidate, evidence),
        }
    }
    pub fn id(&self) -> &DecisionId {
        &self.id
    }
    pub fn candidate(&self) -> &Candidate {
        &self.candidate
    }
    pub fn evidence_ids(&self) -> &[crate::EvidenceId] {
        &self.evidence_ids
    }
    pub fn gate(&self) -> &GateReport {
        &self.gate
    }
    pub fn accepted(&self) -> bool {
        self.gate.passed()
    }
}
