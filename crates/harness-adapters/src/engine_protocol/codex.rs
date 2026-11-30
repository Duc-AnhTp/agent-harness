use super::{diagnostic, protocol_failure, required_str, StreamDecoder};
use harness_application::execution::{CompletionStatus, ExecutionEvent, UsageMode};
use harness_domain::Failure;
use serde_json::Value;

pub(super) fn decode(
    decoder: &mut StreamDecoder,
    value: &Value,
) -> Result<Vec<ExecutionEvent>, Failure> {
    let kind = required_str(value, "type")?;
    if kind == "thread.started" {
        return Ok(vec![
            decoder.begin_session(required_str(value, "thread_id")?)?
        ]);
    }
    if kind == "error" {
        // An unclassified error is terminal for this offline contract. A later
        // successful completion cannot rehabilitate it without a new invocation.
        decoder.turn_open = false;
        decoder.terminal = Some(CompletionStatus::Failed);
        return Ok(vec![decoder.classify_error(Some(value))]);
    }
    let thread = match value.get("thread_id") {
        None => None,
        Some(id) => Some(
            id.as_str()
                .ok_or_else(|| protocol_failure("thread_id must be a string"))?,
        ),
    };
    decoder.require_session(thread)?;
    match kind {
        "turn.started" => {
            if decoder.turn_open || decoder.terminal.is_some() {
                return Err(protocol_failure("a Codex turn is already active"));
            }
            decoder.turn_open = true;
            decoder.terminal = None;
            Ok(vec![diagnostic("turn_started")])
        }
        "turn.completed" => {
            if !decoder.turn_open || decoder.terminal.is_some() {
                return Err(protocol_failure("Codex completion has no active turn"));
            }
            decoder.turn_open = false;
            decoder.terminal = Some(CompletionStatus::Completed);
            Ok(vec![
                decoder.usage(value.get("usage"), UsageMode::TurnDelta)?
            ])
        }
        "turn.failed" => {
            if decoder.terminal.is_some() {
                return Err(protocol_failure(
                    "duplicate or contradictory terminal result",
                ));
            }
            decoder.turn_open = false;
            decoder.terminal = Some(CompletionStatus::Failed);
            Ok(vec![decoder.classify_error(value.get("error"))])
        }
        "item.completed" => {
            if !decoder.turn_open {
                return Err(protocol_failure("Codex item has no active turn"));
            }
            let item = value
                .get("item")
                .ok_or_else(|| protocol_failure("item payload is missing"))?;
            if item.get("type").and_then(Value::as_str) == Some("agent_message") {
                Ok(vec![ExecutionEvent::TextDelta(
                    required_str(item, "text")?.into(),
                )])
            } else {
                Ok(vec![diagnostic("item_completed")])
            }
        }
        "item.started" | "item.updated" => {
            if !decoder.turn_open {
                return Err(protocol_failure("Codex item has no active turn"));
            }
            Ok(vec![diagnostic("item_activity")])
        }
        _ => Ok(vec![diagnostic("vendor_event")]),
    }
}
