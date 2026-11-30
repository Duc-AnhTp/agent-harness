-- S1.1 forward migration. The migration runner executes this in ONE transaction.
-- V1 had no reliable dispatch ownership for active attempts. Refuse migration of
-- unresolved legacy executions; retain the original DB for operator reconciliation.
CREATE TEMP TABLE migration_guard (ok INTEGER NOT NULL CHECK(ok=1));
INSERT INTO migration_guard SELECT CASE WHEN EXISTS(SELECT 1 FROM runs WHERE state IN ('running','awaiting_verification','outcome_unknown')) OR EXISTS(SELECT 1 FROM attempts WHERE state IN ('running','outcome_unknown')) OR EXISTS(SELECT 1 FROM operations WHERE state IN ('dispatched','outcome_unknown')) THEN 0 ELSE 1 END;
DROP TABLE migration_guard;

DROP TRIGGER attempts_immutable_identity;
DROP TRIGGER runs_monotonic;
-- V1 attempt IDs are globally unique and rows are append-only. rowid is the
-- insertion order; legacy ownership was not reliable. Assign unique epochs
-- above the historical run/attempt high-water mark, without resetting any fence.
CREATE TEMP TABLE legacy_epochs AS SELECT a.attempt_id, a.run_id,
    ROW_NUMBER() OVER (PARTITION BY a.run_id ORDER BY a.rowid)+MAX(r.fence,(SELECT MAX(b.fence) FROM attempts b WHERE b.run_id=a.run_id)) AS epoch
    FROM attempts a JOIN runs r ON r.run_id=a.run_id;
UPDATE attempts SET fence=(SELECT epoch FROM legacy_epochs WHERE attempt_id=attempts.attempt_id);
UPDATE runs SET fence=COALESCE((SELECT MAX(epoch) FROM legacy_epochs WHERE run_id=runs.run_id),fence);
DROP TABLE legacy_epochs;
ALTER TABLE runs ADD COLUMN max_builder_attempts INTEGER NOT NULL DEFAULT 4 CHECK(max_builder_attempts>0);
CREATE UNIQUE INDEX attempts_one_epoch ON attempts(run_id,fence);
CREATE UNIQUE INDEX attempts_one_unresolved ON attempts(run_id) WHERE state IN ('running','outcome_unknown');

CREATE TABLE attempt_authorizations (
    attempt_id TEXT PRIMARY KEY REFERENCES attempts(attempt_id),
    policy_digest TEXT NOT NULL REFERENCES policies(policy_digest),
    principal TEXT NOT NULL CHECK(length(trim(principal))>0),
    boundary TEXT NOT NULL CHECK(boundary IN ('synthetic','user_process','verified_sandbox'))
) STRICT;
CREATE TABLE dispatch_claims (
    attempt_id TEXT PRIMARY KEY REFERENCES attempt_authorizations(attempt_id),
    engine_id TEXT NOT NULL,
    auth_profile TEXT NOT NULL CHECK(length(trim(auth_profile))>0),
    workspace_id TEXT NOT NULL CHECK(length(trim(workspace_id))>0),
    engine_version TEXT NOT NULL CHECK(length(trim(engine_version))>0),
    role TEXT NOT NULL CHECK(length(trim(role))>0),
    policy_digest TEXT NOT NULL REFERENCES policies(policy_digest)
) STRICT;
CREATE TRIGGER attempt_authority_valid BEFORE INSERT ON attempt_authorizations BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM attempts a JOIN runs r ON r.run_id=a.run_id JOIN project_policy_heads h ON h.project_id=r.project_id JOIN policies p ON p.policy_digest=h.policy_digest WHERE a.attempt_id=NEW.attempt_id AND a.fence=r.fence AND a.state='running' AND r.state='running' AND h.policy_digest=NEW.policy_digest AND json_extract(p.document_json,'$.owner')=NEW.principal) THEN RAISE(ABORT,'authority must bind current attempt and policy') END;
END;
CREATE TRIGGER dispatch_claim_valid BEFORE INSERT ON dispatch_claims BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM attempts a JOIN runs r ON r.run_id=a.run_id JOIN attempt_authorizations g ON g.attempt_id=a.attempt_id JOIN project_policy_heads h ON h.project_id=r.project_id JOIN budget_reservations b ON b.attempt_id=a.attempt_id WHERE a.attempt_id=NEW.attempt_id AND a.engine_id=NEW.engine_id AND a.fence=r.fence AND a.state='running' AND r.state='running' AND b.state='held' AND NEW.policy_digest=g.policy_digest AND NEW.policy_digest=h.policy_digest) THEN RAISE(ABORT,'dispatch requires current authority and committed reservation') END;
END;
CREATE TRIGGER attempt_authorizations_no_update BEFORE UPDATE ON attempt_authorizations BEGIN SELECT RAISE(ABORT,'immutable attempt authority'); END;
CREATE TRIGGER attempt_authorizations_no_delete BEFORE DELETE ON attempt_authorizations BEGIN SELECT RAISE(ABORT,'immutable attempt authority'); END;
CREATE TRIGGER dispatch_claims_no_update BEFORE UPDATE ON dispatch_claims BEGIN SELECT RAISE(ABORT,'immutable dispatch claim'); END;
CREATE TRIGGER dispatch_claims_no_delete BEFORE DELETE ON dispatch_claims BEGIN SELECT RAISE(ABORT,'dispatch may not be replayed'); END;

-- A verification run is not a builder attempt. It is read-only, budgeted
-- separately, and pins the candidate and verifier execution provenance.
CREATE TABLE verification_runs (
    verification_id TEXT PRIMARY KEY CHECK(length(trim(verification_id))>0),
    candidate_id TEXT NOT NULL,
    run_id TEXT NOT NULL,
    contract_digest TEXT NOT NULL,
    verifier_execution_id TEXT NOT NULL UNIQUE CHECK(length(trim(verifier_execution_id))>0),
    verifier_profile TEXT NOT NULL CHECK(length(trim(verifier_profile))>0),
    policy_digest TEXT NOT NULL REFERENCES policies(policy_digest),
    state TEXT NOT NULL CHECK(state IN ('running','inconclusive','accepted','rejected','outcome_unknown')),
    reserved_tokens INTEGER NOT NULL CHECK(reserved_tokens>=0),
    observed_tokens INTEGER CHECK(observed_tokens>=0),
    budget_state TEXT NOT NULL CHECK(budget_state IN ('held','unknown','settled')),
    report_json TEXT CHECK(report_json IS NULL OR json_valid(report_json)),
    CHECK((state='running' AND budget_state='held' AND report_json IS NULL) OR (state!='running' AND budget_state!='held' AND report_json IS NOT NULL)),
    CHECK(state!='outcome_unknown' OR budget_state='unknown'),
    CHECK(budget_state!='settled' OR observed_tokens IS NOT NULL),
    FOREIGN KEY(candidate_id,run_id,contract_digest) REFERENCES candidates(candidate_id,run_id,contract_digest),
    UNIQUE(verification_id,candidate_id,run_id,contract_digest)
) STRICT;
CREATE UNIQUE INDEX verification_one_unresolved ON verification_runs(run_id) WHERE state IN ('running','outcome_unknown');
CREATE TABLE verification_observations (
    verification_id TEXT NOT NULL REFERENCES verification_runs(verification_id),
    evidence_id TEXT NOT NULL UNIQUE,
    invocation_id TEXT NOT NULL UNIQUE,
    criterion_id TEXT NOT NULL,
    artifact_digest TEXT NOT NULL REFERENCES artifacts(artifact_digest),
    observation_json TEXT NOT NULL CHECK(json_valid(observation_json)),
    coverage_json TEXT NOT NULL CHECK(json_valid(coverage_json) AND json_type(coverage_json)='array'),
    checker_digest TEXT NOT NULL CHECK(length(checker_digest)=64 AND checker_digest NOT GLOB '*[^0-9a-f]*'),
    PRIMARY KEY(verification_id,criterion_id)
) STRICT;
ALTER TABLE invocations ADD COLUMN verification_id TEXT REFERENCES verification_runs(verification_id);
ALTER TABLE acceptance_decisions ADD COLUMN verification_id TEXT REFERENCES verification_runs(verification_id);
CREATE TRIGGER verification_begin_guard BEFORE INSERT ON verification_runs BEGIN
    SELECT CASE WHEN NEW.state!='running' OR NOT EXISTS(SELECT 1 FROM runs r JOIN project_policy_heads h ON h.project_id=r.project_id WHERE r.run_id=NEW.run_id AND r.current_candidate_id=NEW.candidate_id AND r.contract_digest=NEW.contract_digest AND r.state='awaiting_verification' AND h.policy_digest=NEW.policy_digest) THEN RAISE(ABORT,'verification requires current candidate and current policy') END;
    SELECT CASE WHEN EXISTS(SELECT 1 FROM acceptance_decisions WHERE candidate_id=NEW.candidate_id) OR EXISTS(SELECT 1 FROM attempts WHERE run_id=NEW.run_id AND state IN ('running','outcome_unknown')) THEN RAISE(ABORT,'candidate already decided or writer unresolved') END;
    SELECT CASE WHEN (SELECT COUNT(*) FROM verification_runs WHERE candidate_id=NEW.candidate_id)>=3 THEN RAISE(ABORT,'verification retry limit exceeded') END;
    SELECT CASE WHEN NEW.verifier_execution_id=(SELECT attempt_id FROM candidates WHERE candidate_id=NEW.candidate_id) THEN RAISE(ABORT,'verifier execution must differ from builder') END;
END;
CREATE TRIGGER verification_run_update BEFORE UPDATE ON verification_runs BEGIN
    SELECT CASE WHEN OLD.state!='running' OR NEW.state='running' OR NEW.verification_id!=OLD.verification_id OR NEW.candidate_id!=OLD.candidate_id OR NEW.run_id!=OLD.run_id OR NEW.contract_digest!=OLD.contract_digest OR NEW.verifier_execution_id!=OLD.verifier_execution_id OR NEW.verifier_profile!=OLD.verifier_profile OR NEW.policy_digest!=OLD.policy_digest OR NEW.reserved_tokens!=OLD.reserved_tokens THEN RAISE(ABORT,'immutable verification history') END;
    SELECT CASE WHEN NEW.state IN ('accepted','rejected') AND NOT EXISTS(SELECT 1 FROM acceptance_decisions d WHERE d.verification_id=NEW.verification_id AND d.candidate_id=NEW.candidate_id AND d.outcome=NEW.state) THEN RAISE(ABORT,'terminal verification requires final decision') END;
    SELECT CASE WHEN NEW.state IN ('inconclusive','outcome_unknown') AND EXISTS(SELECT 1 FROM acceptance_decisions d WHERE d.verification_id=NEW.verification_id) THEN RAISE(ABORT,'incomplete verification cannot have final decision') END;
END;
CREATE TRIGGER verification_no_delete BEFORE DELETE ON verification_runs BEGIN SELECT RAISE(ABORT,'immutable verification history'); END;
CREATE TRIGGER verification_observation_insert BEFORE INSERT ON verification_observations BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM verification_runs v JOIN requirements q ON q.contract_digest=v.contract_digest AND q.criterion_id=NEW.criterion_id WHERE v.verification_id=NEW.verification_id AND v.state='running' AND q.checker_digest=NEW.checker_digest) THEN RAISE(ABORT,'observation requires live verification and matching checker') END;
END;
CREATE TRIGGER verification_observation_no_update BEFORE UPDATE ON verification_observations BEGIN SELECT RAISE(ABORT,'immutable verification observation'); END;
CREATE TRIGGER verification_observation_no_delete BEFORE DELETE ON verification_observations BEGIN SELECT RAISE(ABORT,'immutable verification observation'); END;
CREATE TRIGGER invocation_v2_provenance BEFORE INSERT ON invocations BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM verification_runs v JOIN verification_observations o ON o.verification_id=v.verification_id WHERE v.verification_id=NEW.verification_id AND v.candidate_id=NEW.candidate_id AND v.run_id=NEW.run_id AND v.contract_digest=NEW.contract_digest AND v.state='running' AND o.invocation_id=NEW.invocation_id AND o.criterion_id=NEW.criterion_id AND o.artifact_digest=NEW.artifact_digest AND o.observation_json=NEW.observed_json AND o.coverage_json=NEW.coverage_json AND o.checker_digest=NEW.checker_digest) THEN RAISE(ABORT,'invocation requires independent verification provenance') END;
END;
CREATE TRIGGER decision_v2_provenance BEFORE INSERT ON acceptance_decisions BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM verification_runs v WHERE v.verification_id=NEW.verification_id AND v.candidate_id=NEW.candidate_id AND v.run_id=NEW.run_id AND v.contract_digest=NEW.contract_digest AND v.state='running' AND v.policy_digest=(SELECT h.policy_digest FROM runs r JOIN project_policy_heads h ON h.project_id=r.project_id WHERE r.run_id=NEW.run_id)) THEN RAISE(ABORT,'decision requires current verification and policy') END;
    SELECT CASE WHEN EXISTS(SELECT 1 FROM evidence e JOIN invocations i ON i.invocation_id=e.invocation_id WHERE e.candidate_id=NEW.candidate_id AND i.verification_id IS NOT NEW.verification_id) THEN RAISE(ABORT,'decision cannot mix verification runs') END;
END;

CREATE VIEW run_charged_tokens AS SELECT run_id, SUM(charged) AS charged FROM (
    SELECT run_id, CASE WHEN state='settled' THEN observed_tokens ELSE MAX(reserved_tokens,COALESCE(observed_tokens,0)) END AS charged FROM budget_reservations
    UNION ALL SELECT run_id, CASE WHEN budget_state='settled' THEN observed_tokens ELSE MAX(reserved_tokens,COALESCE(observed_tokens,0)) END FROM verification_runs
) GROUP BY run_id;
DROP TRIGGER budget_within_limit;
CREATE TRIGGER budget_within_limit BEFORE INSERT ON budget_reservations BEGIN
    SELECT CASE WHEN NEW.reserved_tokens+COALESCE((SELECT charged FROM run_charged_tokens WHERE run_id=NEW.run_id),0)>MIN((SELECT token_limit FROM runs WHERE run_id=NEW.run_id),COALESCE((SELECT json_extract(p.document_json,'$.run_token_limit') FROM runs r JOIN project_policy_heads h ON h.project_id=r.project_id JOIN policies p ON p.policy_digest=h.policy_digest WHERE r.run_id=NEW.run_id),(SELECT token_limit FROM runs WHERE run_id=NEW.run_id))) THEN RAISE(ABORT,'budget exceeded') END;
END;
CREATE TRIGGER verification_budget_limit BEFORE INSERT ON verification_runs BEGIN
    SELECT CASE WHEN NEW.reserved_tokens+COALESCE((SELECT charged FROM run_charged_tokens WHERE run_id=NEW.run_id),0)>MIN((SELECT token_limit FROM runs WHERE run_id=NEW.run_id),COALESCE((SELECT json_extract(p.document_json,'$.run_token_limit') FROM policies p WHERE p.policy_digest=NEW.policy_digest),(SELECT token_limit FROM runs WHERE run_id=NEW.run_id))) THEN RAISE(ABORT,'budget exceeded') END;
END;

DROP TRIGGER attempts_require_owner;
CREATE TRIGGER attempts_require_owner BEFORE INSERT ON attempts BEGIN
    SELECT CASE WHEN NEW.state!='running' OR NOT EXISTS(SELECT 1 FROM runs r JOIN step_executions s ON s.run_id=r.run_id WHERE r.run_id=NEW.run_id AND s.step_id=NEW.step_id AND r.state='running' AND s.state='running' AND r.fence=NEW.fence AND (NOT EXISTS(SELECT 1 FROM attempts WHERE run_id=NEW.run_id) OR NEW.fence=(SELECT MAX(fence)+1 FROM attempts WHERE run_id=NEW.run_id))) THEN RAISE(ABORT,'attempt requires new current epoch') END;
    SELECT CASE WHEN (SELECT COUNT(*) FROM attempts WHERE run_id=NEW.run_id)>=(SELECT max_builder_attempts FROM runs WHERE run_id=NEW.run_id) THEN RAISE(ABORT,'builder attempt limit exceeded') END;
    SELECT CASE WHEN EXISTS(SELECT 1 FROM verification_runs WHERE run_id=NEW.run_id AND state IN ('running','outcome_unknown')) THEN RAISE(ABORT,'unresolved verification') END;
END;
CREATE TRIGGER attempts_immutable_identity BEFORE UPDATE ON attempts BEGIN
    SELECT CASE WHEN NEW.attempt_id!=OLD.attempt_id OR NEW.run_id!=OLD.run_id OR NEW.step_id!=OLD.step_id OR NEW.engine_id!=OLD.engine_id OR NEW.fence!=OLD.fence THEN RAISE(ABORT,'immutable attempt scope') END;
    SELECT CASE WHEN OLD.state!='running' AND (NEW.state!=OLD.state OR NEW.failure_cause IS NOT OLD.failure_cause OR NEW.effect_certainty IS NOT OLD.effect_certainty) THEN RAISE(ABORT,'terminal or unresolved attempt requires preserved history') END;
    SELECT CASE WHEN OLD.state='running' AND NOT EXISTS(SELECT 1 FROM runs WHERE run_id=OLD.run_id AND fence=OLD.fence AND state='running') THEN RAISE(ABORT,'stale attempt owner') END;
END;
CREATE TRIGGER runs_monotonic BEFORE UPDATE ON runs BEGIN
    SELECT CASE WHEN NEW.revision!=OLD.revision+1 OR NEW.fence!=OLD.fence+CASE WHEN NEW.state='running' AND OLD.state!='running' THEN 1 ELSE 0 END THEN RAISE(ABORT,'stale revision or invalid ownership epoch') END;
    SELECT CASE WHEN NEW.run_id!=OLD.run_id OR NEW.project_id!=OLD.project_id OR NEW.task_id!=OLD.task_id OR NEW.task_version!=OLD.task_version OR NEW.contract_digest!=OLD.contract_digest OR NEW.policy_digest!=OLD.policy_digest OR NEW.token_limit!=OLD.token_limit OR NEW.max_builder_attempts!=OLD.max_builder_attempts THEN RAISE(ABORT,'immutable run definition') END;
    SELECT CASE WHEN OLD.state IN ('accepted','cancelled') AND (NEW.state!=OLD.state OR NEW.current_candidate_id IS NOT OLD.current_candidate_id) THEN RAISE(ABORT,'terminal run cannot reopen or change candidate') END;
    SELECT CASE WHEN NEW.state!=OLD.state AND NOT (
        (OLD.state='ready' AND NEW.state IN ('running','cancelled')) OR
        (OLD.state='running' AND NEW.state IN ('awaiting_verification','needs_repair','blocked','outcome_unknown','cancelled')) OR
        (OLD.state='awaiting_verification' AND NEW.state IN ('accepted','needs_repair','blocked','outcome_unknown','cancelled')) OR
        (OLD.state='needs_repair' AND NEW.state IN ('running','cancelled')) OR
        (OLD.state='blocked' AND (NEW.state='cancelled' OR (NEW.state='ready' AND OLD.current_candidate_id IS NULL AND NEW.current_candidate_id IS NULL AND EXISTS(SELECT 1 FROM attempts a JOIN recovery_directives d ON d.attempt_id=a.attempt_id WHERE a.run_id=OLD.run_id AND a.fence=OLD.fence AND a.state='failed' AND d.status='acknowledged' AND d.certainty='no_effect' AND d.action IN ('retry_after_backoff','wait_for_credentials','wait_for_quota'))) OR (NEW.state='awaiting_verification' AND NEW.current_candidate_id IS OLD.current_candidate_id AND EXISTS(SELECT 1 FROM verification_runs v WHERE v.candidate_id=OLD.current_candidate_id AND v.state='inconclusive') AND NOT EXISTS(SELECT 1 FROM acceptance_decisions d WHERE d.candidate_id=OLD.current_candidate_id))))
    ) THEN RAISE(ABORT,'invalid run transition; reconciliation requires an explicit use case') END;
    SELECT CASE WHEN NEW.state='running' AND (NEW.current_candidate_id IS NOT NULL OR EXISTS(SELECT 1 FROM attempts WHERE run_id=NEW.run_id AND state IN ('running','outcome_unknown')) OR EXISTS(SELECT 1 FROM verification_runs WHERE run_id=NEW.run_id AND state IN ('running','outcome_unknown'))) THEN RAISE(ABORT,'fresh attempt requires no unresolved owner') END;
    SELECT CASE WHEN OLD.state='running' AND NEW.state!='running' AND NOT EXISTS(SELECT 1 FROM attempts a WHERE a.run_id=OLD.run_id AND a.fence=OLD.fence AND ((NEW.state='awaiting_verification' AND a.state='succeeded') OR (NEW.state='needs_repair' AND a.state='failed' AND a.failure_cause='product' AND a.effect_certainty IN ('no_effect','confirmed')) OR (NEW.state='blocked' AND a.state='failed') OR (NEW.state='outcome_unknown' AND a.state='outcome_unknown') OR (NEW.state='cancelled' AND a.state='cancelled'))) THEN RAISE(ABORT,'current attempt outcome must match run transition') END;
    SELECT CASE WHEN NEW.state!='running' AND OLD.state!='running' AND NEW.current_candidate_id IS NOT OLD.current_candidate_id THEN RAISE(ABORT,'frozen candidate cannot change during verification') END;
    SELECT CASE WHEN OLD.state='awaiting_verification' AND NEW.state='needs_repair' AND NOT EXISTS(SELECT 1 FROM acceptance_decisions d WHERE d.run_id=OLD.run_id AND d.candidate_id=OLD.current_candidate_id AND d.outcome='rejected') THEN RAISE(ABORT,'verification repair requires rejected decision') END;
    SELECT CASE WHEN OLD.state='awaiting_verification' AND NEW.state!='awaiting_verification' AND EXISTS(SELECT 1 FROM verification_runs WHERE run_id=OLD.run_id AND state='running') THEN RAISE(ABORT,'verification must finish before run transition') END;
    SELECT CASE WHEN NEW.state='awaiting_verification' AND NEW.current_candidate_id IS NULL THEN RAISE(ABORT,'verification requires candidate') END;
    SELECT CASE WHEN NEW.current_candidate_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM candidates c WHERE c.candidate_id=NEW.current_candidate_id AND c.run_id=NEW.run_id AND c.contract_digest=NEW.contract_digest) THEN RAISE(ABORT,'candidate scope mismatch') END;
END;
CREATE TRIGGER candidate_requires_dispatch BEFORE INSERT ON candidates BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM dispatch_claims WHERE attempt_id=NEW.attempt_id) THEN RAISE(ABORT,'candidate requires durable dispatch claim') END;
END;
CREATE TRIGGER budget_current_owner BEFORE UPDATE ON budget_reservations WHEN NEW.state IS NOT OLD.state OR NEW.observed_tokens IS NOT OLD.observed_tokens BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM attempts a JOIN runs r ON r.run_id=a.run_id WHERE a.attempt_id=OLD.attempt_id AND a.fence=r.fence AND r.state='running') THEN RAISE(ABORT,'historical attempt cannot settle budget') END;
END;

-- Delivery remains disabled: prevent backwards states and token reset even in
-- placeholder tables. A real broker still needs scoped approval and reconcile.
CREATE TRIGGER operation_state_guard BEFORE UPDATE OF state ON operations WHEN NEW.state!=OLD.state BEGIN
    SELECT CASE WHEN NOT ((OLD.state='intent' AND NEW.state IN ('dispatched','failed')) OR (OLD.state='dispatched' AND NEW.state IN ('confirmed','failed','outcome_unknown')) OR (OLD.state='outcome_unknown' AND NEW.state IN ('confirmed','failed'))) THEN RAISE(ABORT,'invalid delivery lifecycle') END;
    SELECT CASE WHEN NEW.state='dispatched' AND NOT EXISTS(SELECT 1 FROM runs r JOIN project_policy_heads h ON h.project_id=r.project_id JOIN approvals a ON a.operation_id=NEW.operation_id WHERE r.run_id=NEW.run_id AND r.state='accepted' AND h.policy_digest=NEW.policy_digest AND a.policy_digest=NEW.policy_digest AND a.bound_payload_digest=NEW.payload_digest AND a.consumed_at_ms IS NOT NULL AND a.expires_at_ms>CAST(unixepoch('now')*1000 AS INTEGER)) THEN RAISE(ABORT,'delivery requires accepted candidate and current consumed approval') END;
END;
CREATE TRIGGER lease_no_delete BEFORE DELETE ON resource_leases BEGIN SELECT RAISE(ABORT,'preserve fence epoch; reacquire by update'); END;
CREATE TRIGGER lease_identity_immutable BEFORE UPDATE ON resource_leases WHEN NEW.resource_id!=OLD.resource_id BEGIN SELECT RAISE(ABORT,'immutable resource identity'); END;

-- Durable native accounting: event identity is scoped to the provider account,
-- project, native session and counter epoch. The executor is still disabled.
CREATE TABLE usage_sessions (
    engine_id TEXT NOT NULL,
    auth_profile TEXT NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(project_id),
    session_id TEXT NOT NULL CHECK(length(trim(session_id))>0),
    epoch INTEGER NOT NULL CHECK(epoch>=0),
    mode TEXT NOT NULL CHECK(mode IN ('delta','cumulative')),
    owner_attempt_id TEXT NOT NULL REFERENCES dispatch_claims(attempt_id),
    input_baseline INTEGER CHECK(input_baseline>=0),
    output_baseline INTEGER CHECK(output_baseline>=0),
    PRIMARY KEY(engine_id,auth_profile,project_id,session_id,epoch)
) STRICT;
CREATE TABLE usage_events (
    engine_id TEXT NOT NULL,
    auth_profile TEXT NOT NULL,
    project_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    epoch INTEGER NOT NULL,
    event_key TEXT NOT NULL CHECK(length(trim(event_key))>0),
    attempt_id TEXT NOT NULL REFERENCES dispatch_claims(attempt_id),
    input_total INTEGER CHECK(input_total>=0),
    output_total INTEGER CHECK(output_total>=0),
    input_delta INTEGER CHECK(input_delta>=0),
    output_delta INTEGER CHECK(output_delta>=0),
    PRIMARY KEY(engine_id,auth_profile,project_id,session_id,epoch,event_key),
    FOREIGN KEY(engine_id,auth_profile,project_id,session_id,epoch) REFERENCES usage_sessions(engine_id,auth_profile,project_id,session_id,epoch)
) STRICT;
CREATE TRIGGER usage_session_owner_insert BEFORE INSERT ON usage_sessions BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM dispatch_claims d JOIN attempts a ON a.attempt_id=d.attempt_id JOIN runs r ON r.run_id=a.run_id WHERE d.attempt_id=NEW.owner_attempt_id AND d.engine_id=NEW.engine_id AND d.auth_profile=NEW.auth_profile AND r.project_id=NEW.project_id AND a.state='running' AND r.state='running' AND a.fence=r.fence) THEN RAISE(ABORT,'usage session requires active claimed dispatch') END;
END;
CREATE TRIGGER usage_session_owner_update BEFORE UPDATE ON usage_sessions BEGIN
    SELECT CASE WHEN NEW.engine_id!=OLD.engine_id OR NEW.auth_profile!=OLD.auth_profile OR NEW.project_id!=OLD.project_id OR NEW.session_id!=OLD.session_id OR NEW.epoch!=OLD.epoch OR NEW.mode!=OLD.mode THEN RAISE(ABORT,'immutable accounting scope') END;
    SELECT CASE WHEN OLD.input_baseline IS NOT NULL AND (NEW.input_baseline IS NULL OR NEW.input_baseline<OLD.input_baseline) OR OLD.output_baseline IS NOT NULL AND (NEW.output_baseline IS NULL OR NEW.output_baseline<OLD.output_baseline) THEN RAISE(ABORT,'accounting baseline cannot regress') END;
    SELECT CASE WHEN NEW.owner_attempt_id!=OLD.owner_attempt_id AND EXISTS(SELECT 1 FROM attempts WHERE attempt_id=OLD.owner_attempt_id AND state IN ('running','outcome_unknown')) THEN RAISE(ABORT,'accounting session owner unresolved') END;
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM dispatch_claims d JOIN attempts a ON a.attempt_id=d.attempt_id JOIN runs r ON r.run_id=a.run_id WHERE d.attempt_id=NEW.owner_attempt_id AND d.engine_id=NEW.engine_id AND d.auth_profile=NEW.auth_profile AND r.project_id=NEW.project_id AND a.state='running' AND r.state='running' AND a.fence=r.fence) THEN RAISE(ABORT,'accounting update requires current claimed owner') END;
END;
CREATE TRIGGER usage_session_no_delete BEFORE DELETE ON usage_sessions BEGIN SELECT RAISE(ABORT,'accounting baseline cannot reset'); END;
CREATE TRIGGER usage_event_owner BEFORE INSERT ON usage_events BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM usage_sessions s JOIN attempts a ON a.attempt_id=s.owner_attempt_id JOIN runs r ON r.run_id=a.run_id WHERE s.engine_id=NEW.engine_id AND s.auth_profile=NEW.auth_profile AND s.project_id=NEW.project_id AND s.session_id=NEW.session_id AND s.epoch=NEW.epoch AND s.owner_attempt_id=NEW.attempt_id AND a.state='running' AND r.state='running' AND a.fence=r.fence) THEN RAISE(ABORT,'usage event requires current session owner') END;
END;
CREATE TRIGGER usage_event_no_update BEFORE UPDATE ON usage_events BEGIN SELECT RAISE(ABORT,'immutable accounting event'); END;
CREATE TRIGGER usage_event_no_delete BEFORE DELETE ON usage_events BEGIN SELECT RAISE(ABORT,'accounting history cannot reset'); END;
CREATE INDEX usage_events_by_attempt ON usage_events(attempt_id);
CREATE VIEW attempt_usage_totals AS SELECT attempt_id, SUM(COALESCE(input_delta,0)+COALESCE(output_delta,0)) AS known_tokens, SUM(CASE WHEN input_delta IS NULL OR output_delta IS NULL THEN 1 ELSE 0 END) AS incomplete_events FROM usage_events GROUP BY attempt_id;

-- Explicit recovery recommendations are durable. Only a future reconciler may
-- resolve unknown effects; known retry directives never automatically dispatch.
CREATE TABLE recovery_directives (
    attempt_id TEXT PRIMARY KEY REFERENCES attempts(attempt_id),
    action TEXT NOT NULL CHECK(action IN ('repair','retry_after_backoff','wait_for_credentials','wait_for_quota','blocked','cancelled','reconcile')),
    certainty TEXT NOT NULL CHECK(certainty IN ('no_effect','confirmed','partial','unknown')),
    status TEXT NOT NULL CHECK(status IN ('pending','acknowledged')),
    CHECK(action!='reconcile' OR status='pending')
) STRICT;
CREATE TRIGGER recovery_no_delete BEFORE DELETE ON recovery_directives BEGIN SELECT RAISE(ABORT,'immutable recovery history'); END;
CREATE TRIGGER recovery_scope_immutable BEFORE UPDATE ON recovery_directives WHEN NEW.attempt_id!=OLD.attempt_id OR NEW.action!=OLD.action OR NEW.certainty!=OLD.certainty OR OLD.status!='pending' OR NEW.status!='acknowledged' BEGIN SELECT RAISE(ABORT,'invalid recovery transition'); END;

-- A retry after explicit operator acknowledgement may reopen a blocked
-- implementation step. A blocked QA never modifies that completed step.
DROP TRIGGER step_lifecycle;
CREATE TRIGGER step_lifecycle BEFORE UPDATE OF state ON step_executions WHEN NEW.state!=OLD.state BEGIN
    SELECT CASE WHEN NOT (
        (OLD.state='pending' AND NEW.state IN ('running','cancelled')) OR
        (OLD.state='running' AND NEW.state IN ('succeeded','retryable','blocked','outcome_unknown','cancelled')) OR
        (OLD.state='succeeded' AND NEW.state='retryable') OR
        (OLD.state='retryable' AND NEW.state IN ('running','cancelled')) OR
        (OLD.state='blocked' AND (NEW.state='cancelled' OR (NEW.state='running' AND EXISTS(SELECT 1 FROM attempts a JOIN recovery_directives d ON d.attempt_id=a.attempt_id JOIN runs r ON r.run_id=a.run_id WHERE a.run_id=NEW.run_id AND a.step_id=NEW.step_id AND a.fence=r.fence-1 AND d.status='acknowledged' AND d.certainty='no_effect'))))
    ) THEN RAISE(ABORT,'invalid step transition') END;
    SELECT CASE WHEN NEW.state='running' AND NOT EXISTS(SELECT 1 FROM runs WHERE run_id=NEW.run_id AND state='running') THEN RAISE(ABORT,'step start requires running workflow') END;
    SELECT CASE WHEN NEW.state='retryable' AND NOT EXISTS(SELECT 1 FROM runs WHERE run_id=NEW.run_id AND state='needs_repair') THEN RAISE(ABORT,'retryable step requires explicit repair state') END;
    SELECT CASE WHEN OLD.state='succeeded' AND NEW.state='retryable' AND NOT EXISTS(SELECT 1 FROM runs r JOIN acceptance_decisions d ON d.run_id=r.run_id AND d.candidate_id=r.current_candidate_id JOIN candidates c ON c.candidate_id=d.candidate_id WHERE r.run_id=NEW.run_id AND c.step_id=NEW.step_id AND d.outcome='rejected') THEN RAISE(ABORT,'completed step repair requires its rejected decision') END;
END;
CREATE TRIGGER evidence_v2_provenance BEFORE INSERT ON evidence BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM invocations i JOIN verification_observations o ON o.verification_id=i.verification_id AND o.invocation_id=i.invocation_id WHERE i.invocation_id=NEW.invocation_id AND o.evidence_id=NEW.evidence_id AND o.criterion_id=NEW.criterion_id AND o.artifact_digest=NEW.artifact_digest) THEN RAISE(ABORT,'evidence identity differs from verifier observation') END;
END;
CREATE TRIGGER operation_initial_state BEFORE INSERT ON operations WHEN NEW.state!='intent' BEGIN SELECT RAISE(ABORT,'operation must begin at intent'); END;
