//! Local-owner plan approval and inspection. Neither returns execution authority.
//! Approval and legacy admission serialize under SQLite's writer lock.
use super::queries as sql;
use super::*;
use crate::plan_input::{decode_proposal, decode_routes};
use harness_application::planning::{CheckedPlan, PlanProposal, RoleRoutes};
use serde_json::{json, Value};
use std::path::PathBuf;

struct PlanScope {
    project: ProjectId,
    task: TaskId,
    version: i64,
    policy: ProjectPolicy,
    contract: AcceptanceContract,
}

fn load_scope(connection: &Connection, run: &RunId) -> Result<PlanScope, StoreError> {
    let row: Option<(String, String, i64, String, String, String, String)> = connection
        .query_row(
            "SELECT r.project_id,r.task_id,r.task_version,r.policy_digest,r.contract_digest,c.document_json,t.lifecycle \
             FROM runs r JOIN contracts c ON c.contract_digest=r.contract_digest \
             JOIN tasks t ON t.project_id=r.project_id AND t.task_id=r.task_id AND t.task_version=r.task_version \
             WHERE r.run_id=?1 AND NOT EXISTS(SELECT 1 FROM tasks newer WHERE newer.project_id=r.project_id \
                 AND newer.task_id=r.task_id AND newer.task_version>r.task_version)",
            [run.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
        )
        .optional()
        .map_err(db)?;
    let (project, task, version, policy_digest, contract_digest, document, lifecycle) =
        row.ok_or(StoreError::NotFound)?;
    let project = ProjectId::new(project).map_err(invalid)?;
    let task = TaskId::new(task).map_err(invalid)?;
    let policy = current_policy(connection, &project)?;
    if lifecycle != "active" || policy.digest.as_str() != policy_digest {
        return Err(StoreError::AuthorizationChanged);
    }
    let contract = parse_contract(document.as_bytes())?;
    if contract.digest().as_str() != contract_digest
        || contract_bytes(&contract)? != document.as_bytes()
    {
        return Err(invalid("stored contract integrity failure"));
    }
    Ok(PlanScope {
        project,
        task,
        version,
        policy,
        contract,
    })
}

fn validate_plan<'a>(
    scope: &PlanScope,
    proposal: &'a PlanProposal,
    routes: &RoleRoutes,
) -> Result<CheckedPlan<'a>, StoreError> {
    if proposal.project_id != scope.project
        || proposal.task_id != scope.task
        || number(proposal.task_version)? != scope.version
        || proposal.steps.len() != 1
    {
        return Err(invalid(
            "approval requires one step bound to the registered task version",
        ));
    }
    proposal
        .check(&scope.policy, &scope.contract, routes)
        .map_err(invalid)
}

// The validated head is descriptive data, never an authorization or permit.
// Load it within the caller's transaction. Select the actual latest approval
// before resolving its route, so an invalid head cannot fall back to an older one.
struct ApprovedPlanHead {
    proposal: PlanProposal,
    plan_digest: Digest,
    routes: RoleRoutes,
}

fn load_approved_head(
    connection: &Connection,
    scope: &PlanScope,
) -> Result<ApprovedPlanHead, StoreError> {
    let row: Option<(i64, String, String, String, String, String, String)> = connection
        .query_row(
            "SELECT plan_revision,plan_digest,document_json,policy_digest,contract_digest,routes_digest,approved_by \
             FROM approved_plans WHERE project_id=?1 AND task_id=?2 AND task_version=?3 \
             ORDER BY plan_revision DESC LIMIT 1",
            params![scope.project.as_str(), scope.task.as_str(), scope.version],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
        )
        .optional()
        .map_err(db)?;
    let (revision, stored_digest, document, policy_digest, contract_digest, routes_digest, owner) =
        row.ok_or(StoreError::NotFound)?;
    if policy_digest != scope.policy.digest.as_str() || owner != scope.policy.owner.as_str() {
        return Err(StoreError::AuthorizationChanged);
    }
    if contract_digest != scope.contract.digest().as_str() {
        return Err(invalid("stored approved head contract mismatch"));
    }
    let routes_document: String = connection
        .query_row(
            "SELECT document_json FROM policy_role_routes WHERE project_id=?1 AND policy_digest=?2 AND routes_digest=?3",
            params![scope.project.as_str(), policy_digest, routes_digest],
            |r| r.get(0),
        )
        .optional()
        .map_err(db)?
        .ok_or_else(|| invalid("stored approved head routes missing"))?;
    let plan_digest = digest_bytes(document.as_bytes())?;
    let proposal = decode_proposal(document.as_bytes())?;
    let routes = decode_routes(routes_document.as_bytes())?;
    if plan_digest.as_str() != stored_digest
        || routes.digest.as_str() != routes_digest
        || number(proposal.plan_revision)? != revision
    {
        return Err(invalid("stored plan or routes integrity failure"));
    }
    validate_plan(scope, &proposal, &routes)?;
    Ok(ApprovedPlanHead {
        proposal,
        plan_digest,
        routes,
    })
}

impl SqliteStore {
    /// Administrative local-owner operation; existing, explicitly migrated DB only.
    /// The local CLI's OS owner is the trust boundary, not fields in a plan file.
    pub async fn approve_plan_existing(
        database: PathBuf,
        principal: AuthenticatedPrincipal,
        run: RunId,
        plan_bytes: Vec<u8>,
        routes_bytes: Vec<u8>,
    ) -> Result<Value, StoreError> {
        let proposal = decode_proposal(&plan_bytes)?;
        let routes = decode_routes(&routes_bytes)?;
        let plan_digest = digest_bytes(&plan_bytes)?;
        let revision = number(proposal.plan_revision)?;
        let plan_document = String::from_utf8(plan_bytes).map_err(invalid)?;
        let routes_document = String::from_utf8(routes_bytes).map_err(invalid)?;
        tokio::task::spawn_blocking(move || {
            let mut connection = connect_existing(&database)?;
            require_current_schema(&mut connection)?;
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(db)?;
            let scope = load_scope(&tx, &run)?;
            if principal.id() != &scope.policy.owner {
                return Err(StoreError::AuthorizationDenied("plan approval requires the project owner"));
            }
            validate_plan(&scope, &proposal, &routes)?;
            let head: Option<(i64, String, String)> = tx.query_row(
                "SELECT plan_revision,plan_digest,document_json FROM approved_plans \
                 WHERE project_id=?1 AND task_id=?2 AND task_version=?3 ORDER BY plan_revision DESC LIMIT 1",
                params![scope.project.as_str(), scope.task.as_str(), scope.version],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            ).optional().map_err(db)?;
            let replay = match head {
                Some((stored_revision, digest, document)) if stored_revision == revision => {
                    if digest != plan_digest.as_str() || document != plan_document {
                        return Err(StoreError::Conflict);
                    }
                    true
                }
                Some((stored_revision, _, _)) if stored_revision.checked_add(1) == Some(revision) => false,
                None if revision == 1 => false,
                _ => return Err(StoreError::Conflict),
            };
            if !replay {
                tx.execute(
                    sql::INSERT_POLICY_ROLE_ROUTES,
                    params![scope.policy.digest.as_str(), scope.project.as_str(), routes.digest.as_str(), routes_document],
                ).map_err(db)?;
            }
            let bound: (String, String) = tx.query_row(
                "SELECT routes_digest,document_json FROM policy_role_routes WHERE policy_digest=?1 AND project_id=?2",
                params![scope.policy.digest.as_str(), scope.project.as_str()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            ).map_err(db)?;
            if bound.0 != routes.digest.as_str() || bound.1 != routes_document {
                return Err(StoreError::Conflict);
            }
            if replay {
                // A lost acknowledgement does not bypass the same persisted-head
                // integrity and owner checks used by read-only inspection.
                load_approved_head(&tx, &scope)?;
            } else {
                tx.execute(
                    sql::INSERT_APPROVED_PLAN,
                    params![scope.project.as_str(), scope.task.as_str(), scope.version, revision,
                        scope.contract.digest().as_str(), scope.policy.digest.as_str(), routes.digest.as_str(),
                        plan_digest.as_str(), principal.id().as_str(), plan_document],
                ).map_err(db)?;
            }
            tx.commit().map_err(db)?;
            Ok(json!({"schema_version":1,"kind":"plan_approval","approved":true,"replayed":replay,
                "run_id":run.as_str(),"project_id":scope.project.as_str(),"task_id":scope.task.as_str(),
                "task_version":scope.version,"plan_revision":revision,"plan_digest":plan_digest.as_str(),
                "policy_digest":scope.policy.digest.as_str(),"routes_digest":routes.digest.as_str(),
                "execution_authorized":false,"dispatch_blocker":"plan_aware_admission_not_implemented"}))
        }).await.map_err(|error| StoreError::Unavailable(format!("plan approval worker failed: {error}")))?
    }

    /// Reads the latest approval and revalidates exact stored bytes in a single
    /// committed snapshot. Does not create, migrate, or open a writer.
    pub async fn inspect_plan_step(
        database: PathBuf,
        run: RunId,
        step_id: String,
    ) -> Result<Value, StoreError> {
        tokio::task::spawn_blocking(move || {
            let mut connection = connect_read_only(&database)?;
            require_current_schema(&mut connection)?;
            let tx = connection.transaction().map_err(db)?;
            let scope = load_scope(&tx, &run)?;
            let head = load_approved_head(&tx, &scope)?;
            let step = head.proposal.steps.iter().find(|step| step.id == step_id)
                .ok_or_else(|| invalid("unknown plan step"))?;
            let routes = &head.routes;
            let result = json!({"schema_version":1,"kind":"approved_step_inspection","approved":true,
                "run_id":run.as_str(),"project_id":scope.project.as_str(),"task_id":scope.task.as_str(),
                "task_version":scope.version,"plan_revision":head.proposal.plan_revision,"plan_digest":head.plan_digest.as_str(),
                "policy_digest":scope.policy.digest.as_str(),"contract_digest":scope.contract.digest().as_str(),"routes_digest":routes.digest.as_str(),
                "step_id":step.id,"objective":step.objective,"proposed_paths":step.proposed_paths,
                "criteria":step.criteria.iter().map(CriterionId::as_str).collect::<Vec<_>>(),
                "builder":{"engine":routes.builder.engine_id.as_str(),"model":routes.builder.model,
                    "reasoning_effort":routes.builder.reasoning_effort},
                "dependencies_satisfied":null,"execution_authorized":false,
                "dispatch_blocker":"plan_aware_admission_not_implemented"});
            tx.commit().map_err(db)?;
            Ok(result)
        }).await.map_err(|error| StoreError::Unavailable(format!("plan inspection worker failed: {error}")))?
    }
}
