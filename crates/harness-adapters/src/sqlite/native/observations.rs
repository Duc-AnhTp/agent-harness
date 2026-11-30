//! Native observations transaction helpers.
use super::*;

use super::metering::record_terminal_usage;
use super::receipt::{observation_payload, validate_exit_receipt};

pub(super) fn observe(
    c: &mut Connection,
    p: &AuthenticatedPrincipal,
    id: &str,
    o: NativeObservation,
) -> Result<NativeOperationView, StoreError> {
    label(&o.observation_id, 255)?;
    let (kind, payload) = observation_payload(&o.kind)?;
    let payload = payload.to_string();
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db)?;
    let n = read_operation(&tx, id)?;
    if let NativeObservationKind::Exited {
        process_identity,
        exit_code,
        teardown_confirmed,
        receipt_digest,
        receipt_bytes,
    } = &o.kind
    {
        validate_exit_receipt(
            &n,
            process_identity,
            *exit_code,
            *teardown_confirmed,
            receipt_digest,
            receipt_bytes,
        )?;
    }

    // Exact immutable receipt replay after finalization is a read, not mutation.
    let prior:Option<(String,String)>=tx.query_row("SELECT kind,payload_json FROM native_observations WHERE operation_id=?1 AND observation_id=?2",params![id,o.observation_id],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(db)?;
    if let Some(old) = prior {
        let run = run_view(&tx, &n.run_id)?;
        let policy = current_policy(&tx, run.scope.project_id())?;
        if policy.owner != *p.id() {
            return Err(StoreError::AuthorizationChanged);
        }
        if old != (kind.to_owned(), payload) {
            return Err(StoreError::Conflict);
        }
        tx.commit().map_err(db)?;
        return Ok(n);
    }
    authority(&tx, p, &n)?;
    if let NativeObservationKind::Exited {
        receipt_digest,
        receipt_bytes,
        ..
    } = &o.kind
    {
        tx.execute(
            super::super::queries::INSERT_ARTIFACT,
            params![
                receipt_digest.as_str(),
                number(receipt_bytes.len() as u64)?,
                receipt_bytes
            ],
        )
        .map_err(db)?;
        let stored: Vec<u8> = tx
            .query_row(
                super::super::queries::SELECT_ARTIFACT_CONTENT,
                [receipt_digest.as_str()],
                |row| row.get(0),
            )
            .map_err(db)?;
        if stored != *receipt_bytes {
            return Err(invalid(
                "stored native receipt artifact differs from hash preimage",
            ));
        }
    }

    if matches!(
        n.state,
        NativeState::Prepared | NativeState::TerminalConfirmed
    ) {
        return Err(StoreError::Conflict);
    }
    let mut next = "running";
    let mut process = n.process_identity.clone();
    let mut teardown = n.teardown_confirmed;
    let mut effect = n.effect_digest.clone();
    let mut complete = n.usage_complete;
    let mut tokens = n.observed_tokens;
    let mut quarantined = n.quarantined;
    match &o.kind {
        NativeObservationKind::Running { process_identity } => {
            if n.state != NativeState::Claimed {
                return Err(StoreError::Conflict);
            }
            process = Some(process_identity.clone());
        }
        NativeObservationKind::Exited {
            process_identity,
            teardown_confirmed,
            ..
        } => {
            if process.as_ref().is_some_and(|v| v != process_identity)
                || matches!(
                    n.state,
                    NativeState::ExitedObserved | NativeState::EffectConfirmed
                )
            {
                return Err(StoreError::Conflict);
            }
            process = Some(process_identity.clone());
            teardown = *teardown_confirmed;
            quarantined |= !*teardown_confirmed;
            next = "exited";
        }
        NativeObservationKind::Effect { effect_digest, .. } => {
            if !teardown || effect.is_some() {
                return Err(StoreError::Conflict);
            }
            effect = Some(effect_digest.clone());
            next = "effect_confirmed";
        }
        NativeObservationKind::Usage(u) => {
            if complete {
                return Err(StoreError::Conflict);
            }
            let (observed, terminal) = record_terminal_usage(&tx, &n, &o.observation_id, u)?;
            complete = terminal;
            tokens = observed.or(tokens);
            next = match n.state {
                NativeState::Claimed => "running",
                NativeState::RunningObserved => "running",
                NativeState::ExitedObserved => "exited",
                NativeState::EffectConfirmed => "effect_confirmed",
                NativeState::OutcomeUnknown => "unknown",
                _ => return Err(StoreError::Conflict),
            };
        }
        NativeObservationKind::Unknown { .. } => {
            quarantined = true;
            next = "unknown";
        }
        NativeObservationKind::ReconciledStopped {
            process_identity, ..
        } => {
            if !quarantined || process.as_ref().is_none_or(|v| v != process_identity) {
                return Err(invalid(
                    "unknown spawn without recorded OS identity remains quarantined",
                ));
            }
            teardown = true;
            quarantined = false;
            next = if effect.is_some() {
                "effect_confirmed"
            } else {
                "exited"
            };
        }
    }
    tx.execute("INSERT INTO native_observations(operation_id,observation_id,sequence,kind,payload_json) VALUES(?1,?2,?3,?4,?5)",params![id,o.observation_id,number(n.observations+1)?,kind,payload]).map_err(db)?;
    if quarantined {
        next = "unknown";
    } else if teardown && effect.is_some() && complete {
        // An inventory can prove a group is stopped without reconstructing the
        // original process result. Preserve known accounting in that case, but
        // only a durable exit receipt preimage can support terminal promotion.
        let exit_preimage: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM native_observations o JOIN artifacts a ON a.artifact_digest=json_extract(o.payload_json,'$.receipt_digest') WHERE o.operation_id=?1 AND o.kind='exited' AND a.byte_count=json_extract(o.payload_json,'$.receipt_bytes') AND json_extract(o.payload_json,'$.process_identity')=?2)",
            params![id, process.as_deref()],
            |row| row.get(0),
        ).map_err(db)?;
        if exit_preimage {
            next = "terminal";
        }
    }
    require_one(tx.execute("UPDATE native_operations SET state=?2,process_identity=?3,teardown_confirmed=?4,effect_digest=?5,usage_complete=?6,observed_tokens=?7,quarantined=?8 WHERE operation_id=?1",params![id,next,process,teardown,effect.as_ref().map(|d|d.as_str()),complete,tokens.map(number).transpose()?,quarantined]).map_err(db)?)?;
    append_event(
        &tx,
        &n.run_id,
        "native_observed",
        json!({"operation_id":id,"observation_id":o.observation_id,"kind":kind,"state":next}),
    )?;
    let result = read_operation(&tx, id)?;
    tx.commit().map_err(db)?;
    Ok(result)
}

/// Used in the caller's freeze/commit transaction; no receipt or DTO can bypass
/// current authority, native lifecycle, quarantine and metering completeness.
pub(in crate::sqlite) fn assert_native_terminal(
    c: &Connection,
    owner_id: &str,
    role: &str,
) -> Result<u64, StoreError> {
    let row:Option<(i64,i64,i64,String,String)>=c.query_row("SELECT n.observed_tokens,n.revision,n.fence,n.policy_digest,n.run_id FROM native_operations n WHERE COALESCE(n.attempt_id,n.verification_id)=?1 AND n.role=?2 AND n.state='terminal' AND n.teardown_confirmed=1 AND n.effect_digest IS NOT NULL AND n.usage_complete=1 AND n.quarantined=0",params![owner_id,role],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional().map_err(db)?;
    let (tokens, revision, fence, policy, run) = row
        .ok_or_else(|| invalid("native operation lacks process effect or terminal usage proof"))?;
    let valid:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM runs r JOIN project_policy_heads h ON h.project_id=r.project_id WHERE r.run_id=?1 AND r.revision=?2 AND r.fence=?3 AND h.policy_digest=?4)",params![run,revision,fence,policy],|r|r.get(0)).map_err(db)?;
    if !valid {
        return Err(StoreError::Conflict);
    }
    natural(tokens)
}
