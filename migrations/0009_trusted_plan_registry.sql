-- Operator-approved single-step planning registry. This is NOT a dispatch
-- permit. Until a plan-aware admission path exists, legacy execution must not
-- run a task version that has any approved plan. All older rows remain intact.
CREATE TABLE policy_role_routes (
    policy_digest TEXT PRIMARY KEY,
    project_id TEXT NOT NULL,
    routes_digest TEXT NOT NULL CHECK(length(routes_digest)=64 AND routes_digest NOT GLOB '*[^0-9a-f]*'),
    document_json TEXT NOT NULL CHECK(json_valid(document_json) AND length(CAST(document_json AS BLOB))<=262144),
    FOREIGN KEY(project_id,policy_digest) REFERENCES policies(project_id,policy_digest),
    UNIQUE(project_id,policy_digest,routes_digest)
) STRICT;

CREATE TABLE approved_plans (
    project_id TEXT NOT NULL,
    task_id TEXT NOT NULL,
    task_version INTEGER NOT NULL,
    plan_revision INTEGER NOT NULL CHECK(plan_revision>0),
    contract_digest TEXT NOT NULL,
    policy_digest TEXT NOT NULL,
    routes_digest TEXT NOT NULL,
    plan_digest TEXT NOT NULL CHECK(length(plan_digest)=64 AND plan_digest NOT GLOB '*[^0-9a-f]*'),
    approved_by TEXT NOT NULL CHECK(length(trim(approved_by))>0),
    document_json TEXT NOT NULL CHECK(json_valid(document_json) AND length(CAST(document_json AS BLOB))<=262144),
    PRIMARY KEY(project_id,task_id,task_version,plan_revision),
    FOREIGN KEY(project_id,task_id,task_version,contract_digest) REFERENCES tasks(project_id,task_id,task_version,contract_digest),
    FOREIGN KEY(project_id,policy_digest,routes_digest) REFERENCES policy_role_routes(project_id,policy_digest,routes_digest)
) STRICT;

-- The trusted adapter validates canonical policy/contract bytes, raw digests,
-- typed plan inputs and authenticated local principal. SQL additionally checks
-- relational scope, immutable binding, and the current transaction snapshot.
CREATE TRIGGER role_routes_current_policy BEFORE INSERT ON policy_role_routes
WHEN NOT EXISTS(SELECT 1 FROM project_policy_heads h WHERE h.project_id=NEW.project_id AND h.policy_digest=NEW.policy_digest)
    OR json_extract(NEW.document_json,'$.project_id') IS NOT NEW.project_id
    OR json_extract(NEW.document_json,'$.schema_version') IS NOT 1
BEGIN SELECT RAISE(ABORT,'role routes must bind current policy'); END;
CREATE TRIGGER role_routes_immutable_update BEFORE UPDATE ON policy_role_routes
BEGIN SELECT RAISE(ABORT,'policy role routes are immutable'); END;
CREATE TRIGGER role_routes_immutable_delete BEFORE DELETE ON policy_role_routes
BEGIN SELECT RAISE(ABORT,'policy role routes are immutable'); END;

CREATE TRIGGER approved_plan_admission BEFORE INSERT ON approved_plans BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM project_policy_heads h JOIN policies p ON p.policy_digest=h.policy_digest
        WHERE h.project_id=NEW.project_id AND h.policy_digest=NEW.policy_digest AND json_extract(p.document_json,'$.owner')=NEW.approved_by)
        THEN RAISE(ABORT,'plan approval requires current policy owner') END;
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM tasks t WHERE t.project_id=NEW.project_id AND t.task_id=NEW.task_id
        AND t.task_version=NEW.task_version AND t.contract_digest=NEW.contract_digest AND t.lifecycle='active')
        OR EXISTS(SELECT 1 FROM tasks t WHERE t.project_id=NEW.project_id AND t.task_id=NEW.task_id AND t.task_version>NEW.task_version)
        THEN RAISE(ABORT,'plan requires current active task version') END;
    SELECT CASE WHEN NEW.plan_revision != 1+COALESCE((SELECT MAX(p.plan_revision) FROM approved_plans p
        WHERE p.project_id=NEW.project_id AND p.task_id=NEW.task_id AND p.task_version=NEW.task_version),0)
        THEN RAISE(ABORT,'plan revisions must append consecutively') END;
    SELECT CASE WHEN json_extract(NEW.document_json,'$.schema_version') IS NOT 1
        OR json_extract(NEW.document_json,'$.project_id') IS NOT NEW.project_id
        OR json_extract(NEW.document_json,'$.task_id') IS NOT NEW.task_id
        OR json_extract(NEW.document_json,'$.task_version') IS NOT NEW.task_version
        OR json_extract(NEW.document_json,'$.plan_revision') IS NOT NEW.plan_revision
        OR json_extract(NEW.document_json,'$.policy_digest') IS NOT NEW.policy_digest
        OR json_extract(NEW.document_json,'$.contract_digest') IS NOT NEW.contract_digest
        OR json_extract(NEW.document_json,'$.routes_digest') IS NOT NEW.routes_digest
        OR json_type(NEW.document_json,'$.steps') IS NOT 'array'
        OR json_array_length(NEW.document_json,'$.steps') IS NOT 1
        OR json_type(NEW.document_json,'$.steps[0].depends_on') IS NOT 'array'
        OR json_array_length(NEW.document_json,'$.steps[0].depends_on') IS NOT 0
        THEN RAISE(ABORT,'only a bound single-step plan can be approved') END;
    -- Serialize against legacy admission on all runs of this task version.
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM runs r WHERE r.project_id=NEW.project_id AND r.task_id=NEW.task_id
        AND r.task_version=NEW.task_version AND r.policy_digest=NEW.policy_digest AND r.state='ready')
        OR EXISTS(SELECT 1 FROM runs r WHERE r.project_id=NEW.project_id AND r.task_id=NEW.task_id AND r.task_version=NEW.task_version
            AND (r.state!='ready' OR EXISTS(SELECT 1 FROM attempts a WHERE a.run_id=r.run_id)))
        THEN RAISE(ABORT,'approval requires a ready task with no execution history') END;
END;
CREATE TRIGGER approved_plan_immutable_update BEFORE UPDATE ON approved_plans
BEGIN SELECT RAISE(ABORT,'approved plan is immutable'); END;
CREATE TRIGGER approved_plan_immutable_delete BEFORE DELETE ON approved_plans
BEGIN SELECT RAISE(ABORT,'approved plan is immutable'); END;

-- Both the run transition and the attempt insert are guarded. The normal
-- adapter reserves budget and claims only after these inside its transaction.
-- There is deliberately no exemption based on a caller-provided plan digest.
CREATE TRIGGER approved_plan_legacy_start_guard BEFORE UPDATE OF state ON runs
WHEN NEW.state='running' AND EXISTS(SELECT 1 FROM approved_plans p WHERE p.project_id=NEW.project_id AND p.task_id=NEW.task_id AND p.task_version=NEW.task_version)
BEGIN SELECT RAISE(ABORT,'plan-aware dispatch is not implemented'); END;
CREATE TRIGGER approved_plan_legacy_attempt_guard BEFORE INSERT ON attempts
WHEN EXISTS(SELECT 1 FROM runs r JOIN approved_plans p ON p.project_id=r.project_id AND p.task_id=r.task_id AND p.task_version=r.task_version WHERE r.run_id=NEW.run_id)
BEGIN SELECT RAISE(ABORT,'plan-aware dispatch is not implemented'); END;
