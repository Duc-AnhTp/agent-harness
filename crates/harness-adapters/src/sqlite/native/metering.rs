//! Metering projection inside the caller-owned native observation transaction.
use super::*;

pub(super) fn record_terminal_usage(
    c: &Connection,
    n: &NativeOperationView,
    event: &str,
    u: &NativeUsageReceipt,
) -> Result<(Option<u64>, bool), StoreError> {
    let prior:Option<String>=c.query_row("SELECT payload_json FROM native_observations WHERE operation_id=?1 AND kind='usage' ORDER BY sequence LIMIT 1",[&n.operation_id],|r|r.get(0)).optional().map_err(db)?;
    if let Some(prior) = prior {
        let prior: Value = serde_json::from_str(&prior).map_err(invalid)?;
        if text(&prior, "session_id")? != u.session_id || text(&prior, "source")? != u.source {
            return Err(invalid("usage receipt session or source changed"));
        }
    }
    let (previous_input,previous_output):(Option<i64>,Option<i64>)=c.query_row("SELECT MAX(json_extract(payload_json,'$.input_tokens')),MAX(json_extract(payload_json,'$.output_tokens')) FROM native_observations WHERE operation_id=?1 AND kind='usage'",[&n.operation_id],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db)?;
    let previous_input = previous_input.map(natural).transpose()?;
    let previous_output = previous_output.map(natural).transpose()?;
    for (current, previous) in [
        (u.input_tokens, previous_input),
        (u.output_tokens, previous_output),
    ] {
        if current
            .zip(previous)
            .is_some_and(|(current, previous)| current < previous)
        {
            return Err(invalid("native usage component regressed"));
        }
    }
    let known_input = u.input_tokens.or(previous_input);
    let known_output = u.output_tokens.or(previous_output);
    let metering: String = c
        .query_row(
            "SELECT metering FROM native_operations WHERE operation_id=?1",
            [&n.operation_id],
            |r| r.get(0),
        )
        .map_err(db)?;
    let total = match (u.input_tokens, u.output_tokens) {
        (Some(i), Some(o)) => Some(i.checked_add(o).ok_or_else(|| invalid("usage overflow"))?),
        _ => None,
    };
    if let Some(t) = total {
        number(t)?;
    }
    if metering != "provider" {
        let expected = if metering == "fixture" {
            UNMETERED_FIXTURE_SOURCE
        } else {
            UNMETERED_CHECKER_SOURCE
        };
        if u.source != expected || total != Some(0) || !u.terminal {
            return Err(invalid(
                "unmetered profile requires explicit trusted zero-cost receipt",
            ));
        }
        if n.role == "builder" {
            record_usage_receipt(c, n, event, u)?;
        }
        // QA's reservation remains held until commit_verification updates the
        // immutable verification outcome and settlement atomically. The native
        // receipt records known zero without mutating a running QA row.

        return Ok((Some(0), true));
    }
    if !u.source.starts_with("provider:") {
        return Err(invalid(
            "provider usage requires provider receipt provenance",
        ));
    }
    if !u.terminal || total.is_none() {
        // Preserve observed lower bounds even when one counter or the terminal
        // marker is missing. The held reservation covers the larger value.
        let lower = match (known_input, known_output) {
            (None, None) => None,
            (input, output) => Some(
                input
                    .unwrap_or(0)
                    .checked_add(output.unwrap_or(0))
                    .ok_or_else(|| invalid("partial usage overflow"))?,
            ),
        };
        if let Some(lower) = lower {
            number(lower)?;
            let (reserved,previous):(i64,Option<i64>)=c.query_row("SELECT reserved_tokens,observed_tokens FROM budget_reservations WHERE attempt_id=?1 AND state='held'",[&n.owner_id],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db)?;
            let previous = previous.map(natural).transpose()?.unwrap_or(0);
            let next = previous.max(lower);
            let reserved = natural(reserved)?;
            let run = run_view(c, &n.run_id)?;
            let other = run
                .charged_tokens
                .checked_sub(reserved.max(previous))
                .ok_or_else(|| invalid("invalid existing charge"))?;
            number(
                other
                    .checked_add(reserved.max(next))
                    .ok_or_else(|| invalid("run usage overflow"))?,
            )?;
            c.execute("UPDATE budget_reservations SET observed_tokens=?2 WHERE attempt_id=?1 AND state='held'",params![n.owner_id,number(next)?]).map_err(db)?;
            return Ok((Some(next), false));
        }
        return Ok((n.observed_tokens, false));
    }
    record_usage_receipt(c, n, event, u)?;
    Ok((total, true))
}
fn record_usage_receipt(
    c: &Connection,
    n: &NativeOperationView,
    event: &str,
    u: &NativeUsageReceipt,
) -> Result<(), StoreError> {
    let b = stored_binding(c, &n.operation_id)?;
    // Full terminal counters cover the current native invocation. If streaming
    // samples exist, reconcile them exactly rather than double-charge them.
    let ledger: Option<(i64, i64)> = c
        .query_row(
            "SELECT known_tokens,incomplete_events FROM attempt_usage_totals WHERE attempt_id=?1",
            [&n.owner_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(db)?;
    let total = u
        .input_tokens
        .and_then(|a| u.output_tokens.and_then(|b| a.checked_add(b)))
        .ok_or_else(|| invalid("incomplete terminal usage"))?;
    if let Some((known, incomplete)) = ledger {
        if natural(known)? != total || incomplete != 0 {
            return Err(invalid("terminal receipt does not reconcile durable usage"));
        }
        let mismatches:i64=c.query_row("SELECT count(*) FROM usage_events WHERE attempt_id=?1 AND (engine_id!=?2 OR auth_profile!=?3 OR project_id!=?4 OR session_id!=?5 OR epoch!=0)",params![n.owner_id,text(&b,"engine")?,text(&b,"auth_profile")?,text(&b,"project")?,u.session_id],|r|r.get(0)).map_err(db)?;
        let (input,output):(i64,i64)=c.query_row("SELECT COALESCE(sum(input_delta),0),COALESCE(sum(output_delta),0) FROM usage_events WHERE attempt_id=?1",[&n.owner_id],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db)?;
        if mismatches != 0
            || Some(natural(input)?) != u.input_tokens
            || Some(natural(output)?) != u.output_tokens
        {
            return Err(invalid(
                "terminal receipt session or component counters differ from durable ledger",
            ));
        }
        return Ok(());
    }
    c.execute("INSERT INTO usage_sessions(engine_id,auth_profile,project_id,session_id,epoch,mode,owner_attempt_id,input_baseline,output_baseline) VALUES(?1,?2,?3,?4,0,'delta',?5,0,0)",params![text(&b,"engine")?,text(&b,"auth_profile")?,text(&b,"project")?,u.session_id,n.owner_id]).map_err(db)?;
    c.execute("INSERT INTO usage_events(engine_id,auth_profile,project_id,session_id,epoch,event_key,attempt_id,input_total,output_total,input_delta,output_delta) VALUES(?1,?2,?3,?4,0,?5,?6,?7,?8,?7,?8)",params![text(&b,"engine")?,text(&b,"auth_profile")?,text(&b,"project")?,u.session_id,event,n.owner_id,u.input_tokens.map(number).transpose()?,u.output_tokens.map(number).transpose()?]).map_err(db)?;
    require_one(c.execute("UPDATE budget_reservations SET observed_tokens=?2 WHERE attempt_id=?1 AND state='held'",params![n.owner_id,number(total)?]).map_err(db)?)?;
    Ok(())
}

