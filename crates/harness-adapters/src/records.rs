//! Versioned storage encoding. Domain aggregates never derive Deserialize.
use harness_application::authorization::ProjectPolicy;
use harness_application::persistence::StoreError;
use harness_domain::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest as ShaDigest, Sha256};

pub fn digest_bytes(bytes: &[u8]) -> Result<Digest, StoreError> {
    Digest::new(format!("{:x}", Sha256::digest(bytes))).map_err(invalid)
}

/// Shared canonical binding for the independently collected native QA batch.
/// The transaction recomputes this before storing any acceptance decision.
pub fn native_verification_digest(
    commit: &harness_application::verification::VerificationCommit,
) -> Result<Digest, StoreError> {
    let mut observations = commit.collected().iter().map(|item| {
        let evidence = item.evidence();
        Ok(serde_json::json!({
            "evidence": evidence.id().as_str(), "invocation": evidence.invocation_id().as_str(),
            "criterion": evidence.criterion_id().as_str(), "artifact": evidence.artifact_digest().as_str(),
            "checker": evidence.checker().digest().as_str(), "observed": observed_json(evidence.observed())?,
            "coverage": coverage_json(evidence.coverage())?
        }))
    }).collect::<Result<Vec<_>, StoreError>>()?;
    observations.sort_by_key(|row| row["evidence"].as_str().unwrap_or_default().to_owned());
    digest_bytes(&serde_json::to_vec(&serde_json::json!({
        "schema_version":1, "verification":commit.provenance().verification_id.as_str(),
        "verifier_execution":commit.provenance().verifier_execution_id.as_str(),
        "candidate":commit.candidate().id().as_str(), "candidate_digest":commit.candidate().manifest_digest().as_str(),
        "contract":commit.contract().digest().as_str(), "accepted":commit.decision().accepted(), "observations":observations
    })).map_err(invalid)?)
}
pub(crate) fn invalid(error: impl std::fmt::Display) -> StoreError {
    StoreError::Invalid(error.to_string())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ContractRecord {
    schema_version: u32,
    id: String,
    version: u64,
    requirements: Vec<RequirementRecord>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RequirementRecord {
    criterion_id: String,
    description: String,
    checker: CheckerRecord,
    expected: ResultRecord,
    coverage: Vec<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckerRecord {
    verifier_id: String,
    version: String,
    digest: String,
}
#[derive(Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
enum ResultRecord {
    ExitCode(i32),
    Boolean(bool),
    ExactText(String),
    Skipped,
    Error(String),
}
impl From<&ExpectedResult> for ResultRecord {
    fn from(value: &ExpectedResult) -> Self {
        match value {
            ExpectedResult::ExitCode(v) => Self::ExitCode(*v),
            ExpectedResult::Boolean(v) => Self::Boolean(*v),
            ExpectedResult::ExactText(v) => Self::ExactText(v.clone()),
        }
    }
}
impl From<&ObservedResult> for ResultRecord {
    fn from(value: &ObservedResult) -> Self {
        match value {
            ObservedResult::ExitCode(v) => Self::ExitCode(*v),
            ObservedResult::Boolean(v) => Self::Boolean(*v),
            ObservedResult::ExactText(v) => Self::ExactText(v.clone()),
            ObservedResult::Skipped => Self::Skipped,
            ObservedResult::Error(v) => Self::Error(v.clone()),
        }
    }
}
pub fn expected_json(value: &ExpectedResult) -> Result<String, StoreError> {
    serde_json::to_string(&ResultRecord::from(value)).map_err(invalid)
}
pub fn observed_json(value: &ObservedResult) -> Result<String, StoreError> {
    serde_json::to_string(&ResultRecord::from(value)).map_err(invalid)
}
pub fn coverage_json(value: &Coverage) -> Result<String, StoreError> {
    serde_json::to_string(&value.targets().collect::<Vec<_>>()).map_err(invalid)
}

pub fn contract_bytes(contract: &AcceptanceContract) -> Result<Vec<u8>, StoreError> {
    let record = ContractRecord {
        schema_version: 2,
        id: contract.id().to_string(),
        version: contract.version(),
        requirements: contract
            .requirements()
            .map(|r| RequirementRecord {
                criterion_id: r.criterion_id().to_string(),
                description: r.description().into(),
                checker: CheckerRecord {
                    verifier_id: r.checker().verifier_id().to_string(),
                    version: r.checker().version().into(),
                    digest: r.checker().digest().to_string(),
                },
                expected: r.expected().into(),
                coverage: r.coverage().targets().map(str::to_owned).collect(),
            })
            .collect(),
    };
    serde_json::to_vec(&record).map_err(invalid)
}

/// Normalizes property order and sorted criteria/coverage before hashing.
/// Encoding version 2 is an explicit local format, not a claim of universal JCS.
pub fn parse_contract(bytes: &[u8]) -> Result<AcceptanceContract, StoreError> {
    let record: ContractRecord = serde_json::from_slice(bytes).map_err(invalid)?;
    if record.schema_version != 2 {
        return Err(invalid(
            "unsupported contract schema; migrate v1 explicitly",
        ));
    }
    let requirements = record
        .requirements
        .into_iter()
        .map(|r| {
            let expected = match r.expected {
                ResultRecord::ExitCode(v) => ExpectedResult::ExitCode(v),
                ResultRecord::Boolean(v) => ExpectedResult::Boolean(v),
                ResultRecord::ExactText(v) => ExpectedResult::ExactText(v),
                _ => return Err(invalid("skipped/error cannot be expected results")),
            };
            Requirement::new(
                CriterionId::new(r.criterion_id).map_err(invalid)?,
                r.description,
                CheckerSpec::new(
                    VerifierId::new(r.checker.verifier_id).map_err(invalid)?,
                    r.checker.version,
                    Digest::new(r.checker.digest).map_err(invalid)?,
                )
                .map_err(invalid)?,
                expected,
                Coverage::new(r.coverage).map_err(invalid)?,
            )
            .map_err(invalid)
        })
        .collect::<Result<Vec<_>, StoreError>>()?;
    let id = ContractId::new(record.id).map_err(invalid)?;
    let temporary = AcceptanceContract::new(
        id.clone(),
        record.version,
        digest_bytes(bytes)?,
        requirements.clone(),
    )
    .map_err(invalid)?;
    AcceptanceContract::new(
        id,
        record.version,
        digest_bytes(&contract_bytes(&temporary)?)?,
        requirements,
    )
    .map_err(invalid)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PolicyConfiguration {
    pub schema_version: u32,
    pub project_id: String,
    pub revision: u64,
    pub owner: String,
    pub allowed_engines: Vec<String>,
    pub require_sandbox: bool,
    pub run_token_limit: u64,
    pub attempt_token_limit: u64,
}
impl PolicyConfiguration {
    pub(crate) fn into_record(mut self) -> Result<(ProjectPolicy, Vec<u8>), StoreError> {
        self.allowed_engines.sort();
        self.allowed_engines.dedup();
        if self.schema_version != 1
            || self.revision == 0
            || self.run_token_limit == 0
            || self.attempt_token_limit == 0
            || self.attempt_token_limit > self.run_token_limit
            || self.run_token_limit > i64::MAX as u64
            || self.allowed_engines.is_empty()
        {
            return Err(invalid("invalid trusted policy configuration"));
        }
        let bytes = serde_json::to_vec(&self).map_err(invalid)?;
        let policy = ProjectPolicy {
            project_id: ProjectId::new(self.project_id).map_err(invalid)?,
            revision: self.revision,
            digest: digest_bytes(&bytes)?,
            owner: PrincipalId::new(self.owner).map_err(invalid)?,
            allowed_engines: self
                .allowed_engines
                .into_iter()
                .map(EngineId::new)
                .collect::<Result<Vec<_>, _>>()
                .map_err(invalid)?,
            require_sandbox: self.require_sandbox,
            run_token_limit: self.run_token_limit,
            attempt_token_limit: self.attempt_token_limit,
        };
        Ok((policy, bytes))
    }
}
pub(crate) fn parse_policy(bytes: &[u8]) -> Result<ProjectPolicy, StoreError> {
    let input: PolicyConfiguration = serde_json::from_slice(bytes).map_err(invalid)?;
    let (policy, canonical) = input.into_record()?;
    if canonical != bytes {
        return Err(invalid("stored policy is not canonical"));
    }
    Ok(policy)
}
