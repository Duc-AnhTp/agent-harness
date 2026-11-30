//! Offline, version-unverified engine protocol decoders and conformance support.
//!
//! No module here spawns a coding CLI. The fixture runner is deliberately named
//! and cannot certify authentication, sandboxing, process trees or live quota.

mod accounting;
mod agy;
mod claude;
mod codex;
mod fixture;

pub(crate) use accounting::cumulative_delta;
pub use accounting::{AccountingScope, UsageDelta, UsageLedger};
pub use fixture::{FixtureEngine, FixtureFrame, FixtureScript, WatchCancellation};

use harness_application::execution::{
    CompletionStatus, ExecutionEvent, ExecutionOutcome, Termination, UsageMode, UsageSample,
};
use harness_domain::{EffectCertainty, Failure, FailureCause};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EngineKind {
    Codex,
    Claude,
    Agy,
}

impl EngineKind {
    pub fn id(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::Agy => "agy",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DecoderLimits {
    pub max_line_bytes: usize,
    pub max_total_bytes: usize,
    pub max_records: u64,
}

impl Default for DecoderLimits {
    fn default() -> Self {
        Self {
            max_line_bytes: 64 * 1024,
            max_total_bytes: 8 * 1024 * 1024,
            max_records: 4096,
        }
    }
}

/// Tracks lifecycle across records; never promotes prose or exit zero to a
/// quality decision. A record ordinal belongs to one durable invocation; replay
/// must retain its invocation and ordinal to preserve accounting identity.
pub struct StreamDecoder {
    kind: EngineKind,
    invocation_id: String,
    epoch: u64,
    limits: DecoderLimits,
    record_count: u64,
    total_bytes: usize,
    session: Option<String>,
    expected_session: Option<String>,
    terminal: Option<CompletionStatus>,
    turn_open: bool,
    protocol_error: bool,
    denied: bool,
    quota_limited: bool,
}

impl StreamDecoder {
    pub fn new(kind: EngineKind, invocation_id: impl Into<String>, epoch: u64) -> Self {
        Self::with_limits(kind, invocation_id, epoch, DecoderLimits::default())
    }

    pub fn with_limits(
        kind: EngineKind,
        invocation_id: impl Into<String>,
        epoch: u64,
        limits: DecoderLimits,
    ) -> Self {
        let invocation_id = invocation_id.into();
        let invalid_id = invocation_id.is_empty()
            || invocation_id.trim() != invocation_id
            || invocation_id.len() > 256;
        Self {
            kind,
            invocation_id,
            epoch,
            limits,
            record_count: 0,
            total_bytes: 0,
            session: None,
            expected_session: None,
            terminal: None,
            turn_open: false,
            protocol_error: invalid_id,
            denied: false,
            quota_limited: false,
        }
    }

    pub fn expect_session(&mut self, id: &str) -> Result<(), Failure> {
        if self.record_count != 0
            || id.is_empty()
            || id.len() > 256
            || id.chars().any(char::is_control)
        {
            return Err(protocol_failure(
                "resume session must be bound before reading output",
            ));
        }
        self.expected_session = Some(id.to_owned());
        Ok(())
    }

    pub fn stdout_line(&mut self, line: &str) -> Result<Vec<ExecutionEvent>, Failure> {
        self.bound_record(line)?;
        let parsed = serde_json::from_str::<Value>(line)
            .map_err(|_| protocol_failure("invalid JSON record"));
        let result = match parsed {
            Ok(value) if value.is_object() => match self.kind {
                EngineKind::Codex => codex::decode(self, &value),
                EngineKind::Claude => claude::decode(self, &value),
                EngineKind::Agy => agy::decode(self, &value),
            },
            Ok(_) => Err(protocol_failure("JSON record must be an object")),
            Err(error) => Err(error),
        };
        if result.is_err() {
            self.protocol_error = true;
        }
        result
    }

    /// Conservative provisional handling of diagnostics. None of the offline fixtures establishes
    /// a live stderr grammar; unknown nonempty diagnostics fail closed until
    /// an installed-version probe provides a tested classification.
    pub fn stderr_line(&mut self, line: &str) -> Result<Vec<ExecutionEvent>, Failure> {
        self.bound_record(line)?;
        // Offline grammar: exact anchored synthetic records only. Do not
        // infer quota/permission from arbitrary prose containing keywords.
        let normalized = line.trim().to_ascii_lowercase();
        if self.kind == EngineKind::Agy && normalized.starts_with("soft-denied:") {
            self.denied = true;
            return Ok(vec![ExecutionEvent::PermissionDenied]);
        }
        if !normalized.is_empty() {
            self.protocol_error = true;
        }
        Ok(vec![diagnostic("stderr_unclassified")])
    }

    pub fn finish(self, exit_code: Option<i32>, termination: Termination) -> ExecutionOutcome {
        let status = if self.protocol_error {
            CompletionStatus::ProtocolError
        } else if self.denied {
            CompletionStatus::Denied
        } else if self.quota_limited {
            CompletionStatus::QuotaLimited
        } else if termination != Termination::Confirmed {
            CompletionStatus::Failed
        } else if self.terminal.is_none() {
            CompletionStatus::ProtocolError
        } else if exit_code != Some(0) && self.terminal == Some(CompletionStatus::Completed) {
            CompletionStatus::Failed
        } else {
            self.terminal.unwrap_or(CompletionStatus::ProtocolError)
        };
        let failure = match status {
            CompletionStatus::Completed => None,
            CompletionStatus::Denied => Some(FailureCause::Policy),
            CompletionStatus::QuotaLimited => Some(FailureCause::Quota),
            CompletionStatus::ProtocolError => Some(FailureCause::Protocol),
            CompletionStatus::TimedOut => Some(FailureCause::Timeout),
            CompletionStatus::Cancelled => Some(FailureCause::Cancelled),
            CompletionStatus::Failed => Some(FailureCause::Infrastructure),
        }
        .map(|cause| {
            Failure::new(
                cause,
                EffectCertainty::Unknown,
                "engine execution did not complete cleanly; reconcile possible effects",
            )
        });
        ExecutionOutcome {
            status,
            exit_code,
            termination,
            failure,
        }
    }

    fn bound_record(&mut self, line: &str) -> Result<(), Failure> {
        if self.protocol_error {
            return Err(protocol_failure("decoder is already in a failed state"));
        }
        self.record_count = self.record_count.saturating_add(1);
        self.total_bytes = self.total_bytes.saturating_add(line.len());
        if line.len() > self.limits.max_line_bytes
            || self.total_bytes > self.limits.max_total_bytes
            || self.record_count > self.limits.max_records
        {
            self.protocol_error = true;
            return Err(protocol_failure("engine output limit exceeded"));
        }
        Ok(())
    }

    fn begin_session(&mut self, id: &str) -> Result<ExecutionEvent, Failure> {
        if id.is_empty() || id.trim() != id || id.len() > 256 || id.chars().any(char::is_control) {
            return Err(protocol_failure("invalid native session identifier"));
        }
        if self
            .expected_session
            .as_deref()
            .is_some_and(|expected| expected != id)
        {
            return Err(protocol_failure(
                "resumed engine returned a different native session",
            ));
        }
        if self.session.is_some() {
            return Err(protocol_failure("duplicate native session initialization"));
        }
        self.session = Some(id.to_owned());
        Ok(ExecutionEvent::Started {
            native_session_id: id.to_owned(),
        })
    }

    fn require_session(&self, id: Option<&str>) -> Result<&str, Failure> {
        let stored = self
            .session
            .as_deref()
            .ok_or_else(|| protocol_failure("event preceded session initialization"))?;
        if id.is_some_and(|value| value != stored) {
            return Err(protocol_failure(
                "event belongs to a different native session",
            ));
        }
        Ok(stored)
    }

    fn usage(&self, data: Option<&Value>, mode: UsageMode) -> Result<ExecutionEvent, Failure> {
        if data.is_some_and(|value| !value.is_object()) {
            return Err(protocol_failure("usage payload must be an object"));
        }
        let input_tokens = optional_counter(data, "input_tokens")?;
        let output_tokens = optional_counter(data, "output_tokens")?;
        self.usage_counts(input_tokens, output_tokens, mode)
    }

    fn usage_counts(
        &self,
        input_tokens: Option<u64>,
        output_tokens: Option<u64>,
        mode: UsageMode,
    ) -> Result<ExecutionEvent, Failure> {
        Ok(ExecutionEvent::Usage(UsageSample {
            event_key: format!("{}:{}", self.invocation_id, self.record_count),
            session_id: self.require_session(None)?.to_owned(),
            epoch: self.epoch,
            mode,
            input_tokens,
            output_tokens,
        }))
    }

    fn classify_error(&mut self, error: Option<&Value>) -> ExecutionEvent {
        let code = error
            .and_then(|value| value.get("code"))
            .and_then(Value::as_str);
        let message = error
            .and_then(|value| {
                value
                    .get("message")
                    .and_then(Value::as_str)
                    .or(value.as_str())
            })
            .unwrap_or("")
            .to_ascii_lowercase();
        if matches!(code, Some("permission_denied" | "approval_required"))
            || message.starts_with("permission denied:")
        {
            self.denied = true;
            ExecutionEvent::PermissionDenied
        } else if matches!(
            code,
            Some("rate_limit_exceeded" | "quota_exceeded" | "credits_required")
        ) || message.starts_with("quota exceeded:")
            || message.starts_with("rate limit exceeded:")
        {
            self.quota_limited = true;
            ExecutionEvent::QuotaLimited
        } else {
            diagnostic("engine_error")
        }
    }
}

fn required_str<'a>(value: &'a Value, field: &str) -> Result<&'a str, Failure> {
    value
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| protocol_failure("required string field is missing or invalid"))
}

fn optional_counter(value: Option<&Value>, field: &str) -> Result<Option<u64>, Failure> {
    match value.and_then(|v| v.get(field)) {
        None | Some(Value::Null) => Ok(None),
        Some(number) => number
            .as_u64()
            .map(Some)
            .ok_or_else(|| protocol_failure("usage counter must be a nonnegative integer")),
    }
}

fn diagnostic(code: &'static str) -> ExecutionEvent {
    ExecutionEvent::Diagnostic { code: code.into() }
}

fn protocol_failure(message: &'static str) -> Failure {
    Failure::new(FailureCause::Protocol, EffectCertainty::Unknown, message)
}
