-- A verification reservation is not execution authority. A durable one-time
-- claim pins the current run revision, builder epoch and current policy. Do not
-- invent claims for legacy invocations that might already have executed.
CREATE TEMP TABLE verification_migration_guard (ok INTEGER NOT NULL CHECK(ok=1));
INSERT INTO verification_migration_guard SELECT CASE WHEN EXISTS(
    SELECT 1 FROM verification_runs WHERE state IN ('running','outcome_unknown')
) THEN 0 ELSE 1 END;
DROP TABLE verification_migration_guard;

CREATE TABLE verification_dispatch_claims (
    verification_id TEXT PRIMARY KEY REFERENCES verification_runs(verification_id),
    run_revision INTEGER NOT NULL CHECK(run_revision>=0),
    fence INTEGER NOT NULL CHECK(fence>0),
    principal TEXT NOT NULL CHECK(length(trim(principal))>0),
    policy_digest TEXT NOT NULL REFERENCES policies(policy_digest)
) STRICT;

-- An explicitly authorized abandonment proves that no dispatch claim exists.
-- This is only a pre-dispatch cancellation, not a resolution of unknown effects.
CREATE TABLE verification_abandonments (
    verification_id TEXT PRIMARY KEY REFERENCES verification_runs(verification_id),
    run_revision INTEGER NOT NULL CHECK(run_revision>=0),
    fence INTEGER NOT NULL CHECK(fence>0),
    principal TEXT NOT NULL CHECK(length(trim(principal))>0),
    policy_digest TEXT NOT NULL REFERENCES policies(policy_digest),
    reason TEXT NOT NULL CHECK(length(trim(reason))>0 AND length(reason)<=2048)
) STRICT;

CREATE TRIGGER verification_dispatch_claim_valid BEFORE INSERT ON verification_dispatch_claims BEGIN
    SELECT CASE WHEN NOT EXISTS (
        SELECT 1 FROM verification_runs v JOIN runs r ON r.run_id=v.run_id
        JOIN project_policy_heads h ON h.project_id=r.project_id
        JOIN policies p ON p.policy_digest=h.policy_digest
        WHERE v.verification_id=NEW.verification_id AND v.state='running'
          AND v.budget_state='held' AND v.verifier_profile='synthetic'
          AND r.state='awaiting_verification' AND r.current_candidate_id=v.candidate_id
          AND r.revision=NEW.run_revision AND r.fence=NEW.fence
          AND h.policy_digest=NEW.policy_digest AND v.policy_digest=NEW.policy_digest
          AND json_extract(p.document_json,'$.owner')=NEW.principal
          AND json_type(p.document_json,'$.require_sandbox')='false'
          AND NOT EXISTS(SELECT 1 FROM verification_abandonments a WHERE a.verification_id=v.verification_id)
    ) THEN RAISE(ABORT,'verification claim requires current authority and held reservation') END;
END;
CREATE TRIGGER verification_abandonment_valid BEFORE INSERT ON verification_abandonments BEGIN
    SELECT CASE WHEN NOT EXISTS (
        SELECT 1 FROM verification_runs v JOIN runs r ON r.run_id=v.run_id
        JOIN project_policy_heads h ON h.project_id=r.project_id
        JOIN policies p ON p.policy_digest=h.policy_digest
        WHERE v.verification_id=NEW.verification_id AND v.state='running'
          AND v.budget_state='held' AND r.state='awaiting_verification'
          AND r.current_candidate_id=v.candidate_id AND r.revision=NEW.run_revision
          AND r.fence=NEW.fence AND h.policy_digest=NEW.policy_digest
          AND json_extract(p.document_json,'$.owner')=NEW.principal
          AND NOT EXISTS(SELECT 1 FROM verification_dispatch_claims c WHERE c.verification_id=v.verification_id)
    ) THEN RAISE(ABORT,'only current unclaimed verification may be abandoned') END;
END;
CREATE TRIGGER verification_claim_no_update BEFORE UPDATE ON verification_dispatch_claims BEGIN SELECT RAISE(ABORT,'immutable verification claim'); END;
CREATE TRIGGER verification_claim_no_delete BEFORE DELETE ON verification_dispatch_claims BEGIN SELECT RAISE(ABORT,'verification claim may not be replayed'); END;
CREATE TRIGGER verification_abandonment_no_update BEFORE UPDATE ON verification_abandonments BEGIN SELECT RAISE(ABORT,'immutable verification abandonment'); END;
CREATE TRIGGER verification_abandonment_no_delete BEFORE DELETE ON verification_abandonments BEGIN SELECT RAISE(ABORT,'immutable verification abandonment'); END;

-- Claim remains useful for recording outcomes after policy rotation; the existing
-- final-decision policy guard still prevents acceptance under a revoked policy.
CREATE VIEW active_verification_claims AS
    SELECT c.verification_id FROM verification_dispatch_claims c
    JOIN verification_runs v ON v.verification_id=c.verification_id
    JOIN runs r ON r.run_id=v.run_id
    WHERE v.state='running' AND v.budget_state='held'
      AND r.state='awaiting_verification' AND r.current_candidate_id=v.candidate_id
      AND r.revision=c.run_revision AND r.fence=c.fence;
CREATE TRIGGER observation_requires_verification_claim BEFORE INSERT ON verification_observations BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM active_verification_claims WHERE verification_id=NEW.verification_id) THEN RAISE(ABORT,'observation requires current verification claim') END;
END;
CREATE TRIGGER invocation_requires_verification_claim BEFORE INSERT ON invocations BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM active_verification_claims WHERE verification_id=NEW.verification_id) THEN RAISE(ABORT,'invocation requires current verification claim') END;
END;
CREATE TRIGGER decision_requires_verification_claim BEFORE INSERT ON acceptance_decisions BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM active_verification_claims WHERE verification_id=NEW.verification_id) THEN RAISE(ABORT,'decision requires current verification claim') END;
END;
-- A running verification owns this run revision until its terminal transaction.
-- Otherwise a same-state CAS update can invalidate a live claim.
CREATE TRIGGER verification_prevents_revision_drift BEFORE UPDATE ON runs
WHEN EXISTS(SELECT 1 FROM verification_runs WHERE run_id=OLD.run_id AND state='running')
BEGIN SELECT RAISE(ABORT,'finish current verification before changing run revision'); END;
CREATE TRIGGER verification_finish_requires_claim BEFORE UPDATE OF state ON verification_runs WHEN OLD.state='running' AND NEW.state!='running' BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM active_verification_claims WHERE verification_id=OLD.verification_id)
        AND NOT (NEW.state='inconclusive' AND NEW.observed_tokens IS 0 AND NEW.budget_state='settled'
            AND EXISTS(SELECT 1 FROM verification_abandonments a JOIN runs r ON r.run_id=OLD.run_id
                WHERE a.verification_id=OLD.verification_id AND r.revision=a.run_revision AND r.fence=a.fence
                AND r.state='awaiting_verification' AND r.current_candidate_id=OLD.candidate_id))
        THEN RAISE(ABORT,'verification finish requires claim or authorized zero-effect abandonment') END;
END;

-- Session accounting identities are durable; rebinding across execution owners
-- needs a future continuation grant. Until then fail closed instead of inferring
-- authority from a matching vendor session ID. Same-owner resume after reopen works.
CREATE TRIGGER usage_owner_transfer_disabled BEFORE UPDATE OF owner_attempt_id ON usage_sessions
WHEN NEW.owner_attempt_id!=OLD.owner_attempt_id BEGIN
    SELECT RAISE(ABORT,'session transfer requires continuation authority');
END;
