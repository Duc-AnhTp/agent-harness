-- Durable usage arithmetic is an invariant of storage, not only of one Rust
-- adapter. Run this migration in the same transaction as its history record.
-- Refuse inconsistent historical counters; never silently rewrite billed data.
CREATE TEMP TABLE accounting_migration_guard (ok INTEGER NOT NULL CHECK(ok=1));
CREATE TEMP VIEW accounting_history AS
SELECT u.*, s.mode,
    MAX(u.input_total) OVER (
        PARTITION BY u.engine_id,u.auth_profile,u.project_id,u.session_id,u.epoch
        ORDER BY u.rowid ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING
    ) AS previous_input,
    MAX(u.output_total) OVER (
        PARTITION BY u.engine_id,u.auth_profile,u.project_id,u.session_id,u.epoch
        ORDER BY u.rowid ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING
    ) AS previous_output
FROM usage_events u JOIN usage_sessions s USING(engine_id,auth_profile,project_id,session_id,epoch);
INSERT INTO accounting_migration_guard
SELECT CASE WHEN EXISTS (
    SELECT 1 FROM accounting_history WHERE
        (mode='delta' AND (input_delta IS NOT input_total OR output_delta IS NOT output_total)) OR
        (mode='cumulative' AND (
            input_delta IS NOT (input_total-COALESCE(previous_input,0)) OR
            output_delta IS NOT (output_total-COALESCE(previous_output,0)))) OR
        COALESCE(input_delta,0)>9223372036854775807-COALESCE(output_delta,0)
) THEN 0 ELSE 1 END;
INSERT INTO accounting_migration_guard
SELECT CASE WHEN EXISTS (
    SELECT 1 FROM usage_sessions s WHERE
        (mode='delta' AND (input_baseline IS NOT 0 OR output_baseline IS NOT 0)) OR
        (mode='cumulative' AND (
            input_baseline IS NOT COALESCE((SELECT MAX(input_total) FROM usage_events u
                WHERE u.engine_id=s.engine_id AND u.auth_profile=s.auth_profile
                  AND u.project_id=s.project_id AND u.session_id=s.session_id AND u.epoch=s.epoch),0) OR
            output_baseline IS NOT COALESCE((SELECT MAX(output_total) FROM usage_events u
                WHERE u.engine_id=s.engine_id AND u.auth_profile=s.auth_profile
                  AND u.project_id=s.project_id AND u.session_id=s.session_id AND u.epoch=s.epoch),0)))
) THEN 0 ELSE 1 END;
-- SUM fails closed on integer overflow. The observed lower bound must include
-- every persisted delta before new writes are admitted.
INSERT INTO accounting_migration_guard
SELECT CASE WHEN EXISTS (
    SELECT 1 FROM attempt_usage_totals t JOIN budget_reservations b USING(attempt_id)
    WHERE typeof(t.known_tokens)!='integer' OR COALESCE(b.observed_tokens,0)<t.known_tokens
) THEN 0 ELSE 1 END;
-- Individually valid attempts may still overflow a run's combined charge.
-- Evaluate every aggregate now, rather than migrate an unreadable ledger.
INSERT INTO accounting_migration_guard
SELECT CASE WHEN EXISTS(SELECT 1 FROM run_charged_tokens WHERE typeof(charged)!='integer')
    THEN 0 ELSE 1 END;
DROP VIEW accounting_history;
DROP TABLE accounting_migration_guard;

CREATE INDEX usage_input_high_water ON usage_events(engine_id,auth_profile,project_id,session_id,epoch,input_total);
CREATE INDEX usage_output_high_water ON usage_events(engine_id,auth_profile,project_id,session_id,epoch,output_total);

CREATE TRIGGER usage_fresh_baseline BEFORE INSERT ON usage_sessions BEGIN
    SELECT CASE WHEN NEW.epoch!=0 OR NEW.input_baseline IS NOT 0 OR NEW.output_baseline IS NOT 0
        THEN RAISE(ABORT,'new usage session requires fresh zero baseline') END;
END;
CREATE TRIGGER usage_session_continuation_guard BEFORE UPDATE OF owner_attempt_id ON usage_sessions
WHEN NEW.owner_attempt_id!=OLD.owner_attempt_id BEGIN
    SELECT RAISE(ABORT,'session transfer requires explicit continuation authority');
END;
CREATE TRIGGER usage_baseline_from_events BEFORE UPDATE OF input_baseline,output_baseline ON usage_sessions
WHEN NEW.input_baseline IS NOT OLD.input_baseline OR NEW.output_baseline IS NOT OLD.output_baseline BEGIN
    SELECT CASE WHEN NEW.mode!='cumulative' OR
        NEW.input_baseline IS NOT COALESCE((SELECT MAX(input_total) FROM usage_events u
            WHERE u.engine_id=OLD.engine_id AND u.auth_profile=OLD.auth_profile
              AND u.project_id=OLD.project_id AND u.session_id=OLD.session_id AND u.epoch=OLD.epoch),OLD.input_baseline) OR
        NEW.output_baseline IS NOT COALESCE((SELECT MAX(output_total) FROM usage_events u
            WHERE u.engine_id=OLD.engine_id AND u.auth_profile=OLD.auth_profile
              AND u.project_id=OLD.project_id AND u.session_id=OLD.session_id AND u.epoch=OLD.epoch),OLD.output_baseline)
        THEN RAISE(ABORT,'baseline must follow durable usage events') END;
END;

CREATE TRIGGER usage_arithmetic BEFORE INSERT ON usage_events BEGIN
    SELECT CASE WHEN NOT EXISTS (
        SELECT 1 FROM usage_sessions s WHERE s.engine_id=NEW.engine_id
          AND s.auth_profile=NEW.auth_profile AND s.project_id=NEW.project_id
          AND s.session_id=NEW.session_id AND s.epoch=NEW.epoch AND (
            (s.mode='delta' AND NEW.input_delta IS NEW.input_total AND NEW.output_delta IS NEW.output_total) OR
            (s.mode='cumulative'
              AND (NEW.input_total IS NULL OR (s.input_baseline IS NOT NULL AND NEW.input_total>=s.input_baseline))
              AND (NEW.output_total IS NULL OR (s.output_baseline IS NOT NULL AND NEW.output_total>=s.output_baseline))
              AND NEW.input_delta IS (NEW.input_total-s.input_baseline)
              AND NEW.output_delta IS (NEW.output_total-s.output_baseline))
          )
    ) THEN RAISE(ABORT,'usage total/delta/baseline mismatch') END;
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM budget_reservations WHERE attempt_id=NEW.attempt_id AND state='held')
        THEN RAISE(ABORT,'usage requires held reservation') END;
    SELECT CASE WHEN COALESCE(NEW.input_delta,0)>9223372036854775807-COALESCE(NEW.output_delta,0)
        THEN RAISE(ABORT,'usage event token counter overflow') END;
    SELECT CASE WHEN COALESCE(NEW.input_delta,0)+COALESCE(NEW.output_delta,0)>
        9223372036854775807-COALESCE((SELECT known_tokens FROM attempt_usage_totals WHERE attempt_id=NEW.attempt_id),0)
        THEN RAISE(ABORT,'usage attempt token counter overflow') END;
    SELECT CASE WHEN EXISTS (
        SELECT 1 FROM budget_reservations b JOIN run_charged_tokens r USING(run_id)
        WHERE b.attempt_id=NEW.attempt_id AND
          MAX(b.reserved_tokens,COALESCE((SELECT known_tokens FROM attempt_usage_totals WHERE attempt_id=NEW.attempt_id),0)
            +COALESCE(NEW.input_delta,0)+COALESCE(NEW.output_delta,0))>
          9223372036854775807-(r.charged-MAX(b.reserved_tokens,COALESCE(b.observed_tokens,0)))
    ) THEN RAISE(ABORT,'usage run token counter overflow') END;
END;

-- Make a standalone event insert atomic with its counter and budget projection.
-- Existing adapter updates to these exact values remain harmless and compatible.
CREATE TRIGGER usage_apply_projections AFTER INSERT ON usage_events BEGIN
    UPDATE usage_sessions SET
        input_baseline=COALESCE(NEW.input_total,input_baseline),
        output_baseline=COALESCE(NEW.output_total,output_baseline)
    WHERE engine_id=NEW.engine_id AND auth_profile=NEW.auth_profile AND project_id=NEW.project_id
      AND session_id=NEW.session_id AND epoch=NEW.epoch AND mode='cumulative';
    UPDATE budget_reservations
    SET observed_tokens=(SELECT known_tokens FROM attempt_usage_totals WHERE attempt_id=NEW.attempt_id)
    WHERE attempt_id=NEW.attempt_id AND state='held';
END;
CREATE TRIGGER budget_ledger_lower_bound BEFORE UPDATE OF observed_tokens ON budget_reservations
WHEN EXISTS(SELECT 1 FROM usage_events WHERE attempt_id=NEW.attempt_id) BEGIN
    SELECT CASE WHEN NEW.observed_tokens IS NULL OR
        NEW.observed_tokens<(SELECT known_tokens FROM attempt_usage_totals WHERE attempt_id=NEW.attempt_id)
        THEN RAISE(ABORT,'budget cannot omit durable usage') END;
END;
