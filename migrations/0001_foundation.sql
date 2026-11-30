-- S1 schema. Every connection enables foreign_keys and recursive_triggers.
-- recursive_triggers keeps immutable DELETE guards active for INSERT OR REPLACE.
PRAGMA recursive_triggers=ON;
-- SQL protects relational consistency; trusted Rust services own authentication,
-- byte hashing, checker interpretation and state/event transaction composition.
CREATE TABLE schema_migrations (
    version INTEGER PRIMARY KEY CHECK(version > 0),
    digest TEXT NOT NULL CHECK(length(digest)=64 AND digest NOT GLOB '*[^0-9a-f]*')
) STRICT;
CREATE TABLE projects (
    project_id TEXT PRIMARY KEY CHECK(length(trim(project_id))>0)
) STRICT;
CREATE TABLE policies (
    policy_digest TEXT PRIMARY KEY CHECK(length(policy_digest)=64 AND policy_digest NOT GLOB '*[^0-9a-f]*'),
    project_id TEXT NOT NULL REFERENCES projects(project_id),
    revision INTEGER NOT NULL CHECK(revision>0),
    document_json TEXT NOT NULL CHECK(json_valid(document_json)),
    UNIQUE(project_id,revision), UNIQUE(project_id,policy_digest)
) STRICT;
CREATE TABLE project_policy_heads (
    project_id TEXT PRIMARY KEY REFERENCES projects(project_id),
    policy_digest TEXT NOT NULL,
    FOREIGN KEY(project_id,policy_digest) REFERENCES policies(project_id,policy_digest)
) STRICT;
CREATE TABLE contracts (
    contract_digest TEXT PRIMARY KEY CHECK(length(contract_digest)=64 AND contract_digest NOT GLOB '*[^0-9a-f]*'),
    contract_id TEXT NOT NULL CHECK(length(trim(contract_id))>0),
    version INTEGER NOT NULL CHECK(version>0),
    document_json TEXT NOT NULL CHECK(json_valid(document_json)),
    UNIQUE(contract_id,version)
) STRICT;
CREATE TABLE requirements (
    contract_digest TEXT NOT NULL REFERENCES contracts(contract_digest),
    criterion_id TEXT NOT NULL CHECK(length(trim(criterion_id))>0),
    checker_id TEXT NOT NULL CHECK(length(trim(checker_id))>0),
    checker_version TEXT NOT NULL CHECK(length(trim(checker_version))>0),
    checker_digest TEXT NOT NULL CHECK(length(checker_digest)=64 AND checker_digest NOT GLOB '*[^0-9a-f]*'),
    expected_json TEXT NOT NULL CHECK(json_valid(expected_json)),
    coverage_json TEXT NOT NULL CHECK(json_valid(coverage_json) AND json_type(coverage_json)='array' AND json_array_length(coverage_json)>0),
    PRIMARY KEY(contract_digest,criterion_id),
    UNIQUE(contract_digest,criterion_id,checker_id,checker_version,checker_digest)
) STRICT;
CREATE TABLE tasks (
    project_id TEXT NOT NULL REFERENCES projects(project_id),
    task_id TEXT NOT NULL CHECK(length(trim(task_id))>0),
    task_version INTEGER NOT NULL CHECK(task_version>0),
    contract_digest TEXT NOT NULL REFERENCES contracts(contract_digest),
    title TEXT NOT NULL CHECK(length(trim(title))>0),
    lifecycle TEXT NOT NULL CHECK(lifecycle IN ('draft','active','archived')),
    PRIMARY KEY(project_id,task_id,task_version),
    UNIQUE(project_id,task_id,task_version,contract_digest)
) STRICT;
CREATE TABLE runs (
    run_id TEXT PRIMARY KEY CHECK(length(trim(run_id))>0),
    project_id TEXT NOT NULL,
    task_id TEXT NOT NULL,
    task_version INTEGER NOT NULL,
    contract_digest TEXT NOT NULL,
    policy_digest TEXT NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('ready','running','awaiting_verification','accepted','needs_repair','blocked','outcome_unknown','cancelled')),
    revision INTEGER NOT NULL DEFAULT 0 CHECK(revision>=0),
    fence INTEGER NOT NULL DEFAULT 1 CHECK(fence>0),
    token_limit INTEGER NOT NULL CHECK(token_limit>0),
    current_candidate_id TEXT REFERENCES candidates(candidate_id),
    FOREIGN KEY(project_id,task_id,task_version,contract_digest) REFERENCES tasks(project_id,task_id,task_version,contract_digest),
    FOREIGN KEY(project_id,policy_digest) REFERENCES policies(project_id,policy_digest),
    UNIQUE(run_id,contract_digest), UNIQUE(run_id,policy_digest)
) STRICT;
CREATE TABLE step_executions (
    step_id TEXT PRIMARY KEY CHECK(length(trim(step_id))>0),
    run_id TEXT NOT NULL REFERENCES runs(run_id),
    step_key TEXT NOT NULL CHECK(length(trim(step_key))>0),
    state TEXT NOT NULL CHECK(state IN ('pending','running','succeeded','retryable','blocked','outcome_unknown','cancelled')),
    UNIQUE(step_id,run_id), UNIQUE(run_id,step_key)
) STRICT;
CREATE TABLE attempts (
    attempt_id TEXT PRIMARY KEY CHECK(length(trim(attempt_id))>0),
    run_id TEXT NOT NULL,
    step_id TEXT NOT NULL,
    engine_id TEXT NOT NULL CHECK(length(trim(engine_id))>0),
    state TEXT NOT NULL CHECK(state IN ('running','succeeded','failed','outcome_unknown','cancelled')),
    fence INTEGER NOT NULL CHECK(fence>0),
    failure_cause TEXT CHECK(failure_cause IN ('product','authentication','quota','infrastructure','protocol','policy','timeout','cancelled','conflict')),
    effect_certainty TEXT CHECK(effect_certainty IN ('no_effect','confirmed','partial','unknown')),
    FOREIGN KEY(step_id,run_id) REFERENCES step_executions(step_id,run_id),
    UNIQUE(attempt_id,run_id,step_id)
) STRICT;
CREATE TABLE budget_reservations (
    reservation_id TEXT PRIMARY KEY CHECK(length(trim(reservation_id))>0),
    run_id TEXT NOT NULL,
    step_id TEXT NOT NULL,
    attempt_id TEXT NOT NULL UNIQUE,
    reserved_tokens INTEGER NOT NULL CHECK(reserved_tokens>0),
    observed_tokens INTEGER CHECK(observed_tokens>=0),
    state TEXT NOT NULL CHECK(state IN ('held','settled','unknown')),
    cost_minor_units INTEGER CHECK(cost_minor_units>=0),
    currency TEXT CHECK(length(currency)=3),
    CHECK(state!='settled' OR observed_tokens IS NOT NULL),
    CHECK((cost_minor_units IS NULL AND currency IS NULL) OR (cost_minor_units IS NOT NULL AND currency IS NOT NULL)),
    FOREIGN KEY(attempt_id,run_id,step_id) REFERENCES attempts(attempt_id,run_id,step_id)
) STRICT;
CREATE TABLE events (
    event_id INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id TEXT NOT NULL REFERENCES runs(run_id),
    run_sequence INTEGER NOT NULL CHECK(run_sequence>0),
    event_type TEXT NOT NULL CHECK(length(trim(event_type))>0),
    payload_json TEXT NOT NULL CHECK(json_valid(payload_json)),
    UNIQUE(run_id,run_sequence)
) STRICT;
CREATE TABLE candidates (
    candidate_id TEXT PRIMARY KEY CHECK(length(trim(candidate_id))>0),
    run_id TEXT NOT NULL,
    step_id TEXT NOT NULL,
    attempt_id TEXT NOT NULL,
    contract_digest TEXT NOT NULL,
    manifest_digest TEXT NOT NULL CHECK(length(manifest_digest)=64 AND manifest_digest NOT GLOB '*[^0-9a-f]*'),
    manifest_json TEXT NOT NULL CHECK(json_valid(manifest_json)),
    FOREIGN KEY(attempt_id,run_id,step_id) REFERENCES attempts(attempt_id,run_id,step_id),
    FOREIGN KEY(run_id,contract_digest) REFERENCES runs(run_id,contract_digest),
    UNIQUE(candidate_id,run_id,step_id,attempt_id,contract_digest),
    UNIQUE(candidate_id,run_id,contract_digest)
) STRICT;
CREATE TABLE artifacts (
    artifact_digest TEXT PRIMARY KEY CHECK(length(artifact_digest)=64 AND artifact_digest NOT GLOB '*[^0-9a-f]*'),
    byte_count INTEGER NOT NULL CHECK(byte_count>=0),
    content BLOB NOT NULL,
    CHECK(length(content)=byte_count)
) STRICT;
CREATE TABLE invocations (
    invocation_id TEXT PRIMARY KEY CHECK(length(trim(invocation_id))>0),
    candidate_id TEXT NOT NULL,
    run_id TEXT NOT NULL,
    step_id TEXT NOT NULL,
    attempt_id TEXT NOT NULL,
    contract_digest TEXT NOT NULL,
    criterion_id TEXT NOT NULL,
    checker_id TEXT NOT NULL,
    checker_version TEXT NOT NULL,
    checker_digest TEXT NOT NULL,
    observed_json TEXT NOT NULL CHECK(json_valid(observed_json)),
    coverage_json TEXT NOT NULL CHECK(json_valid(coverage_json) AND json_type(coverage_json)='array'),
    artifact_digest TEXT NOT NULL REFERENCES artifacts(artifact_digest),
    FOREIGN KEY(candidate_id,run_id,step_id,attempt_id,contract_digest) REFERENCES candidates(candidate_id,run_id,step_id,attempt_id,contract_digest),
    FOREIGN KEY(contract_digest,criterion_id,checker_id,checker_version,checker_digest) REFERENCES requirements(contract_digest,criterion_id,checker_id,checker_version,checker_digest),
    UNIQUE(invocation_id,candidate_id,contract_digest,criterion_id,artifact_digest)
) STRICT;
CREATE TABLE evidence (
    evidence_id TEXT PRIMARY KEY CHECK(length(trim(evidence_id))>0),
    invocation_id TEXT NOT NULL UNIQUE,
    candidate_id TEXT NOT NULL,
    contract_digest TEXT NOT NULL,
    criterion_id TEXT NOT NULL,
    artifact_digest TEXT NOT NULL,
    result TEXT NOT NULL CHECK(result IN ('passed','failed')),
    FOREIGN KEY(invocation_id,candidate_id,contract_digest,criterion_id,artifact_digest) REFERENCES invocations(invocation_id,candidate_id,contract_digest,criterion_id,artifact_digest),
    UNIQUE(candidate_id,criterion_id)
) STRICT;
CREATE TABLE acceptance_decisions (
    decision_id TEXT PRIMARY KEY CHECK(length(trim(decision_id))>0),
    run_id TEXT NOT NULL,
    candidate_id TEXT NOT NULL UNIQUE,
    contract_digest TEXT NOT NULL,
    outcome TEXT NOT NULL CHECK(outcome IN ('accepted','rejected')),
    evidence_ids_json TEXT NOT NULL CHECK(json_valid(evidence_ids_json) AND json_type(evidence_ids_json)='array'),
    failures_json TEXT NOT NULL CHECK(json_valid(failures_json) AND json_type(failures_json)='array'),
    CHECK((outcome='accepted' AND json_array_length(failures_json)=0) OR (outcome='rejected' AND json_array_length(failures_json)>0)),
    FOREIGN KEY(candidate_id,run_id,contract_digest) REFERENCES candidates(candidate_id,run_id,contract_digest)
) STRICT;
CREATE TABLE operations (
    operation_id TEXT PRIMARY KEY CHECK(length(trim(operation_id))>0),
    run_id TEXT NOT NULL REFERENCES runs(run_id),
    kind TEXT NOT NULL CHECK(length(trim(kind))>0),
    target TEXT NOT NULL CHECK(length(trim(target))>0),
    idempotency_key TEXT NOT NULL UNIQUE CHECK(length(trim(idempotency_key))>0),
    payload_digest TEXT NOT NULL CHECK(length(payload_digest)=64 AND payload_digest NOT GLOB '*[^0-9a-f]*'),
    policy_digest TEXT NOT NULL REFERENCES policies(policy_digest),
    state TEXT NOT NULL CHECK(state IN ('intent','dispatched','confirmed','failed','outcome_unknown')),
    FOREIGN KEY(run_id,policy_digest) REFERENCES runs(run_id,policy_digest),
    UNIQUE(operation_id,payload_digest,policy_digest)
) STRICT;
CREATE TABLE approvals (
    approval_id TEXT PRIMARY KEY CHECK(length(trim(approval_id))>0),
    operation_id TEXT NOT NULL,
    principal TEXT NOT NULL CHECK(length(trim(principal))>0),
    bound_payload_digest TEXT NOT NULL,
    policy_digest TEXT NOT NULL,
    expires_at_ms INTEGER NOT NULL CHECK(expires_at_ms>0),
    consumed_at_ms INTEGER,
    CHECK(consumed_at_ms IS NULL OR (consumed_at_ms>=0 AND consumed_at_ms<expires_at_ms)),
    FOREIGN KEY(operation_id,bound_payload_digest,policy_digest) REFERENCES operations(operation_id,payload_digest,policy_digest)
) STRICT;
CREATE TABLE outbox (
    operation_id TEXT PRIMARY KEY REFERENCES operations(operation_id),
    delivery_state TEXT NOT NULL CHECK(delivery_state IN ('pending','claimed','acknowledged')),
    attempts INTEGER NOT NULL DEFAULT 0 CHECK(attempts>=0)
) STRICT;
CREATE TABLE resource_leases (
    resource_id TEXT PRIMARY KEY,
    owner_id TEXT NOT NULL,
    fence INTEGER NOT NULL CHECK(fence>0),
    expires_at_ms INTEGER NOT NULL CHECK(expires_at_ms>0)
) STRICT;
CREATE INDEX events_by_run ON events(run_id,run_sequence);
CREATE INDEX operations_by_recovery ON operations(state,run_id);

CREATE TRIGGER runs_monotonic BEFORE UPDATE ON runs BEGIN
    SELECT CASE WHEN NEW.revision!=OLD.revision+1 OR NEW.fence<OLD.fence THEN RAISE(ABORT,'stale revision or regressing fence') END;
    SELECT CASE WHEN NEW.run_id!=OLD.run_id OR NEW.project_id!=OLD.project_id OR NEW.task_id!=OLD.task_id OR NEW.task_version!=OLD.task_version OR NEW.contract_digest!=OLD.contract_digest OR NEW.policy_digest!=OLD.policy_digest OR NEW.token_limit!=OLD.token_limit THEN RAISE(ABORT,'immutable run identity, policy or budget') END;
    SELECT CASE WHEN OLD.state IN ('accepted','cancelled') AND (NEW.state!=OLD.state OR NEW.current_candidate_id IS NOT OLD.current_candidate_id) THEN RAISE(ABORT,'terminal run cannot reopen or change candidate') END;
    SELECT CASE WHEN NEW.state!=OLD.state AND NOT (
        (OLD.state='ready' AND NEW.state IN ('running','cancelled')) OR
        (OLD.state='running' AND NEW.state IN ('awaiting_verification','needs_repair','blocked','outcome_unknown','cancelled')) OR
        (OLD.state='awaiting_verification' AND NEW.state IN ('accepted','needs_repair','blocked','outcome_unknown','cancelled')) OR
        (OLD.state='needs_repair' AND NEW.state IN ('running','cancelled')) OR
        (OLD.state='blocked' AND NEW.state='cancelled')
    ) THEN RAISE(ABORT,'invalid run transition; reconciliation requires an explicit use case') END;
    SELECT CASE WHEN NEW.state='running' AND NEW.current_candidate_id IS NOT NULL THEN RAISE(ABORT,'fresh attempt must clear old candidate') END;
    SELECT CASE WHEN NEW.state='awaiting_verification' AND NEW.current_candidate_id IS NULL THEN RAISE(ABORT,'verification requires candidate') END;
    SELECT CASE WHEN NEW.current_candidate_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM candidates c WHERE c.candidate_id=NEW.current_candidate_id AND c.run_id=NEW.run_id AND c.contract_digest=NEW.contract_digest) THEN RAISE(ABORT,'candidate scope mismatch') END;
END;
CREATE TRIGGER accepted_requires_decision BEFORE UPDATE OF state ON runs WHEN NEW.state='accepted' BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM acceptance_decisions d WHERE d.run_id=NEW.run_id AND d.candidate_id=NEW.current_candidate_id AND d.contract_digest=NEW.contract_digest AND d.outcome='accepted') THEN RAISE(ABORT,'acceptance requires complete immutable decision') END;
END;
CREATE TRIGGER new_run_preconditions BEFORE INSERT ON runs BEGIN
    SELECT CASE WHEN NEW.state!='ready' OR NEW.revision!=0 OR NEW.fence!=1 OR NEW.current_candidate_id IS NOT NULL THEN RAISE(ABORT,'new run must be ready with initial revision/fence and no candidate') END;
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM tasks t WHERE t.project_id=NEW.project_id AND t.task_id=NEW.task_id AND t.task_version=NEW.task_version AND t.lifecycle='active') THEN RAISE(ABORT,'new run requires active task') END;
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM requirements q WHERE q.contract_digest=NEW.contract_digest) THEN RAISE(ABORT,'empty contract') END;
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM project_policy_heads h WHERE h.project_id=NEW.project_id AND h.policy_digest=NEW.policy_digest) THEN RAISE(ABORT,'new run requires current policy') END;
END;
CREATE TRIGGER decision_scope_and_members BEFORE INSERT ON acceptance_decisions BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM runs r WHERE r.run_id=NEW.run_id AND r.current_candidate_id=NEW.candidate_id AND r.contract_digest=NEW.contract_digest AND r.state='awaiting_verification') THEN RAISE(ABORT,'decision requires current verification candidate') END;
    SELECT CASE WHEN EXISTS(SELECT 1 FROM json_each(NEW.evidence_ids_json) j WHERE j.type!='text' OR NOT EXISTS(SELECT 1 FROM evidence e WHERE e.evidence_id=j.value AND e.candidate_id=NEW.candidate_id AND e.contract_digest=NEW.contract_digest)) THEN RAISE(ABORT,'decision references invalid evidence') END;
    SELECT CASE WHEN json_array_length(NEW.evidence_ids_json)!=(SELECT COUNT(DISTINCT value) FROM json_each(NEW.evidence_ids_json)) THEN RAISE(ABORT,'duplicate decision evidence') END;
    SELECT CASE WHEN EXISTS(SELECT 1 FROM evidence e WHERE e.candidate_id=NEW.candidate_id AND NOT EXISTS(SELECT 1 FROM json_each(NEW.evidence_ids_json) j WHERE j.value=e.evidence_id)) THEN RAISE(ABORT,'decision must bind every candidate evidence row') END;
END;
CREATE TRIGGER decision_requires_checks BEFORE INSERT ON acceptance_decisions WHEN NEW.outcome='accepted' BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM requirements WHERE contract_digest=NEW.contract_digest) THEN RAISE(ABORT,'empty contract') END;
    SELECT CASE WHEN EXISTS(SELECT 1 FROM requirements q WHERE q.contract_digest=NEW.contract_digest AND NOT EXISTS(SELECT 1 FROM evidence e WHERE e.candidate_id=NEW.candidate_id AND e.contract_digest=q.contract_digest AND e.criterion_id=q.criterion_id AND e.result='passed')) THEN RAISE(ABORT,'missing passing evidence') END;
END;
CREATE TRIGGER passed_evidence_matches_observation BEFORE INSERT ON evidence WHEN NEW.result='passed' BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM invocations i JOIN requirements q ON q.contract_digest=i.contract_digest AND q.criterion_id=i.criterion_id WHERE i.invocation_id=NEW.invocation_id AND i.observed_json=q.expected_json AND NOT EXISTS(SELECT 1 FROM json_each(q.coverage_json) required WHERE NOT EXISTS(SELECT 1 FROM json_each(i.coverage_json) actual WHERE actual.value=required.value))) THEN RAISE(ABORT,'result or coverage does not satisfy contract') END;
END;
CREATE TRIGGER requirements_valid_coverage BEFORE INSERT ON requirements BEGIN
    SELECT CASE WHEN EXISTS(SELECT 1 FROM json_each(NEW.coverage_json) WHERE type!='text' OR length(trim(value))=0) OR json_array_length(NEW.coverage_json)!=(SELECT COUNT(DISTINCT value) FROM json_each(NEW.coverage_json)) THEN RAISE(ABORT,'coverage must contain unique nonempty strings') END;
    SELECT CASE WHEN EXISTS(SELECT 1 FROM tasks WHERE contract_digest=NEW.contract_digest) AND NOT EXISTS(SELECT 1 FROM requirements q WHERE q.contract_digest=NEW.contract_digest AND q.criterion_id=NEW.criterion_id AND q.checker_id=NEW.checker_id AND q.checker_version=NEW.checker_version AND q.checker_digest=NEW.checker_digest AND q.expected_json=NEW.expected_json AND q.coverage_json=NEW.coverage_json) THEN RAISE(ABORT,'task contract requirements are frozen') END;
END;
CREATE TRIGGER attempts_require_owner BEFORE INSERT ON attempts BEGIN
    SELECT CASE WHEN NEW.state!='running' OR NOT EXISTS(SELECT 1 FROM runs r JOIN step_executions s ON s.run_id=r.run_id WHERE r.run_id=NEW.run_id AND s.step_id=NEW.step_id AND r.state='running' AND s.state='running' AND r.fence=NEW.fence) THEN RAISE(ABORT,'attempt requires active run/step and current fence') END;
    SELECT CASE WHEN EXISTS(SELECT 1 FROM attempts a WHERE a.step_id=NEW.step_id AND a.state IN ('running','outcome_unknown')) THEN RAISE(ABORT,'step has an unresolved writer') END;
END;
CREATE TRIGGER attempts_immutable_identity BEFORE UPDATE ON attempts BEGIN
    SELECT CASE WHEN NEW.attempt_id!=OLD.attempt_id OR NEW.run_id!=OLD.run_id OR NEW.step_id!=OLD.step_id OR NEW.engine_id!=OLD.engine_id OR NEW.fence!=OLD.fence THEN RAISE(ABORT,'immutable attempt scope') END;
    SELECT CASE WHEN OLD.state!='running' AND (NEW.state!=OLD.state OR NEW.failure_cause IS NOT OLD.failure_cause OR NEW.effect_certainty IS NOT OLD.effect_certainty) THEN RAISE(ABORT,'terminal or unresolved attempt requires preserved history') END;
END;
CREATE TRIGGER candidate_requires_completed_owner BEFORE INSERT ON candidates BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM attempts a JOIN runs r ON r.run_id=a.run_id WHERE a.attempt_id=NEW.attempt_id AND a.run_id=NEW.run_id AND a.step_id=NEW.step_id AND a.state='succeeded' AND a.fence=r.fence AND r.state='running') THEN RAISE(ABORT,'candidate requires completed current attempt') END;
    SELECT CASE WHEN EXISTS(SELECT 1 FROM candidates WHERE attempt_id=NEW.attempt_id) THEN RAISE(ABORT,'attempt candidate is already frozen') END;
END;
CREATE TRIGGER invocation_requires_current_candidate BEFORE INSERT ON invocations BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM runs r WHERE r.run_id=NEW.run_id AND r.current_candidate_id=NEW.candidate_id AND r.state='awaiting_verification') THEN RAISE(ABORT,'invocation requires current verification candidate') END;
    SELECT CASE WHEN EXISTS(SELECT 1 FROM json_each(NEW.coverage_json) WHERE type!='text' OR length(trim(value))=0) OR json_array_length(NEW.coverage_json)!=(SELECT COUNT(DISTINCT value) FROM json_each(NEW.coverage_json)) THEN RAISE(ABORT,'invalid observed coverage') END;
    SELECT CASE WHEN EXISTS(SELECT 1 FROM acceptance_decisions WHERE candidate_id=NEW.candidate_id) THEN RAISE(ABORT,'candidate verification is already decided') END;
END;
CREATE TRIGGER evidence_before_decision BEFORE INSERT ON evidence WHEN EXISTS(SELECT 1 FROM acceptance_decisions WHERE candidate_id=NEW.candidate_id) BEGIN SELECT RAISE(ABORT,'candidate verification is already decided'); END;
CREATE TRIGGER budget_within_limit BEFORE INSERT ON budget_reservations BEGIN
    SELECT CASE WHEN NEW.reserved_tokens+COALESCE((SELECT SUM(CASE WHEN state='settled' THEN observed_tokens ELSE MAX(reserved_tokens,COALESCE(observed_tokens,0)) END) FROM budget_reservations WHERE run_id=NEW.run_id),0)>(SELECT token_limit FROM runs WHERE run_id=NEW.run_id) THEN RAISE(ABORT,'budget exceeded') END;
END;
CREATE TRIGGER budget_immutable_scope BEFORE UPDATE ON budget_reservations BEGIN
    SELECT CASE WHEN NEW.reservation_id!=OLD.reservation_id OR NEW.run_id!=OLD.run_id OR NEW.step_id!=OLD.step_id OR NEW.attempt_id!=OLD.attempt_id OR NEW.reserved_tokens!=OLD.reserved_tokens THEN RAISE(ABORT,'immutable reservation') END;
    SELECT CASE WHEN OLD.observed_tokens IS NOT NULL AND (NEW.observed_tokens IS NULL OR NEW.observed_tokens<OLD.observed_tokens) THEN RAISE(ABORT,'usage cannot regress') END;
    SELECT CASE WHEN OLD.state='settled' AND (NEW.state!='settled' OR NEW.observed_tokens!=OLD.observed_tokens) THEN RAISE(ABORT,'settled usage is immutable') END;
    SELECT CASE WHEN OLD.state='unknown' AND NEW.state='held' THEN RAISE(ABORT,'unknown reservation cannot silently reopen') END;
    SELECT CASE WHEN OLD.cost_minor_units IS NOT NULL AND (NEW.cost_minor_units IS NULL OR NEW.cost_minor_units<OLD.cost_minor_units OR NEW.currency!=OLD.currency) THEN RAISE(ABORT,'known cost cannot regress or change currency') END;
END;
CREATE TRIGGER lease_fence_monotonic BEFORE UPDATE ON resource_leases WHEN NEW.fence<=OLD.fence BEGIN SELECT RAISE(ABORT,'lease fence must advance'); END;
CREATE TRIGGER event_sequence BEFORE INSERT ON events WHEN NEW.run_sequence!=COALESCE((SELECT MAX(run_sequence)+1 FROM events WHERE run_id=NEW.run_id),1) BEGIN SELECT RAISE(ABORT,'noncontiguous event sequence'); END;
CREATE TRIGGER tasks_immutable_definition BEFORE UPDATE ON tasks WHEN NEW.project_id!=OLD.project_id OR NEW.task_id!=OLD.task_id OR NEW.task_version!=OLD.task_version OR NEW.contract_digest!=OLD.contract_digest OR NEW.title!=OLD.title BEGIN SELECT RAISE(ABORT,'create a new task revision'); END;
CREATE TRIGGER tasks_lifecycle BEFORE UPDATE OF lifecycle ON tasks WHEN NEW.lifecycle!=OLD.lifecycle AND NOT ((OLD.lifecycle='draft' AND NEW.lifecycle IN ('active','archived')) OR (OLD.lifecycle='active' AND NEW.lifecycle='archived')) BEGIN SELECT RAISE(ABORT,'invalid task lifecycle'); END;
CREATE TRIGGER policy_head_latest_on_insert BEFORE INSERT ON project_policy_heads BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM policies p WHERE p.project_id=NEW.project_id AND p.policy_digest=NEW.policy_digest AND p.revision=(SELECT MAX(revision) FROM policies WHERE project_id=NEW.project_id)) THEN RAISE(ABORT,'policy head must select newest registered policy') END;
END;
CREATE TRIGGER policy_head_monotonic BEFORE UPDATE ON project_policy_heads BEGIN
    SELECT CASE WHEN NEW.project_id!=OLD.project_id THEN RAISE(ABORT,'immutable policy head project') END;
    SELECT CASE WHEN NEW.policy_digest!=OLD.policy_digest AND NOT EXISTS(SELECT 1 FROM policies newer JOIN policies older ON older.policy_digest=OLD.policy_digest WHERE newer.policy_digest=NEW.policy_digest AND newer.project_id=OLD.project_id AND newer.revision>older.revision) THEN RAISE(ABORT,'policy revision cannot regress') END;
END;
CREATE TRIGGER policy_head_no_delete BEFORE DELETE ON project_policy_heads BEGIN SELECT RAISE(ABORT,'policy head cannot be reset'); END;
CREATE TRIGGER step_scope_immutable BEFORE UPDATE ON step_executions WHEN NEW.step_id!=OLD.step_id OR NEW.run_id!=OLD.run_id OR NEW.step_key!=OLD.step_key BEGIN SELECT RAISE(ABORT,'immutable step identity'); END;
-- S1 stores a projection of implementation + verification in one step row.
-- A failed verification can make a completed build step retryable only after
-- the run has applied a rejected decision. Unknown outcomes have no retry path.
CREATE TRIGGER step_lifecycle BEFORE UPDATE OF state ON step_executions WHEN NEW.state!=OLD.state BEGIN
    SELECT CASE WHEN NOT (
        (OLD.state='pending' AND NEW.state IN ('running','cancelled')) OR
        (OLD.state='running' AND NEW.state IN ('succeeded','retryable','blocked','outcome_unknown','cancelled')) OR
        (OLD.state='succeeded' AND NEW.state IN ('retryable','blocked','outcome_unknown','cancelled')) OR
        (OLD.state='retryable' AND NEW.state IN ('running','cancelled')) OR
        (OLD.state='blocked' AND NEW.state='cancelled')
    ) THEN RAISE(ABORT,'invalid step transition') END;
    SELECT CASE WHEN NEW.state='running' AND NOT EXISTS(SELECT 1 FROM runs WHERE run_id=NEW.run_id AND state='running') THEN RAISE(ABORT,'step start requires running workflow') END;
    SELECT CASE WHEN NEW.state='retryable' AND NOT EXISTS(SELECT 1 FROM runs WHERE run_id=NEW.run_id AND state='needs_repair') THEN RAISE(ABORT,'retryable step requires explicit repair state') END;
    SELECT CASE WHEN OLD.state='succeeded' AND NEW.state='retryable' AND NOT EXISTS(SELECT 1 FROM runs r JOIN acceptance_decisions d ON d.run_id=r.run_id AND d.candidate_id=r.current_candidate_id JOIN candidates c ON c.candidate_id=d.candidate_id WHERE r.run_id=NEW.run_id AND c.step_id=NEW.step_id AND d.outcome='rejected') THEN RAISE(ABORT,'completed step repair requires its rejected decision') END;
END;
CREATE TRIGGER operations_immutable_intent BEFORE UPDATE ON operations WHEN NEW.operation_id!=OLD.operation_id OR NEW.run_id!=OLD.run_id OR NEW.kind!=OLD.kind OR NEW.target!=OLD.target OR NEW.idempotency_key!=OLD.idempotency_key OR NEW.payload_digest!=OLD.payload_digest OR NEW.policy_digest!=OLD.policy_digest BEGIN SELECT RAISE(ABORT,'immutable operation intent'); END;
CREATE TRIGGER approvals_immutable_scope BEFORE UPDATE ON approvals BEGIN
    SELECT CASE WHEN NEW.approval_id!=OLD.approval_id OR NEW.operation_id!=OLD.operation_id OR NEW.principal!=OLD.principal OR NEW.bound_payload_digest!=OLD.bound_payload_digest OR NEW.policy_digest!=OLD.policy_digest OR NEW.expires_at_ms!=OLD.expires_at_ms THEN RAISE(ABORT,'immutable approval scope') END;
    SELECT CASE WHEN OLD.consumed_at_ms IS NOT NULL AND NEW.consumed_at_ms IS NOT OLD.consumed_at_ms THEN RAISE(ABORT,'approval cannot be reused') END;
END;
-- Immutable records are append-only even for accidental low-level writers.
CREATE TRIGGER contracts_no_update BEFORE UPDATE ON contracts BEGIN SELECT RAISE(ABORT,'immutable contract'); END;
CREATE TRIGGER contracts_no_delete BEFORE DELETE ON contracts BEGIN SELECT RAISE(ABORT,'immutable contract'); END;
CREATE TRIGGER requirements_no_update BEFORE UPDATE ON requirements BEGIN SELECT RAISE(ABORT,'immutable criterion'); END;
CREATE TRIGGER requirements_no_delete BEFORE DELETE ON requirements BEGIN SELECT RAISE(ABORT,'immutable criterion'); END;
CREATE TRIGGER policies_no_update BEFORE UPDATE ON policies BEGIN SELECT RAISE(ABORT,'immutable policy'); END;
CREATE TRIGGER policies_no_delete BEFORE DELETE ON policies BEGIN SELECT RAISE(ABORT,'immutable policy'); END;
CREATE TRIGGER events_no_update BEFORE UPDATE ON events BEGIN SELECT RAISE(ABORT,'immutable event'); END;
CREATE TRIGGER events_no_delete BEFORE DELETE ON events BEGIN SELECT RAISE(ABORT,'immutable event'); END;
CREATE TRIGGER candidates_no_update BEFORE UPDATE ON candidates BEGIN SELECT RAISE(ABORT,'immutable candidate'); END;
CREATE TRIGGER candidates_no_delete BEFORE DELETE ON candidates BEGIN SELECT RAISE(ABORT,'immutable candidate'); END;
CREATE TRIGGER artifacts_no_update BEFORE UPDATE ON artifacts BEGIN SELECT RAISE(ABORT,'immutable artifact'); END;
CREATE TRIGGER artifacts_no_delete BEFORE DELETE ON artifacts BEGIN SELECT RAISE(ABORT,'immutable artifact'); END;
CREATE TRIGGER invocations_no_update BEFORE UPDATE ON invocations BEGIN SELECT RAISE(ABORT,'immutable invocation'); END;
CREATE TRIGGER invocations_no_delete BEFORE DELETE ON invocations BEGIN SELECT RAISE(ABORT,'immutable invocation'); END;
CREATE TRIGGER evidence_no_update BEFORE UPDATE ON evidence BEGIN SELECT RAISE(ABORT,'immutable evidence'); END;
CREATE TRIGGER evidence_no_delete BEFORE DELETE ON evidence BEGIN SELECT RAISE(ABORT,'immutable evidence'); END;
CREATE TRIGGER decisions_no_update BEFORE UPDATE ON acceptance_decisions BEGIN SELECT RAISE(ABORT,'immutable decision'); END;
CREATE TRIGGER decisions_no_delete BEFORE DELETE ON acceptance_decisions BEGIN SELECT RAISE(ABORT,'immutable decision'); END;
CREATE TRIGGER reservations_no_delete BEFORE DELETE ON budget_reservations BEGIN SELECT RAISE(ABORT,'budget history cannot be reset'); END;
CREATE TRIGGER tasks_no_delete BEFORE DELETE ON tasks BEGIN SELECT RAISE(ABORT,'task history cannot be reset'); END;
CREATE TRIGGER runs_no_delete BEFORE DELETE ON runs BEGIN SELECT RAISE(ABORT,'run history cannot be reset'); END;
CREATE TRIGGER steps_no_delete BEFORE DELETE ON step_executions BEGIN SELECT RAISE(ABORT,'step history cannot be reset'); END;
CREATE TRIGGER attempts_no_delete BEFORE DELETE ON attempts BEGIN SELECT RAISE(ABORT,'attempt history cannot be reset'); END;
CREATE TRIGGER operations_no_delete BEFORE DELETE ON operations BEGIN SELECT RAISE(ABORT,'operation history cannot be reset'); END;
CREATE TRIGGER approvals_no_delete BEFORE DELETE ON approvals BEGIN SELECT RAISE(ABORT,'approval history cannot be reset'); END;
