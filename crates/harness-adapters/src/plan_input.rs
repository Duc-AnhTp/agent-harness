//! Strict local JSON proposal input and read-only handoff report. Provider
//! session IDs, credentials, authority and execution state are not accepted.
use crate::records::{digest_bytes, invalid, parse_contract, PolicyConfiguration};
use harness_application::authorization::ProjectPolicy;
use harness_application::execution::EngineSelection;
use harness_application::persistence::StoreError;
use harness_application::planning::{PlanProposal, PlanStep, RoleRoutes};
use harness_domain::{AcceptanceContract, CriterionId, Digest, EngineId, ProjectId, TaskId};
use serde::Deserialize;
use serde_json::{json, Value};

pub const MAX_PLANNING_INPUT_BYTES: usize = 256 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SelectionRecord {
    engine: String,
    model: Option<String>,
    reasoning_effort: Option<String>,
    auth_profile: String,
}
impl SelectionRecord {
    fn selection(self) -> Result<EngineSelection, StoreError> {
        Ok(EngineSelection {
            engine_id: EngineId::new(self.engine).map_err(invalid)?,
            model: self.model,
            reasoning_effort: self.reasoning_effort,
            auth_profile: self.auth_profile,
        })
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RoutesRecord {
    schema_version: u32,
    project_id: String,
    planner: SelectionRecord,
    builder: SelectionRecord,
    evaluator: SelectionRecord,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StepRecord {
    id: String,
    objective: String,
    depends_on: Vec<String>,
    proposed_paths: Vec<String>,
    criteria: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlanRecord {
    schema_version: u32,
    project_id: String,
    task_id: String,
    task_version: u64,
    plan_revision: u64,
    policy_digest: String,
    contract_digest: String,
    routes_digest: String,
    steps: Vec<StepRecord>,
}
impl PlanRecord {
    fn proposal(self) -> Result<PlanProposal, StoreError> {
        if self.schema_version != 1 {
            return Err(invalid("unsupported plan proposal schema"));
        }
        Ok(PlanProposal {
            project_id: ProjectId::new(self.project_id).map_err(invalid)?,
            task_id: TaskId::new(self.task_id).map_err(invalid)?,
            task_version: self.task_version,
            plan_revision: self.plan_revision,
            policy_digest: Digest::new(self.policy_digest).map_err(invalid)?,
            contract_digest: Digest::new(self.contract_digest).map_err(invalid)?,
            routes_digest: Digest::new(self.routes_digest).map_err(invalid)?,
            steps: self
                .steps
                .into_iter()
                .map(|step| {
                    Ok(PlanStep {
                        id: step.id,
                        objective: step.objective,
                        depends_on: step.depends_on,
                        proposed_paths: step.proposed_paths,
                        criteria: step
                            .criteria
                            .into_iter()
                            .map(CriterionId::new)
                            .collect::<Result<Vec<_>, _>>()
                            .map_err(invalid)?,
                    })
                })
                .collect::<Result<Vec<_>, StoreError>>()?,
        })
    }
}

fn selection_report(selection: &EngineSelection) -> Value {
    json!({
        "engine": selection.engine_id.as_str(),
        "model": selection.model,
        "reasoning_effort": selection.reasoning_effort
    })
}

// Shared decoding for the two read-only commands. No access to the policy
// repository, workspace or credentials.
struct PlanningInputs {
    policy: ProjectPolicy,
    contract: AcceptanceContract,
    routes: RoleRoutes,
}

fn decode_inputs(
    policy_bytes: &[u8],
    contract_bytes: &[u8],
    routes_bytes: &[u8],
) -> Result<PlanningInputs, StoreError> {
    if [policy_bytes, contract_bytes, routes_bytes]
        .iter()
        .any(|bytes| bytes.len() > MAX_PLANNING_INPUT_BYTES)
    {
        return Err(invalid("planning input exceeds byte limit"));
    }
    let policy_record: PolicyConfiguration =
        serde_json::from_slice(policy_bytes).map_err(invalid)?;
    let (policy, _) = policy_record.into_record()?;
    let contract = parse_contract(contract_bytes)?;
    let routes = decode_routes(routes_bytes)?;
    Ok(PlanningInputs {
        policy,
        contract,
        routes,
    })
}

pub(crate) fn decode_routes(routes_bytes: &[u8]) -> Result<RoleRoutes, StoreError> {
    if routes_bytes.len() > MAX_PLANNING_INPUT_BYTES {
        return Err(invalid("planning input exceeds byte limit"));
    }
    let record: RoutesRecord = serde_json::from_slice(routes_bytes).map_err(invalid)?;
    if record.schema_version != 1 {
        return Err(invalid("unsupported role routes schema"));
    }
    Ok(RoleRoutes {
        project_id: ProjectId::new(record.project_id).map_err(invalid)?,
        digest: digest_bytes(routes_bytes)?,
        planner: record.planner.selection()?,
        builder: record.builder.selection()?,
        evaluator: record.evaluator.selection()?,
    })
}

pub(crate) fn decode_proposal(plan_bytes: &[u8]) -> Result<PlanProposal, StoreError> {
    if plan_bytes.len() > MAX_PLANNING_INPUT_BYTES {
        return Err(invalid("planning input exceeds byte limit"));
    }
    let record: PlanRecord = serde_json::from_slice(plan_bytes).map_err(invalid)?;
    record.proposal()
}

/// Supplies the immutable references and criterion IDs a Planner needs.
/// Does not register policy or contract, call a model, or approve a plan.
pub fn planning_context(
    policy_bytes: &[u8],
    contract_bytes: &[u8],
    routes_bytes: &[u8],
) -> Result<Value, StoreError> {
    let PlanningInputs {
        policy,
        contract,
        routes,
    } = decode_inputs(policy_bytes, contract_bytes, routes_bytes)?;
    routes.check(&policy).map_err(invalid)?;
    Ok(json!({
        "schema_version": 1,
        "kind": "planning_context",
        "scope": "supplied_local_inputs_only",
        "project_id": policy.project_id.as_str(),
        "policy_digest": policy.digest.as_str(),
        "contract_id": contract.id().as_str(),
        "contract_version": contract.version(),
        "contract_digest": contract.digest().as_str(),
        "routes_digest": routes.digest.as_str(),
        "criteria": contract.requirements().map(|requirement| json!({
            "id": requirement.criterion_id().as_str(),
            "description": requirement.description()
        })).collect::<Vec<_>>(),
        "execution_authorized": false,
        "plan_validated": false
    }))
}

/// Validates against *supplied local files*, not a trusted policy repository.
/// A valid report cannot be used as authorization, readiness or acceptance.
pub fn check_plan(
    plan_bytes: &[u8],
    policy_bytes: &[u8],
    contract_bytes: &[u8],
    routes_bytes: &[u8],
    step_id: Option<&str>,
) -> Result<Value, StoreError> {
    let proposal = decode_proposal(plan_bytes)?;
    let PlanningInputs {
        policy,
        contract,
        routes,
    } = decode_inputs(policy_bytes, contract_bytes, routes_bytes)?;
    let checked = proposal
        .check(&policy, &contract, &routes)
        .map_err(invalid)?;
    let plan_digest = digest_bytes(plan_bytes)?;
    let handoff = step_id
        .map(|id| -> Result<Value, StoreError> {
            let step = checked.step(id).map_err(invalid)?;
            Ok(json!({
                "schema_version": 1,
                "kind": "builder_context_proposal",
                "project_id": proposal.project_id.as_str(),
                "task_id": proposal.task_id.as_str(),
                "task_version": proposal.task_version,
                "plan_revision": proposal.plan_revision,
                "plan_digest": plan_digest.as_str(),
                "policy_digest": policy.digest.as_str(),
                "contract_digest": contract.digest().as_str(),
                "contract_id": contract.id().as_str(),
                "contract_version": contract.version(),
                "routes_digest": routes.digest.as_str(),
                "step_id": step.id,
                "objective": step.objective,
                "depends_on": step.depends_on,
                "proposed_paths": step.proposed_paths,
                "criteria": step.criteria.iter().map(CriterionId::as_str).collect::<Vec<_>>(),
                "builder": selection_report(&routes.builder),
                "dependencies_satisfied": null,
                "execution_authorized": false
            }))
        })
        .transpose()?;
    Ok(json!({
        "schema_version": 1,
        "valid": true,
        "scope": "proposal_against_local_inputs_only",
        "project_id": proposal.project_id.as_str(),
        "task_id": proposal.task_id.as_str(),
        "task_version": proposal.task_version,
        "plan_revision": proposal.plan_revision,
        "plan_digest": plan_digest.as_str(),
        "policy_digest": policy.digest.as_str(),
        "contract_digest": contract.digest().as_str(),
        "contract_id": contract.id().as_str(),
        "contract_version": contract.version(),
        "routes_digest": routes.digest.as_str(),
        "step_count": proposal.steps.len(),
        "routes": {
            "planner": selection_report(&routes.planner),
            "builder": selection_report(&routes.builder),
            "evaluator": selection_report(&routes.evaluator)
        },
        "execution_authorized": false,
        "live_capability_verified": false,
        "accepted": false,
        "handoff": handoff
    }))
}
