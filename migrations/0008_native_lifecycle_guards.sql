-- IR-01 / IR-03: workflow revision/fence must not outrun an unresolved native
-- operation. A terminal process receipt is not inferred from a DB fence.
-- Forward migration only: retain historical operations/claims, including any
-- already stranded by earlier versions. Those runs remain blocked for review.
CREATE TRIGGER native_run_lifecycle_guard BEFORE UPDATE ON runs
WHEN EXISTS(SELECT 1 FROM native_operations n WHERE n.run_id=OLD.run_id AND n.state NOT IN ('terminal','abandoned'))
BEGIN SELECT RAISE(ABORT,'close unresolved native operation before changing run authority'); END;

CREATE TRIGGER native_attempt_lifecycle_guard BEFORE UPDATE OF state ON attempts
WHEN NEW.state IS NOT OLD.state AND EXISTS(SELECT 1 FROM native_operations n WHERE n.attempt_id=OLD.attempt_id AND n.state NOT IN ('terminal','abandoned'))
BEGIN SELECT RAISE(ABORT,'close native builder before changing attempt state'); END;

CREATE TRIGGER native_qa_lifecycle_guard BEFORE UPDATE OF state ON verification_runs
WHEN NEW.state IS NOT OLD.state AND EXISTS(SELECT 1 FROM native_operations n WHERE n.verification_id=OLD.verification_id AND n.state NOT IN ('terminal','abandoned'))
BEGIN SELECT RAISE(ABORT,'close native checker before changing verification state'); END;

CREATE TRIGGER native_step_lifecycle_guard BEFORE UPDATE OF state ON step_executions
WHEN NEW.state IS NOT OLD.state AND EXISTS(SELECT 1 FROM native_operations n WHERE n.run_id=OLD.run_id AND n.state NOT IN ('terminal','abandoned'))
BEGIN SELECT RAISE(ABORT,'close unresolved native operation before changing step state'); END;

CREATE TRIGGER native_builder_reservation_lifecycle_guard BEFORE UPDATE OF state ON budget_reservations
WHEN NEW.state IS NOT OLD.state AND EXISTS(SELECT 1 FROM native_operations n WHERE n.attempt_id=OLD.attempt_id AND n.state NOT IN ('terminal','abandoned'))
BEGIN SELECT RAISE(ABORT,'preserve unresolved native builder reservation'); END;

CREATE TRIGGER native_qa_reservation_lifecycle_guard BEFORE UPDATE OF budget_state ON verification_runs
WHEN NEW.budget_state IS NOT OLD.budget_state AND EXISTS(SELECT 1 FROM native_operations n WHERE n.verification_id=OLD.verification_id AND n.state NOT IN ('terminal','abandoned'))
BEGIN SELECT RAISE(ABORT,'preserve unresolved native checker reservation'); END;

-- Defense in depth: even a previously inconsistent run must not acquire
-- another attempt or verification. Scope is a run, not a global workspace lock.
CREATE TRIGGER native_attempt_admission_guard BEFORE INSERT ON attempts
WHEN EXISTS(SELECT 1 FROM native_operations n WHERE n.run_id=NEW.run_id AND n.state NOT IN ('terminal','abandoned'))
BEGIN SELECT RAISE(ABORT,'unresolved native operation blocks replacement attempt'); END;

CREATE TRIGGER native_qa_admission_guard BEFORE INSERT ON verification_runs
WHEN EXISTS(SELECT 1 FROM native_operations n WHERE n.run_id=NEW.run_id AND n.state NOT IN ('terminal','abandoned'))
BEGIN SELECT RAISE(ABORT,'unresolved native operation blocks replacement verification'); END;

CREATE TRIGGER native_intent_admission_guard BEFORE INSERT ON native_operations
WHEN EXISTS(SELECT 1 FROM native_operations n WHERE n.run_id=NEW.run_id AND n.state NOT IN ('terminal','abandoned'))
BEGIN SELECT RAISE(ABORT,'unresolved native operation blocks another intent'); END;

-- Existing V7 histories may already contain a replacement owner or intent.
-- Admission must also guard claim insertion, not only creation of new owners.
CREATE TRIGGER native_builder_replacement_claim_guard BEFORE INSERT ON dispatch_claims
WHEN EXISTS(SELECT 1 FROM attempts a JOIN native_operations n ON n.run_id=a.run_id
    WHERE a.attempt_id=NEW.attempt_id AND n.state NOT IN ('terminal','abandoned') AND n.attempt_id IS NOT NEW.attempt_id)
BEGIN SELECT RAISE(ABORT,'unresolved native operation blocks replacement builder claim'); END;

CREATE TRIGGER native_qa_replacement_claim_guard BEFORE INSERT ON verification_dispatch_claims
WHEN EXISTS(SELECT 1 FROM verification_runs v JOIN native_operations n ON n.run_id=v.run_id
    WHERE v.verification_id=NEW.verification_id AND n.state NOT IN ('terminal','abandoned') AND n.verification_id IS NOT NEW.verification_id)
BEGIN SELECT RAISE(ABORT,'unresolved native operation blocks replacement checker claim'); END;

-- Abandonment is allowed only through a durable current-owner receipt proving
-- the original intent never had a claim. Historical policy_digest is immutable.
-- The same proof is mandatory even when the policy has not rotated.
DROP TRIGGER native_state_monotonic;
CREATE TRIGGER native_state_monotonic BEFORE UPDATE ON native_operations BEGIN
    SELECT CASE WHEN OLD.state IN ('terminal','abandoned') THEN RAISE(ABORT,'terminal native operation is immutable') END;
    SELECT CASE WHEN OLD.state='prepared' AND NEW.state NOT IN ('claimed','abandoned') THEN RAISE(ABORT,'claim before observation') END;
    SELECT CASE WHEN OLD.state!='prepared' AND NEW.state IN ('prepared','claimed','abandoned') THEN RAISE(ABORT,'native claim cannot replay or abandon') END;
    SELECT CASE WHEN NEW.state='claimed' AND NOT (
        (NEW.role='builder' AND EXISTS(SELECT 1 FROM dispatch_claims d WHERE d.attempt_id=NEW.attempt_id AND d.policy_digest=NEW.policy_digest
            AND d.engine_id=json_extract(NEW.binding_json,'$.engine') AND d.auth_profile=json_extract(NEW.binding_json,'$.auth_profile') AND d.workspace_id=json_extract(NEW.binding_json,'$.workspace') AND d.engine_version=json_extract(NEW.binding_json,'$.engine_version')))
        OR (NEW.role='verification' AND EXISTS(SELECT 1 FROM verification_dispatch_claims d WHERE d.verification_id=NEW.verification_id AND d.policy_digest=NEW.policy_digest AND d.principal=NEW.principal AND d.run_revision=NEW.revision AND d.fence=NEW.fence))
    ) THEN RAISE(ABORT,'native claimed state requires matching durable claim') END;
    SELECT CASE WHEN NEW.teardown_confirmed<OLD.teardown_confirmed OR NEW.usage_complete<OLD.usage_complete OR (OLD.effect_digest IS NOT NULL AND NEW.effect_digest IS NOT OLD.effect_digest) OR (OLD.process_identity IS NOT NULL AND NEW.process_identity IS NOT OLD.process_identity) THEN RAISE(ABORT,'native proof cannot regress or change identity') END;
    SELECT CASE WHEN NEW.state='terminal' AND (NEW.teardown_confirmed!=1 OR NEW.effect_digest IS NULL OR NEW.usage_complete!=1 OR NEW.observed_tokens IS NULL OR NEW.quarantined!=0) THEN RAISE(ABORT,'native terminal requires independent process effect and usage proofs') END;
    SELECT CASE WHEN NEW.state='abandoned' AND NOT (
        OLD.state='prepared' AND NEW.process_identity IS NULL AND NEW.teardown_confirmed=0 AND NEW.effect_digest IS NULL AND NEW.usage_complete=0 AND NEW.observed_tokens IS NULL AND NEW.quarantined=0
        AND NOT EXISTS(SELECT 1 FROM native_observations o WHERE o.operation_id=OLD.operation_id)
        AND EXISTS(SELECT 1 FROM runs r JOIN project_policy_heads h ON h.project_id=r.project_id JOIN policies p ON p.policy_digest=h.policy_digest
            WHERE r.run_id=OLD.run_id AND r.revision=OLD.revision AND r.fence=OLD.fence AND (
                (OLD.role='builder' AND NOT EXISTS(SELECT 1 FROM dispatch_claims d WHERE d.attempt_id=OLD.attempt_id)
                 AND EXISTS(SELECT 1 FROM builder_abandonments a WHERE a.attempt_id=OLD.attempt_id AND a.run_revision=r.revision AND a.fence=r.fence AND a.policy_digest=h.policy_digest AND a.principal=json_extract(p.document_json,'$.owner')))
                OR (OLD.role='verification' AND NOT EXISTS(SELECT 1 FROM verification_dispatch_claims d WHERE d.verification_id=OLD.verification_id)
                 AND EXISTS(SELECT 1 FROM verification_abandonments a WHERE a.verification_id=OLD.verification_id AND a.run_revision=r.revision AND a.fence=r.fence AND a.policy_digest=h.policy_digest AND a.principal=json_extract(p.document_json,'$.owner')))
            ))
    ) THEN RAISE(ABORT,'native abandonment requires current owner and durable no-claim proof') END;
    SELECT CASE WHEN NEW.state!='abandoned' AND NOT EXISTS(SELECT 1 FROM runs r JOIN project_policy_heads h ON h.project_id=r.project_id WHERE r.run_id=NEW.run_id AND r.revision=NEW.revision AND r.fence=NEW.fence AND h.policy_digest=NEW.policy_digest) THEN RAISE(ABORT,'stale native owner') END;
END;

-- No observation may be appended to an abandoned (never dispatched) operation.
CREATE TRIGGER native_abandoned_no_observation BEFORE INSERT ON native_observations
WHEN EXISTS(SELECT 1 FROM native_operations n WHERE n.operation_id=NEW.operation_id AND n.state='abandoned')
BEGIN SELECT RAISE(ABORT,'abandoned native operation has no execution observations'); END;
