use super::{diagnostic, protocol_failure, required_str, StreamDecoder};
use harness_application::execution::{CompletionStatus, ExecutionEvent, UsageMode};
use harness_domain::Failure;
use serde_json::Value;

pub(super) fn decode(
    decoder: &mut StreamDecoder,
    value: &Value,
) -> Result<Vec<ExecutionEvent>, Failure> {
    match required_str(value, "event")? {
        "init" => Ok(vec![
            decoder.begin_session(required_str(value, "conversation_id")?)?
        ]),
        "step_update" => {
            let step = value
                .get("step_update")
                .ok_or_else(|| protocol_failure("step_update payload is missing"))?;
            decoder.require_session(Some(required_str(step, "conversation_id")?))?;
            // Step usage and terminal usage overlap. Account only result totals.
            if decoder.terminal.is_some() {
                return Err(protocol_failure("activity after terminal result"));
            }
            if let Some(text) = step.get("text_delta").and_then(Value::as_str) {
                Ok(vec![ExecutionEvent::TextDelta(text.into())])
            } else {
                Ok(vec![diagnostic("step_update")])
            }
        }
        "result" => {
            let result = value
                .get("result")
                .ok_or_else(|| protocol_failure("result payload is missing"))?;
            decoder.require_session(Some(required_str(result, "conversation_id")?))?;
            if decoder.terminal.is_some() {
                return Err(protocol_failure("duplicate terminal result"));
            }
            decoder.terminal = Some(match required_str(result, "status")? {
                "SUCCESS" => CompletionStatus::Completed,
                "ERROR" | "INVALID" => CompletionStatus::Failed,
                "CANCELED" | "INTERRUPTED" => CompletionStatus::Cancelled,
                // Waiting/running are explicitly not completed protocol outcomes.
                "WAITING" | "RUNNING" => CompletionStatus::ProtocolError,
                _ => return Err(protocol_failure("unknown terminal status")),
            });
            let mut events =
                vec![decoder.usage(result.get("usage"), UsageMode::SessionCumulative)?];
            if let Some(error) = result.get("error").filter(|e| !e.is_null()) {
                let classified = decoder.classify_error(Some(error));
                if decoder.terminal == Some(CompletionStatus::Completed)
                    && !decoder.denied
                    && !decoder.quota_limited
                {
                    return Err(protocol_failure("SUCCESS includes an unclassified error"));
                }
                events.push(classified);
            }
            Ok(events)
        }
        _ => {
            decoder.require_session(None)?;
            Ok(vec![diagnostic("vendor_event")])
        }
    }
}
