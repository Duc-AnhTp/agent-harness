-- Native authority is layered on existing reservations, never inferred from
-- an old synthetic claim. Immutable receipts preserve crash ambiguity.
CREATE TABLE native_operations (
    operation_id TEXT PRIMARY KEY CHECK(length(operation_id) BETWEEN 1 AND 255),
    run_id TEXT NOT NULL REFERENCES runs(run_id),
    attempt_id TEXT REFERENCES attempts(attempt_id),
    verification_id TEXT REFERENCES verification_runs(verification_id),
    role TEXT NOT NULL CHECK(role IN ('builder','verification')),
    revision INTEGER NOT NULL CHECK(revision>=0),
    fence INTEGER NOT NULL CHECK(fence>0),
    principal TEXT NOT NULL,
    policy_digest TEXT NOT NULL REFERENCES policies(policy_digest),
    request_digest TEXT NOT NULL CHECK(length(request_digest)=64),
    workspace_digest TEXT NOT NULL CHECK(length(workspace_digest)=64),
    binding_json TEXT NOT NULL CHECK(json_valid(binding_json)),
    profile TEXT NOT NULL CHECK(profile IN ('controlled-fixture','restricted-sandbox','native-checker-controlled','native-checker-isolated')),
    boundary TEXT NOT NULL CHECK(boundary IN ('user_process','verified_sandbox')),
    metering TEXT NOT NULL CHECK(metering IN ('provider','fixture','checker')),
    state TEXT NOT NULL DEFAULT 'prepared' CHECK(state IN ('prepared','claimed','running','exited','effect_confirmed','unknown','terminal','abandoned')),
    process_identity TEXT,
    teardown_confirmed INTEGER NOT NULL DEFAULT 0 CHECK(teardown_confirmed IN (0,1)),
    effect_digest TEXT CHECK(effect_digest IS NULL OR length(effect_digest)=64),
    usage_complete INTEGER NOT NULL DEFAULT 0 CHECK(usage_complete IN (0,1)),
    observed_tokens INTEGER CHECK(observed_tokens IS NULL OR observed_tokens>=0),
    quarantined INTEGER NOT NULL DEFAULT 0 CHECK(quarantined IN (0,1)),
    CHECK((role='builder' AND attempt_id IS NOT NULL AND verification_id IS NULL) OR (role='verification' AND attempt_id IS NULL AND verification_id IS NOT NULL)),
    UNIQUE(attempt_id), UNIQUE(verification_id)
) STRICT;
CREATE INDEX native_operations_by_run ON native_operations(run_id,state);
CREATE TABLE native_observations (
    operation_id TEXT NOT NULL REFERENCES native_operations(operation_id),
    observation_id TEXT NOT NULL CHECK(length(observation_id) BETWEEN 1 AND 255),
    sequence INTEGER NOT NULL CHECK(sequence>0),
    kind TEXT NOT NULL,
    payload_json TEXT NOT NULL CHECK(json_valid(payload_json)),
    PRIMARY KEY(operation_id,observation_id), UNIQUE(operation_id,sequence)
) STRICT;
CREATE TRIGGER native_intent_valid BEFORE INSERT ON native_operations BEGIN
    SELECT CASE WHEN NEW.state!='prepared' OR NEW.process_identity IS NOT NULL OR NEW.teardown_confirmed!=0 OR NEW.effect_digest IS NOT NULL OR NEW.usage_complete!=0 OR NEW.observed_tokens IS NOT NULL OR NEW.quarantined!=0 THEN RAISE(ABORT,'native operation must start prepared') END;
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM runs r JOIN project_policy_heads h ON h.project_id=r.project_id JOIN policies p ON p.policy_digest=h.policy_digest WHERE r.run_id=NEW.run_id AND r.revision=NEW.revision AND r.fence=NEW.fence AND h.policy_digest=NEW.policy_digest AND json_extract(p.document_json,'$.owner')=NEW.principal AND (json_type(p.document_json,'$.require_sandbox')='false' OR NEW.boundary='verified_sandbox')) THEN RAISE(ABORT,'native intent requires current authority') END;
    SELECT CASE WHEN NEW.role='builder' AND NOT EXISTS(SELECT 1 FROM attempts a JOIN runs r ON r.run_id=a.run_id JOIN attempt_authorizations z ON z.attempt_id=a.attempt_id JOIN budget_reservations b ON b.attempt_id=a.attempt_id WHERE a.attempt_id=NEW.attempt_id AND a.run_id=NEW.run_id AND a.state='running' AND r.state='running' AND a.fence=r.fence AND b.state='held' AND z.boundary=NEW.boundary AND z.policy_digest=NEW.policy_digest AND NOT EXISTS(SELECT 1 FROM dispatch_claims d WHERE d.attempt_id=a.attempt_id)) THEN RAISE(ABORT,'native builder intent requires unclaimed held owner') END;
    SELECT CASE WHEN NEW.role='verification' AND NOT EXISTS(SELECT 1 FROM verification_runs v JOIN runs r ON r.run_id=v.run_id WHERE v.verification_id=NEW.verification_id AND v.run_id=NEW.run_id AND v.state='running' AND v.budget_state='held' AND v.verifier_profile=NEW.profile AND v.policy_digest=NEW.policy_digest AND r.state='awaiting_verification' AND r.current_candidate_id=v.candidate_id AND NOT EXISTS(SELECT 1 FROM verification_dispatch_claims c WHERE c.verification_id=v.verification_id)) THEN RAISE(ABORT,'native checker intent requires unclaimed held owner') END;
END;
CREATE TRIGGER native_identity_immutable BEFORE UPDATE ON native_operations WHEN NEW.operation_id IS NOT OLD.operation_id OR NEW.run_id IS NOT OLD.run_id OR NEW.attempt_id IS NOT OLD.attempt_id OR NEW.verification_id IS NOT OLD.verification_id OR NEW.role IS NOT OLD.role OR NEW.revision IS NOT OLD.revision OR NEW.fence IS NOT OLD.fence OR NEW.principal IS NOT OLD.principal OR NEW.policy_digest IS NOT OLD.policy_digest OR NEW.request_digest IS NOT OLD.request_digest OR NEW.workspace_digest IS NOT OLD.workspace_digest OR NEW.binding_json IS NOT OLD.binding_json OR NEW.profile IS NOT OLD.profile OR NEW.boundary IS NOT OLD.boundary OR NEW.metering IS NOT OLD.metering BEGIN SELECT RAISE(ABORT,'immutable native operation authority'); END;
CREATE TRIGGER native_state_monotonic BEFORE UPDATE ON native_operations BEGIN
    SELECT CASE WHEN OLD.state IN ('terminal','abandoned') THEN RAISE(ABORT,'terminal native operation is immutable') END;
    SELECT CASE WHEN OLD.state='prepared' AND NEW.state NOT IN ('claimed','unknown','abandoned') THEN RAISE(ABORT,'claim before observation') END;
    SELECT CASE WHEN OLD.state!='prepared' AND NEW.state IN ('prepared','claimed') THEN RAISE(ABORT,'native claim cannot replay') END;
    SELECT CASE WHEN NEW.teardown_confirmed<OLD.teardown_confirmed OR NEW.usage_complete<OLD.usage_complete OR (OLD.effect_digest IS NOT NULL AND NEW.effect_digest IS NOT OLD.effect_digest) OR (OLD.process_identity IS NOT NULL AND NEW.process_identity IS NOT OLD.process_identity) THEN RAISE(ABORT,'native proof cannot regress or change identity') END;
    SELECT CASE WHEN NEW.state='terminal' AND (NEW.teardown_confirmed!=1 OR NEW.effect_digest IS NULL OR NEW.usage_complete!=1 OR NEW.observed_tokens IS NULL OR NEW.quarantined!=0) THEN RAISE(ABORT,'native terminal requires independent process effect and usage proofs') END;
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM runs r JOIN project_policy_heads h ON h.project_id=r.project_id WHERE r.run_id=NEW.run_id AND r.revision=NEW.revision AND r.fence=NEW.fence AND h.policy_digest=NEW.policy_digest) THEN RAISE(ABORT,'stale native owner') END;
END;
CREATE TRIGGER native_no_delete BEFORE DELETE ON native_operations BEGIN SELECT RAISE(ABORT,'preserve native operation history'); END;
CREATE TRIGGER native_observation_no_update BEFORE UPDATE ON native_observations BEGIN SELECT RAISE(ABORT,'immutable native observation'); END;
CREATE TRIGGER native_observation_no_delete BEFORE DELETE ON native_observations BEGIN SELECT RAISE(ABORT,'preserve native observation history'); END;
CREATE TRIGGER native_observation_owner BEFORE INSERT ON native_observations BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM native_operations n JOIN runs r ON r.run_id=n.run_id JOIN project_policy_heads h ON h.project_id=r.project_id WHERE n.operation_id=NEW.operation_id AND n.state NOT IN ('prepared','terminal') AND n.revision=r.revision AND n.fence=r.fence AND n.policy_digest=h.policy_digest) THEN RAISE(ABORT,'native observation requires current claimed owner') END;
END;

-- Native claims require a prepared intent in addition to the original QA
-- reservation and current candidate/contract. Synthetic policy stays unchanged.
DROP TRIGGER verification_dispatch_claim_valid;
CREATE TRIGGER verification_dispatch_claim_valid BEFORE INSERT ON verification_dispatch_claims BEGIN
    SELECT CASE WHEN NOT EXISTS (
        SELECT 1 FROM verification_runs v JOIN runs r ON r.run_id=v.run_id
        JOIN project_policy_heads h ON h.project_id=r.project_id JOIN policies p ON p.policy_digest=h.policy_digest
        WHERE v.verification_id=NEW.verification_id AND v.state='running' AND v.budget_state='held'
          AND r.state='awaiting_verification' AND r.current_candidate_id=v.candidate_id
          AND r.revision=NEW.run_revision AND r.fence=NEW.fence
          AND h.policy_digest=NEW.policy_digest AND v.policy_digest=NEW.policy_digest
          AND json_extract(p.document_json,'$.owner')=NEW.principal
          AND ((v.verifier_profile='synthetic' AND json_type(p.document_json,'$.require_sandbox')='false') OR EXISTS(
              SELECT 1 FROM native_operations n WHERE n.verification_id=v.verification_id AND n.state='prepared'
                AND n.principal=NEW.principal AND n.revision=NEW.run_revision AND n.fence=NEW.fence AND n.policy_digest=NEW.policy_digest
                AND n.profile=v.verifier_profile AND (json_type(p.document_json,'$.require_sandbox')='false' OR n.boundary='verified_sandbox')))
          AND NOT EXISTS(SELECT 1 FROM verification_abandonments a WHERE a.verification_id=v.verification_id)
    ) THEN RAISE(ABORT,'verification claim requires current authority and held reservation') END;
END;

CREATE TABLE native_continuations (
    grant_id TEXT PRIMARY KEY CHECK(length(grant_id) BETWEEN 1 AND 255),
    operation_id TEXT NOT NULL REFERENCES native_operations(operation_id),
    binding_json TEXT NOT NULL CHECK(json_valid(binding_json)),
    expires_at INTEGER NOT NULL CHECK(expires_at>0),
    claimed_at INTEGER CHECK(claimed_at IS NULL OR claimed_at>=0)
) STRICT;
CREATE TRIGGER native_continuation_immutable BEFORE UPDATE ON native_continuations WHEN NEW.grant_id IS NOT OLD.grant_id OR NEW.operation_id IS NOT OLD.operation_id OR NEW.binding_json IS NOT OLD.binding_json OR NEW.expires_at IS NOT OLD.expires_at OR OLD.claimed_at IS NOT NULL OR NEW.claimed_at IS NULL OR NEW.claimed_at>=NEW.expires_at BEGIN SELECT RAISE(ABORT,'continuation grant can only be consumed once before expiry'); END;
CREATE TRIGGER native_continuation_no_delete BEFORE DELETE ON native_continuations BEGIN SELECT RAISE(ABORT,'preserve continuation grant history'); END;

-- Existing generic APIs cannot bypass native authority through a direct
-- synthetic claim, candidate insert or a terminal budget update.
CREATE TRIGGER native_builder_claim_guard BEFORE INSERT ON dispatch_claims
WHEN EXISTS(SELECT 1 FROM attempt_authorizations z WHERE z.attempt_id=NEW.attempt_id AND z.boundary!='synthetic') BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM native_operations n WHERE n.attempt_id=NEW.attempt_id AND n.state='prepared' AND n.policy_digest=NEW.policy_digest AND json_extract(n.binding_json,'$.engine')=NEW.engine_id AND json_extract(n.binding_json,'$.workspace')=NEW.workspace_id AND json_extract(n.binding_json,'$.auth_profile')=NEW.auth_profile AND json_extract(n.binding_json,'$.engine_version')=NEW.engine_version) THEN RAISE(ABORT,'native dispatch requires matching prepared intent') END;
END;
CREATE TRIGGER native_candidate_terminal_guard BEFORE INSERT ON candidates
WHEN EXISTS(SELECT 1 FROM attempt_authorizations z WHERE z.attempt_id=NEW.attempt_id AND z.boundary!='synthetic') BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM native_operations n WHERE n.attempt_id=NEW.attempt_id AND n.state='terminal' AND n.teardown_confirmed=1 AND n.effect_digest=NEW.manifest_digest AND n.usage_complete=1 AND n.quarantined=0) THEN RAISE(ABORT,'native candidate requires matching trusted terminal effect') END;
END;
CREATE TRIGGER native_builder_settlement_guard BEFORE UPDATE OF state ON budget_reservations
WHEN NEW.state='settled' AND NOT (NEW.observed_tokens IS 0 AND EXISTS(SELECT 1 FROM builder_abandonments a WHERE a.attempt_id=NEW.attempt_id) AND NOT EXISTS(SELECT 1 FROM dispatch_claims d WHERE d.attempt_id=NEW.attempt_id)) AND EXISTS(SELECT 1 FROM attempt_authorizations z WHERE z.attempt_id=NEW.attempt_id AND z.boundary!='synthetic') BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM native_operations n WHERE n.attempt_id=NEW.attempt_id AND n.state='terminal' AND n.usage_complete=1 AND n.observed_tokens=NEW.observed_tokens AND n.teardown_confirmed=1 AND n.quarantined=0) THEN RAISE(ABORT,'native settlement requires complete terminal receipt') END;
END;
CREATE TRIGGER native_verification_decision_guard BEFORE INSERT ON acceptance_decisions
WHEN EXISTS(SELECT 1 FROM verification_runs v WHERE v.verification_id=NEW.verification_id AND v.verifier_profile!='synthetic') BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM native_operations n WHERE n.verification_id=NEW.verification_id AND n.state='terminal' AND n.teardown_confirmed=1 AND n.effect_digest IS NOT NULL AND n.usage_complete=1 AND n.quarantined=0) THEN RAISE(ABORT,'native decision requires independent terminal checker') END;
END;
CREATE TRIGGER native_checker_settlement_guard BEFORE UPDATE OF budget_state ON verification_runs
WHEN NEW.budget_state='settled' AND NEW.verifier_profile!='synthetic' AND NOT (NEW.observed_tokens IS 0 AND EXISTS(SELECT 1 FROM verification_abandonments a WHERE a.verification_id=NEW.verification_id) AND NOT EXISTS(SELECT 1 FROM verification_dispatch_claims c WHERE c.verification_id=NEW.verification_id)) BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM native_operations n WHERE n.verification_id=NEW.verification_id AND n.state='terminal' AND n.usage_complete=1 AND n.observed_tokens=NEW.observed_tokens AND n.teardown_confirmed=1 AND n.quarantined=0) THEN RAISE(ABORT,'native checker settlement requires complete terminal receipt') END;
END;

CREATE TRIGGER native_projection_from_receipts BEFORE UPDATE ON native_operations WHEN NEW.state!='claimed' BEGIN
    SELECT CASE WHEN NEW.process_identity IS NOT NULL AND NOT EXISTS(SELECT 1 FROM native_observations o WHERE o.operation_id=NEW.operation_id AND o.kind IN ('running','exited','reconciled_stopped') AND json_extract(o.payload_json,'$.process_identity')=NEW.process_identity) THEN RAISE(ABORT,'native process projection requires observation') END;
    SELECT CASE WHEN NEW.teardown_confirmed=1 AND NOT EXISTS(SELECT 1 FROM native_observations o WHERE o.operation_id=NEW.operation_id AND json_extract(o.payload_json,'$.process_identity')=NEW.process_identity AND ((o.kind='exited' AND json_extract(o.payload_json,'$.teardown_confirmed')=1) OR o.kind='reconciled_stopped')) THEN RAISE(ABORT,'native teardown projection requires receipt') END;
    SELECT CASE WHEN NEW.effect_digest IS NOT NULL AND NOT EXISTS(SELECT 1 FROM native_observations o WHERE o.operation_id=NEW.operation_id AND o.kind='effect' AND json_extract(o.payload_json,'$.effect_digest')=NEW.effect_digest) THEN RAISE(ABORT,'native effect projection requires receipt') END;
    SELECT CASE WHEN NEW.usage_complete=1 AND NOT EXISTS(SELECT 1 FROM native_observations o WHERE o.operation_id=NEW.operation_id AND o.kind='usage' AND json_extract(o.payload_json,'$.terminal')=1 AND json_type(o.payload_json,'$.input_tokens')='integer' AND json_type(o.payload_json,'$.output_tokens')='integer' AND json_extract(o.payload_json,'$.input_tokens')+json_extract(o.payload_json,'$.output_tokens')=NEW.observed_tokens) THEN RAISE(ABORT,'native metering projection requires complete receipt') END;
END;

-- An abandonment is a durable proof that no claim ever existed, distinct
-- from process teardown. Keep the operation visible without implying spawn.
CREATE TRIGGER native_builder_abandoned AFTER INSERT ON builder_abandonments BEGIN
    UPDATE native_operations SET state='abandoned' WHERE attempt_id=NEW.attempt_id AND state='prepared';
END;
CREATE TRIGGER native_checker_abandoned AFTER INSERT ON verification_abandonments BEGIN
    UPDATE native_operations SET state='abandoned' WHERE verification_id=NEW.verification_id AND state='prepared';
END;

CREATE TRIGGER native_candidate_requires_native_checker BEFORE INSERT ON verification_runs
WHEN EXISTS(SELECT 1 FROM candidates c JOIN attempt_authorizations a ON a.attempt_id=c.attempt_id WHERE c.candidate_id=NEW.candidate_id AND a.boundary!='synthetic') BEGIN
    SELECT CASE WHEN NEW.verifier_profile NOT IN ('native-checker-controlled','native-checker-isolated') THEN RAISE(ABORT,'native candidate requires independent native checker') END;
    SELECT CASE WHEN NEW.verifier_profile!='native-checker-isolated' AND EXISTS(SELECT 1 FROM candidates c JOIN attempt_authorizations a ON a.attempt_id=c.attempt_id WHERE c.candidate_id=NEW.candidate_id AND a.boundary='verified_sandbox') THEN RAISE(ABORT,'isolated builder requires isolated checker') END;
END;

-- Independent verification needs the process receipt's preimage, not only a
-- self-reported digest. Rust verifies SHA-256; SQLite pins bytes and metadata.
CREATE TRIGGER native_exit_requires_artifact BEFORE INSERT ON native_observations WHEN NEW.kind='exited' BEGIN
    SELECT CASE WHEN json_type(NEW.payload_json,'$.receipt_bytes')!='integer' OR json_extract(NEW.payload_json,'$.receipt_bytes')<=0 OR json_extract(NEW.payload_json,'$.receipt_bytes')>65536 THEN RAISE(ABORT,'native exit receipt size invalid') END;
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM artifacts a JOIN native_operations n ON n.operation_id=NEW.operation_id
        WHERE a.artifact_digest=json_extract(NEW.payload_json,'$.receipt_digest')
          AND a.byte_count=json_extract(NEW.payload_json,'$.receipt_bytes') AND length(a.content)=a.byte_count
          AND json_valid(CAST(a.content AS TEXT)) AND json_type(CAST(a.content AS TEXT))='object'
          AND json_extract(CAST(a.content AS TEXT),'$.schema_version')=1
          AND json_extract(CAST(a.content AS TEXT),'$.operation')=NEW.operation_id
          AND json_extract(CAST(a.content AS TEXT),'$.request_digest')=n.request_digest
          AND json_extract(CAST(a.content AS TEXT),'$.process_identity')=json_extract(NEW.payload_json,'$.process_identity')
          AND json_extract(CAST(a.content AS TEXT),'$.exit_code') IS json_extract(NEW.payload_json,'$.exit_code')
          AND json_extract(CAST(a.content AS TEXT),'$.termination')=CASE WHEN json_extract(NEW.payload_json,'$.teardown_confirmed')=1 THEN 'Confirmed' ELSE 'Unknown' END
    ) THEN RAISE(ABORT,'native exit requires matching durable process receipt artifact') END;
END;

-- A stopped inventory cannot reconstruct an exit result lost during a crash.
-- Keep observed accounting/effects, but require durable process metadata before
-- terminal promotion can authorize candidate publication or acceptance.
CREATE TRIGGER native_terminal_requires_exit_preimage BEFORE UPDATE ON native_operations WHEN NEW.state='terminal' BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM native_observations o JOIN artifacts a
        ON a.artifact_digest=json_extract(o.payload_json,'$.receipt_digest')
        WHERE o.operation_id=NEW.operation_id AND o.kind='exited'
          AND a.byte_count=json_extract(o.payload_json,'$.receipt_bytes')
          AND json_extract(o.payload_json,'$.process_identity')=NEW.process_identity
    ) THEN RAISE(ABORT,'native terminal requires durable exit receipt preimage') END;
END;
