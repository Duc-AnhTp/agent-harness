-- Recovery before a builder dispatch is a separate, explicit operation.
-- A missing claim proves no execution was authorized by this store, not that
-- an arbitrary OS process stopped. Never use this path for a claimed attempt.
CREATE TABLE builder_abandonments (
    attempt_id TEXT PRIMARY KEY REFERENCES attempts(attempt_id),
    run_revision INTEGER NOT NULL CHECK(run_revision>=0),
    fence INTEGER NOT NULL CHECK(fence>0),
    principal TEXT NOT NULL CHECK(length(trim(principal))>0),
    policy_digest TEXT NOT NULL REFERENCES policies(policy_digest),
    reason TEXT NOT NULL CHECK(length(trim(reason))>0 AND length(reason)<=2048)
) STRICT;
CREATE TRIGGER builder_abandonment_valid BEFORE INSERT ON builder_abandonments BEGIN
    SELECT CASE WHEN NOT EXISTS (
        SELECT 1 FROM attempts a JOIN runs r ON r.run_id=a.run_id
        JOIN attempt_authorizations g ON g.attempt_id=a.attempt_id
        JOIN budget_reservations b ON b.attempt_id=a.attempt_id
        JOIN project_policy_heads h ON h.project_id=r.project_id
        JOIN policies p ON p.policy_digest=h.policy_digest
        WHERE a.attempt_id=NEW.attempt_id AND a.state='running'
          AND r.state='running' AND r.revision=NEW.run_revision
          AND a.fence=NEW.fence AND r.fence=NEW.fence
          AND b.state='held' AND COALESCE(b.observed_tokens,0)=0
          AND h.policy_digest=NEW.policy_digest
          AND json_extract(p.document_json,'$.owner')=NEW.principal
          AND NOT EXISTS(SELECT 1 FROM dispatch_claims d WHERE d.attempt_id=a.attempt_id)
          AND NOT EXISTS(SELECT 1 FROM usage_events u WHERE u.attempt_id=a.attempt_id)
    ) THEN RAISE(ABORT,'only current unclaimed builder may be abandoned') END;
END;
CREATE TRIGGER builder_abandonment_no_update BEFORE UPDATE ON builder_abandonments BEGIN SELECT RAISE(ABORT,'immutable builder abandonment'); END;
CREATE TRIGGER builder_abandonment_no_delete BEFORE DELETE ON builder_abandonments BEGIN SELECT RAISE(ABORT,'immutable builder abandonment'); END;
CREATE TRIGGER abandoned_builder_no_claim BEFORE INSERT ON dispatch_claims WHEN EXISTS(SELECT 1 FROM builder_abandonments WHERE attempt_id=NEW.attempt_id) BEGIN SELECT RAISE(ABORT,'abandoned builder may not dispatch'); END;
CREATE TRIGGER abandoned_builder_outcome BEFORE UPDATE ON attempts
WHEN EXISTS(SELECT 1 FROM builder_abandonments WHERE attempt_id=OLD.attempt_id) AND OLD.state='running'
BEGIN
    SELECT CASE WHEN NEW.state!='failed' OR NEW.failure_cause IS NOT 'infrastructure' OR NEW.effect_certainty IS NOT 'no_effect' THEN RAISE(ABORT,'abandonment requires recorded no-effect failure') END;
END;
CREATE TRIGGER abandoned_builder_budget BEFORE UPDATE ON budget_reservations
WHEN EXISTS(SELECT 1 FROM builder_abandonments WHERE attempt_id=OLD.attempt_id)
BEGIN
    SELECT CASE WHEN NEW.state!='settled' OR NEW.observed_tokens IS NOT 0 THEN RAISE(ABORT,'unclaimed abandonment must settle zero') END;
END;

-- A terminal workflow outcome is immutable. A later manual synthetic usage
-- attestation belongs to a separate, append-only accounting record. This is
-- NOT a billing receipt from a native engine and grants no execution authority.
CREATE TABLE synthetic_usage_settlements (
    run_id TEXT NOT NULL REFERENCES runs(run_id),
    attempt_id TEXT UNIQUE REFERENCES attempts(attempt_id),
    verification_id TEXT UNIQUE REFERENCES verification_runs(verification_id),
    run_revision INTEGER NOT NULL CHECK(run_revision>=0),
    fence INTEGER NOT NULL CHECK(fence>0),
    principal TEXT NOT NULL CHECK(length(trim(principal))>0),
    policy_digest TEXT NOT NULL REFERENCES policies(policy_digest),
    final_tokens INTEGER NOT NULL CHECK(final_tokens>=0),
    reason TEXT NOT NULL CHECK(length(trim(reason))>0 AND length(reason)<=2048),
    source TEXT NOT NULL DEFAULT 'synthetic_owner_attestation' CHECK(source='synthetic_owner_attestation'),
    CHECK((attempt_id IS NOT NULL) != (verification_id IS NOT NULL))
) STRICT;
CREATE TRIGGER synthetic_settlement_valid BEFORE INSERT ON synthetic_usage_settlements BEGIN
    SELECT CASE WHEN NOT EXISTS (
        SELECT 1 FROM runs r JOIN project_policy_heads h ON h.project_id=r.project_id
        JOIN policies p ON p.policy_digest=h.policy_digest
        WHERE r.run_id=NEW.run_id AND r.revision=NEW.run_revision AND r.fence=NEW.fence
          AND r.state NOT IN ('running','outcome_unknown')
          AND h.policy_digest=NEW.policy_digest AND json_extract(p.document_json,'$.owner')=NEW.principal
          AND NOT EXISTS(SELECT 1 FROM attempts a WHERE a.run_id=r.run_id AND a.state IN ('running','outcome_unknown'))
          AND NOT EXISTS(SELECT 1 FROM verification_runs v WHERE v.run_id=r.run_id AND v.state IN ('running','outcome_unknown'))
          AND NOT EXISTS(SELECT 1 FROM operations o WHERE o.run_id=r.run_id AND o.state IN ('dispatched','outcome_unknown'))
    ) THEN RAISE(ABORT,'settlement requires current owner and quiescent run') END;
    SELECT CASE WHEN NEW.attempt_id IS NOT NULL AND NOT EXISTS (
        SELECT 1 FROM attempts a JOIN budget_reservations b ON b.attempt_id=a.attempt_id
        JOIN attempt_authorizations g ON g.attempt_id=a.attempt_id
        JOIN dispatch_claims d ON d.attempt_id=a.attempt_id
        WHERE a.attempt_id=NEW.attempt_id AND a.run_id=NEW.run_id
          AND a.state IN ('succeeded','failed','cancelled') AND g.boundary='synthetic'
          AND b.state='unknown' AND NEW.final_tokens>=COALESCE(b.observed_tokens,0)
          AND NEW.final_tokens>=COALESCE((SELECT known_tokens FROM attempt_usage_totals WHERE attempt_id=a.attempt_id),0)
    ) THEN RAISE(ABORT,'settlement requires terminal synthetic builder and non-regressing usage') END;
    SELECT CASE WHEN NEW.verification_id IS NOT NULL AND NOT EXISTS (
        SELECT 1 FROM verification_runs v JOIN verification_dispatch_claims c ON c.verification_id=v.verification_id
        WHERE v.verification_id=NEW.verification_id AND v.run_id=NEW.run_id
          AND v.state IN ('accepted','rejected','inconclusive') AND v.verifier_profile='synthetic'
          AND v.budget_state='unknown' AND NEW.final_tokens>=COALESCE(v.observed_tokens,0)
    ) THEN RAISE(ABORT,'settlement requires terminal synthetic verification and non-regressing usage') END;
    -- The ledger uses exact signed SQLite integers. Do not acknowledge a
    -- correction whose aggregate cannot be represented/read after commit.
    SELECT CASE WHEN NEW.final_tokens > 9223372036854775807 - (
        (SELECT charged FROM run_charged_tokens WHERE run_id=NEW.run_id) -
        CASE WHEN NEW.attempt_id IS NOT NULL THEN
            (SELECT MAX(reserved_tokens,COALESCE(observed_tokens,0)) FROM budget_reservations WHERE attempt_id=NEW.attempt_id)
        ELSE
            (SELECT MAX(reserved_tokens,COALESCE(observed_tokens,0)) FROM verification_runs WHERE verification_id=NEW.verification_id)
        END
    ) THEN RAISE(ABORT,'settlement would overflow aggregate token counter') END;
END;
CREATE TRIGGER synthetic_settlement_no_update BEFORE UPDATE ON synthetic_usage_settlements BEGIN SELECT RAISE(ABORT,'immutable settlement receipt'); END;
CREATE TRIGGER synthetic_settlement_no_delete BEFORE DELETE ON synthetic_usage_settlements BEGIN SELECT RAISE(ABORT,'immutable settlement receipt'); END;
CREATE TRIGGER reconciled_builder_budget_no_update BEFORE UPDATE ON budget_reservations
WHEN EXISTS(SELECT 1 FROM synthetic_usage_settlements WHERE attempt_id=OLD.attempt_id)
BEGIN SELECT RAISE(ABORT,'settled historical budget cannot change'); END;

-- Charge the original immutable reservation or the separately attested final
-- total, never both. Over-budget actuals remain visible instead of truncating.
-- Run-ID indexes avoid scanning unrelated reservations when reading run totals.
CREATE INDEX budget_reservations_by_run ON budget_reservations(run_id);
CREATE INDEX verification_runs_by_run ON verification_runs(run_id);
DROP VIEW run_charged_tokens;
-- Correlate each branch with the selected run. A global GROUP BY forces a
-- scan even for one run on SQLite 3.46. SUM keeps integer-overflow detection.
CREATE VIEW run_charged_tokens AS
SELECT r.run_id, COALESCE((SELECT SUM(charged) FROM (
    SELECT COALESCE(s.final_tokens, CASE WHEN b.state='settled' THEN b.observed_tokens ELSE MAX(b.reserved_tokens,COALESCE(b.observed_tokens,0)) END) AS charged
    FROM budget_reservations b LEFT JOIN synthetic_usage_settlements s ON s.attempt_id=b.attempt_id
    WHERE b.run_id=r.run_id
    UNION ALL
    SELECT COALESCE(s.final_tokens, CASE WHEN v.budget_state='settled' THEN v.observed_tokens ELSE MAX(v.reserved_tokens,COALESCE(v.observed_tokens,0)) END)
    FROM verification_runs v LEFT JOIN synthetic_usage_settlements s ON s.verification_id=v.verification_id
    WHERE v.run_id=r.run_id
)),0) AS charged FROM runs r;
