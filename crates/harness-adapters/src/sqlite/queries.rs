//! Parameterized statements used by the transactional command adapter.
//! Kept separate so transaction boundaries and parameter bindings stay readable.

pub(super) const INSERT_CONTRACT: &str = concat!(
    "INSERT INTO contracts(contract_digest,contract_id,version,document_json) VALUES(?1,",
    "?2,?3,?4) ON CONFLICT(contract_digest) DO NOTHING",
);

pub(super) const INSERT_REQUIREMENT: &str = concat!(
    "INSERT INTO requirements(contract_digest,criterion_id,checker_id,checker_version,",
    "checker_digest,expected_json,coverage_json) VALUES(?1,?2,?3,?4,?5,?6,?7)",
);

pub(super) const SELECT_CONTRACT_DOCUMENT: &str =
    "SELECT document_json FROM contracts WHERE contract_digest=?1";

pub(super) const INSERT_TASK: &str = concat!(
    "INSERT INTO tasks(project_id,task_id,task_version,contract_digest,title,lifecycle) ",
    "VALUES(?1,?2,?3,?4,?5,'active') ON CONFLICT(project_id,task_id,task_version) DO ",
    "NOTHING",
);

pub(super) const SELECT_TASK_BINDING: &str = concat!(
    "SELECT contract_digest,title,lifecycle FROM tasks WHERE project_id=?1 AND task_id=?2 ",
    "AND task_version=?3",
);

pub(super) const INSERT_RUN: &str = concat!(
    "INSERT INTO runs(run_id,project_id,task_id,task_version,contract_digest,",
    "policy_digest,state,revision,fence,token_limit) VALUES(?1,?2,?3,?4,?5,?6,'ready',0,1,",
    "?7)",
);

pub(super) const SELECT_RUN_CONTRACT: &str = concat!(
    "SELECT c.document_json,c.contract_digest FROM contracts c JOIN runs r ON ",
    "r.contract_digest=c.contract_digest WHERE r.run_id=?1",
);

pub(super) const START_RUN: &str = concat!(
    "UPDATE runs SET state='running',revision=revision+1,fence=fence+1,current_candidate_id=NULL WHERE ",
    "run_id=?1 AND revision=?2 AND fence=?3",
);

pub(super) const START_STEP: &str = concat!(
    "INSERT INTO step_executions(step_id,run_id,step_key,state) VALUES(?1,?2,?1,",
    "'running') ON CONFLICT(step_id) DO UPDATE SET state='running' WHERE ",
    "step_executions.run_id=excluded.run_id",
);

pub(super) const INSERT_ATTEMPT: &str = concat!(
    "INSERT INTO attempts(attempt_id,run_id,step_id,engine_id,state,fence) VALUES(?1,?2,",
    "?3,?4,'running',?5)",
);

pub(super) const RESERVE_BUDGET: &str = concat!(
    "INSERT INTO budget_reservations(reservation_id,run_id,step_id,attempt_id,",
    "reserved_tokens,state) VALUES(?1,?2,?3,?1,?4,'held')",
);

pub(super) const COMPLETE_ATTEMPT: &str = concat!(
    "UPDATE attempts SET state='succeeded',effect_certainty='confirmed' WHERE ",
    "attempt_id=?1 AND state='running'",
);

pub(super) const INSERT_CANDIDATE: &str = concat!(
    "INSERT INTO candidates(candidate_id,run_id,step_id,attempt_id,contract_digest,",
    "manifest_digest,manifest_json) VALUES(?1,?2,?3,?4,?5,?6,?7)",
);

pub(super) const AWAIT_VERIFICATION: &str = concat!(
    "UPDATE runs SET state='awaiting_verification',current_candidate_id=?1,",
    "revision=revision+1 WHERE run_id=?2 AND revision=?3 AND fence=?4",
);

pub(super) const COMPLETE_STEP: &str =
    "UPDATE step_executions SET state='succeeded' WHERE step_id=?1 AND run_id=?2";

pub(super) const FAIL_ATTEMPT: &str = concat!(
    "UPDATE attempts SET state=?1,failure_cause=?2,effect_certainty=?3 WHERE ",
    "attempt_id=?4 AND state='running'",
);

pub(super) const TRANSITION_RUN: &str = concat!(
    "UPDATE runs SET state=?1,revision=revision+1 WHERE run_id=?2 AND revision=?3 AND ",
    "fence=?4",
);

pub(super) const TRANSITION_SCOPED_STEP: &str =
    "UPDATE step_executions SET state=?1 WHERE step_id=?2 AND run_id=?3";

pub(super) const SETTLE_BUDGET: &str = concat!(
    "UPDATE budget_reservations SET observed_tokens=?1,state=?2 WHERE attempt_id=?3 AND ",
    "run_id=?4 AND state IN ('held','unknown')",
);

pub(super) const SELECT_CANDIDATE_BINDING: &str = concat!(
    "SELECT c.document_json,s.manifest_digest,s.run_id,s.step_id,s.attempt_id FROM contracts c JOIN candidates s ON ",
    "s.contract_digest=c.contract_digest WHERE s.candidate_id=?1",
);

pub(super) const INSERT_ARTIFACT: &str = concat!(
    "INSERT INTO artifacts(artifact_digest,byte_count,content) VALUES(?1,?2,?3) ON ",
    "CONFLICT(artifact_digest) DO NOTHING",
);

pub(super) const SELECT_ARTIFACT_CONTENT: &str =
    "SELECT content FROM artifacts WHERE artifact_digest=?1";

pub(super) const INSERT_INVOCATION: &str = concat!(
    "INSERT INTO invocations(invocation_id,candidate_id,run_id,step_id,attempt_id,",
    "contract_digest,criterion_id,checker_id,checker_version,checker_digest,observed_json,",
    "coverage_json,artifact_digest,verification_id) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
);

pub(super) const INSERT_EVIDENCE: &str = concat!(
    "INSERT INTO evidence(evidence_id,invocation_id,candidate_id,contract_digest,",
    "criterion_id,artifact_digest,result) VALUES(?1,?2,?3,?4,?5,?6,?7)",
);

pub(super) const INSERT_DECISION: &str = concat!(
    "INSERT INTO acceptance_decisions(decision_id,run_id,candidate_id,contract_digest,",
    "outcome,evidence_ids_json,failures_json,verification_id) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
);

pub(super) const ASSERT_ACTIVE_ATTEMPT: &str = concat!(
    "SELECT count(*) FROM attempts a JOIN runs r ON r.run_id=a.run_id ",
    "WHERE a.attempt_id=?1 AND a.run_id=?2 AND a.step_id=?3 AND a.fence=?4 ",
    "AND r.fence=a.fence AND r.state='running' AND a.state='running'"
);

/// Shared by the adapter and SQL conformance tests.
pub(super) const CLAIM_VERIFICATION: &str = concat!(
    "INSERT INTO verification_dispatch_claims(verification_id,run_revision,fence,principal,policy_digest) ",
    "VALUES(?1,?2,?3,?4,?5)",
);
pub(super) const ABANDON_VERIFICATION: &str = concat!(
    "INSERT INTO verification_abandonments(verification_id,run_revision,fence,principal,policy_digest,reason) ",
    "VALUES(?1,?2,?3,?4,?5,?6)",
);
pub(super) const ASSERT_VERIFICATION_CLAIM: &str =
    "SELECT EXISTS(SELECT 1 FROM active_verification_claims WHERE verification_id=?1)";

/// Maintenance commands share these statements with the SQL conformance suite.
pub(super) const ABANDON_BUILDER: &str = concat!(
    "INSERT INTO builder_abandonments(attempt_id,run_revision,fence,principal,policy_digest,reason) ",
    "VALUES(?1,?2,?3,?4,?5,?6)",
);
pub(super) const RECORD_ABANDONED_BUILDER_RETRY: &str = concat!(
    "INSERT INTO recovery_directives(attempt_id,action,certainty,status) ",
    "VALUES(?1,'retry_after_backoff','no_effect','pending')",
);
pub(super) const RECORD_SYNTHETIC_SETTLEMENT: &str = concat!(
    "INSERT INTO synthetic_usage_settlements(run_id,attempt_id,verification_id,run_revision,fence,principal,policy_digest,final_tokens,reason) ",
    "VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
);
pub(super) const BUMP_RUN_REVISION: &str =
    "UPDATE runs SET revision=revision+1 WHERE run_id=?1 AND revision=?2 AND fence=?3";

pub(super) const INSERT_POLICY_ROLE_ROUTES: &str = concat!(
    "INSERT INTO policy_role_routes(policy_digest,project_id,routes_digest,document_json) ",
    "VALUES(?1,?2,?3,?4) ON CONFLICT(policy_digest) DO NOTHING",
);

pub(super) const INSERT_APPROVED_PLAN: &str = concat!(
    "INSERT INTO approved_plans(project_id,task_id,task_version,plan_revision,contract_digest,policy_digest,",
    "routes_digest,plan_digest,approved_by,document_json) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
);
