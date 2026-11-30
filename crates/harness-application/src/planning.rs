//! Read-only validation of a proposed sequential plan against supplied policy
//! and an immutable acceptance contract. No authority, approval or execution.
use crate::authorization::ProjectPolicy;
use crate::execution::EngineSelection;
use harness_domain::{AcceptanceContract, CriterionId, Digest, ProjectId, TaskId};
use std::collections::BTreeSet;
use std::fmt;

pub const MAX_PLAN_STEPS: usize = 64;

#[derive(Clone, Debug)]
pub struct RoleRoutes {
    pub project_id: ProjectId,
    pub digest: Digest,
    pub planner: EngineSelection,
    pub builder: EngineSelection,
    pub evaluator: EngineSelection,
}

impl RoleRoutes {
    pub fn check(&self, policy: &ProjectPolicy) -> Result<(), PlanError> {
        if self.project_id != policy.project_id {
            return Err(PlanError(
                "role routes project does not match supplied policy",
            ));
        }
        for selection in [&self.planner, &self.builder, &self.evaluator] {
            selection
                .validate()
                .map_err(|_| PlanError("invalid role selection"))?;
            if !policy.allowed_engines.contains(&selection.engine_id) {
                return Err(PlanError("role engine not allowed by supplied policy"));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct PlanStep {
    // Logical proposal ID, not a durable StepExecutionId.
    pub id: String,
    pub objective: String,
    pub depends_on: Vec<String>,
    pub proposed_paths: Vec<String>,
    pub criteria: Vec<CriterionId>,
}

#[derive(Clone, Debug)]
pub struct PlanProposal {
    pub project_id: ProjectId,
    pub task_id: TaskId,
    pub task_version: u64,
    pub plan_revision: u64,
    pub policy_digest: Digest,
    pub contract_digest: Digest,
    pub routes_digest: Digest,
    pub steps: Vec<PlanStep>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlanError(pub &'static str);

impl fmt::Display for PlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for PlanError {}

// Only the validated borrow has a handoff lookup. This is not a durable grant
// or a statement that the prerequisite steps have run.
pub struct CheckedPlan<'a> {
    proposal: &'a PlanProposal,
}
impl<'a> CheckedPlan<'a> {
    pub fn step(&self, id: &str) -> Result<&'a PlanStep, PlanError> {
        self.proposal
            .steps
            .iter()
            .find(|step| step.id == id)
            .ok_or(PlanError("unknown plan step"))
    }
}

impl PlanProposal {
    pub fn check<'a>(
        &'a self,
        policy: &ProjectPolicy,
        contract: &AcceptanceContract,
        routes: &RoleRoutes,
    ) -> Result<CheckedPlan<'a>, PlanError> {
        if self.project_id != policy.project_id
            || self.policy_digest != policy.digest
            || &self.contract_digest != contract.digest()
            || self.routes_digest != routes.digest
            || self.task_version == 0
            || self.plan_revision == 0
        {
            return Err(PlanError("plan scope or revision does not match inputs"));
        }
        routes.check(policy)?;
        if self.steps.is_empty() || self.steps.len() > MAX_PLAN_STEPS {
            return Err(PlanError("plan step count out of bounds"));
        }
        let required: BTreeSet<_> = contract
            .requirements()
            .map(|r| r.criterion_id().as_str())
            .collect();
        let mut covered = BTreeSet::new();
        let mut previous = BTreeSet::new();
        for step in &self.steps {
            if !step_id(&step.id)
                || previous.contains(step.id.as_str())
                || step.objective.is_empty()
                || step.objective.len() > 4096
                || step.objective.trim() != step.objective
                || step.objective.chars().any(char::is_control)
            {
                return Err(PlanError("invalid or duplicate plan step"));
            }
            let mut dependencies = BTreeSet::new();
            for dependency in &step.depends_on {
                // Require topological order for the initial sequential use case.
                if !previous.contains(dependency.as_str())
                    || !dependencies.insert(dependency.as_str())
                {
                    return Err(PlanError("invalid, forward or duplicate dependency"));
                }
            }
            if step.proposed_paths.is_empty() || step.proposed_paths.len() > 64 {
                return Err(PlanError("proposed path count out of bounds"));
            }
            let mut paths = BTreeSet::new();
            for path in &step.proposed_paths {
                if !portable_relative_path(path) || !paths.insert(path.to_ascii_lowercase()) {
                    return Err(PlanError("invalid or duplicate proposed path"));
                }
            }
            if step.criteria.is_empty() || step.criteria.len() > required.len() {
                return Err(PlanError("invalid criterion count"));
            }
            let mut criteria = BTreeSet::new();
            for criterion in &step.criteria {
                if !required.contains(criterion.as_str()) || !criteria.insert(criterion.as_str()) {
                    return Err(PlanError("unknown or duplicate criterion"));
                }
                covered.insert(criterion.as_str());
            }
            previous.insert(step.id.as_str());
        }
        if covered != required {
            return Err(PlanError("plan does not cover the frozen contract"));
        }
        Ok(CheckedPlan { proposal: self })
    }
}

fn step_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

// Proposal paths only. Runtime must separately resolve against a trusted
// workspace and enforce its authorized paths; lexical checking is not isolation.
fn portable_relative_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 255
        && path.split('/').all(|part| {
            let stem = part
                .split('.')
                .next()
                .unwrap_or_default()
                .to_ascii_uppercase();
            !part.is_empty()
                && part != "."
                && part != ".."
                && !part.eq_ignore_ascii_case(".git")
                && !part.ends_with('.')
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                && !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
                && !(stem.len() == 4
                    && (stem.starts_with("COM") || stem.starts_with("LPT"))
                    && matches!(stem.as_bytes()[3], b'0'..=b'9'))
        })
}
