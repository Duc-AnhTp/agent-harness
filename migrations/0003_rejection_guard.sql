-- A product rejection is a final decision, not an infrastructure failure.
-- New decisions must have a complete set of observations and at least one
-- genuine mismatch. Historical records are preserved; the migration does not
-- retroactively certify them. Rust uses canonical tagged ResultRecord JSON.
CREATE TRIGGER rejection_requires_complete_mismatch
BEFORE INSERT ON acceptance_decisions WHEN NEW.outcome='rejected' BEGIN
    SELECT CASE WHEN NOT EXISTS (
        SELECT 1 FROM evidence e JOIN invocations i ON i.invocation_id=e.invocation_id
        WHERE e.candidate_id=NEW.candidate_id AND e.contract_digest=NEW.contract_digest
          AND i.verification_id=NEW.verification_id AND e.result='failed'
          AND EXISTS(SELECT 1 FROM json_each(NEW.evidence_ids_json) j WHERE j.value=e.evidence_id)
    ) THEN RAISE(ABORT,'rejection requires failed evidence') END;
    SELECT CASE WHEN EXISTS (
        SELECT 1 FROM requirements q WHERE q.contract_digest=NEW.contract_digest
          AND NOT EXISTS (
              SELECT 1 FROM evidence e JOIN invocations i ON i.invocation_id=e.invocation_id
              WHERE e.candidate_id=NEW.candidate_id AND e.contract_digest=q.contract_digest
                AND e.criterion_id=q.criterion_id AND i.verification_id=NEW.verification_id
                AND EXISTS(SELECT 1 FROM json_each(NEW.evidence_ids_json) j WHERE j.value=e.evidence_id)
                AND json_type(i.observed_json)='object' AND json_type(q.expected_json)='object'
                AND (SELECT count(*) FROM json_each(i.observed_json))=2
                AND (SELECT count(DISTINCT key) FROM json_each(i.observed_json))=2
                AND (SELECT count(*) FROM json_each(q.expected_json))=2
                AND (SELECT count(DISTINCT key) FROM json_each(q.expected_json))=2
                AND NOT EXISTS(SELECT 1 FROM json_each(i.coverage_json) actual WHERE actual.type!='text' OR length(trim(actual.value))=0 OR actual.value!=trim(actual.value))
                AND json_array_length(i.coverage_json)=(SELECT count(DISTINCT value) FROM json_each(i.coverage_json))
                AND (
                    (json_extract(i.observed_json,'$.kind')='exit_code' AND json_type(i.observed_json,'$.value')='integer' AND json_extract(i.observed_json,'$.value') BETWEEN -2147483648 AND 2147483647) OR
                    (json_extract(i.observed_json,'$.kind')='boolean' AND json_type(i.observed_json,'$.value') IN ('true','false')) OR
                    (json_extract(i.observed_json,'$.kind')='exact_text' AND json_type(i.observed_json,'$.value')='text')
                )
                AND (
                    (json_extract(q.expected_json,'$.kind')='exit_code' AND json_type(q.expected_json,'$.value')='integer' AND json_extract(q.expected_json,'$.value') BETWEEN -2147483648 AND 2147483647) OR
                    (json_extract(q.expected_json,'$.kind')='boolean' AND json_type(q.expected_json,'$.value') IN ('true','false')) OR
                    (json_extract(q.expected_json,'$.kind')='exact_text' AND json_type(q.expected_json,'$.value')='text')
                )
                AND NOT EXISTS(SELECT 1 FROM json_each(q.coverage_json) required WHERE NOT EXISTS(SELECT 1 FROM json_each(i.coverage_json) actual WHERE actual.type='text' AND actual.value=required.value))
                AND e.result=CASE WHEN json_extract(i.observed_json,'$.kind')=json_extract(q.expected_json,'$.kind')
                  AND json_extract(i.observed_json,'$.value') IS json_extract(q.expected_json,'$.value') THEN 'passed' ELSE 'failed' END
          )
    ) THEN RAISE(ABORT,'rejection requires complete valid checker observations') END;
END;
