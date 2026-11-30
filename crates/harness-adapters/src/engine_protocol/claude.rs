use super::{diagnostic, optional_counter, protocol_failure, required_str, StreamDecoder};
use harness_application::execution::{CompletionStatus, ExecutionEvent, UsageMode};
use harness_domain::Failure;
use serde_json::Value;

pub(super) fn decode(
    decoder: &mut StreamDecoder,
    value: &Value,
) -> Result<Vec<ExecutionEvent>, Failure> {
    let kind = required_str(value, "type")?;
    if kind == "system" && value.get("subtype").and_then(Value::as_str) == Some("init") {
        return Ok(vec![
            decoder.begin_session(required_str(value, "session_id")?)?
        ]);
    }
    let session_id = match value.get("session_id") {
        None => None,
        Some(id) => Some(
            id.as_str()
                .ok_or_else(|| protocol_failure("session_id must be a string"))?,
        ),
    };
    decoder.require_session(session_id)?;
    match kind {
        "system" if value.get("subtype").and_then(Value::as_str) == Some("permission_denied") => {
            decoder.denied = true;
            Ok(vec![ExecutionEvent::PermissionDenied])
        }
        "rate_limit_event" => {
            let info = value
                .get("rate_limit_info")
                .ok_or_else(|| protocol_failure("rate limit payload is missing"))?;
            match required_str(info, "status")? {
                "rejected" => {
                    decoder.quota_limited = true;
                    Ok(vec![ExecutionEvent::QuotaLimited])
                }
                "allowed" | "allowed_warning" => Ok(vec![diagnostic("quota_status")]),
                _ => Err(protocol_failure("unknown quota status")),
            }
        }
        "result" => {
            let subtype = required_str(value, "subtype")?;
            let is_error = value
                .get("is_error")
                .and_then(Value::as_bool)
                .ok_or_else(|| protocol_failure("result error flag is missing"))?;
            if decoder.terminal.is_some() {
                return Err(protocol_failure("duplicate terminal result"));
            }
            if subtype == "success" && is_error {
                return Err(protocol_failure("contradictory Claude terminal result"));
            }
            decoder.terminal = Some(if subtype == "success" && !is_error {
                CompletionStatus::Completed
            } else {
                CompletionStatus::Failed
            });
            if let Some(denials) = value.get("permission_denials") {
                let denials = denials
                    .as_array()
                    .ok_or_else(|| protocol_failure("permission denials must be an array"))?;
                if !denials.is_empty() {
                    decoder.denied = true;
                }
            }
            if value
                .get("deferred_tool_use")
                .is_some_and(|item| !item.is_null())
                || value.get("stop_reason").and_then(Value::as_str) == Some("tool_deferred")
            {
                decoder.denied = true;
            }
            if let Some(reason) = value.get("terminal_reason").and_then(Value::as_str) {
                if reason != "completed" {
                    decoder.terminal = Some(CompletionStatus::Failed);
                }
            }
            if value.get("api_error_status").and_then(Value::as_u64) == Some(429)
                || subtype == "error_max_budget_usd"
            {
                decoder.quota_limited = true;
            }
            // Main-loop `usage` excludes subagents/auxiliary calls. modelUsage is
            // cumulative across turns and restored sessions. Never sum both.
            let totals = model_totals(value.get("modelUsage"))?;
            let mut events =
                vec![decoder.usage_counts(totals.0, totals.1, UsageMode::SessionCumulative)?];
            if decoder.denied {
                events.push(ExecutionEvent::PermissionDenied);
            }
            if decoder.quota_limited {
                events.push(ExecutionEvent::QuotaLimited);
            }
            if totals.0.is_none() || totals.1.is_none() {
                events.push(diagnostic("whole_query_usage_unknown"));
            }
            Ok(events)
        }
        "stream_event" => {
            if decoder.terminal.is_some() {
                return Err(protocol_failure("activity after terminal result"));
            }
            if let Some(text) = value.pointer("/event/delta/text").and_then(Value::as_str) {
                Ok(vec![ExecutionEvent::TextDelta(text.into())])
            } else {
                Ok(vec![diagnostic("stream_event")])
            }
        }
        "assistant" | "user" => {
            if decoder.terminal.is_some() {
                return Err(protocol_failure("activity after terminal result"));
            }
            Ok(vec![diagnostic("message")])
        }
        _ => Ok(vec![diagnostic("vendor_event")]),
    }
}

fn model_totals(value: Option<&Value>) -> Result<(Option<u64>, Option<u64>), Failure> {
    if value.is_some_and(|value| !value.is_object()) {
        return Err(protocol_failure("modelUsage payload must be an object"));
    }
    let Some(models) = value.and_then(Value::as_object) else {
        return Ok((None, None));
    };
    if models.is_empty() {
        return Ok((None, None));
    }
    let mut input: Option<u64> = Some(0);
    let mut output: Option<u64> = Some(0);
    for usage in models.values() {
        input = add_counter(input, optional_counter(Some(usage), "inputTokens")?)?;
        output = add_counter(output, optional_counter(Some(usage), "outputTokens")?)?;
    }
    Ok((input, output))
}

fn add_counter(total: Option<u64>, amount: Option<u64>) -> Result<Option<u64>, Failure> {
    match (total, amount) {
        (Some(total), Some(amount)) => total
            .checked_add(amount)
            .map(Some)
            .ok_or_else(|| protocol_failure("usage counter overflow")),
        _ => Ok(None),
    }
}
