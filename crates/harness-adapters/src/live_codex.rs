//! Installed Codex CLI inspection and receipt decoding. A successful help probe
//! establishes CLI grammar only: it never attests model access, authentication,
//! isolation, terminal billing completeness or live engine conformance.
//!
//! The current restricted backend has no authenticated network-egress transport.
//! Launch planning is reviewable, but consuming a plan for live dispatch fails
//! closed until that missing backend has a separately verified implementation.

use crate::bounded_command::capture;
use crate::engine_protocol::{DecoderLimits, EngineKind, StreamDecoder};
use crate::native_process::{executable_digest, request_digest};
use crate::records::digest_bytes;
use harness_application::execution::{
    CompletionStatus, ExecutionEvent, ExecutionOutcome, Termination, UsageSample,
};
use harness_application::native_journal::NativeUsageReceipt;
use harness_application::native_process::{
    CapabilityReport, IsolationProfile, ProcessCancellation, ProcessReceipt, ProcessStopCause,
    SpawnRequest, TeardownScope,
};
use harness_application::persistence::StoreError;
use harness_domain::{Digest, EffectCertainty, Failure, FailureCause};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

const OUTPUT_LIMIT: usize = 8 * 1024 * 1024;
const LINE_LIMIT: usize = 64 * 1024;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveBlocker {
    CliGrammarUnsupported,
    RestrictedIsolationUnavailable,
    AuthenticatedTransportUnavailable,
    RestrictedNetworkEgressUnavailable,
    LiveConformanceNotVerified,
}

#[derive(Clone, Debug, Serialize)]
pub struct CodexInstalledProbe {
    executable: PathBuf,
    executable_sha256: String,
    engine_version: String,
    help_sha256: String,
    grammar_supported: bool,
    /// Always false: `--version` and `exec --help` are not a live model run.
    live_verified: bool,
}
impl CodexInstalledProbe {
    /// The executable is selected by the trusted composition root. This API
    /// executes only bounded read-only version/help probes, never a prompt.
    pub fn inspect(executable: &Path) -> Result<Self, StoreError> {
        if !executable.is_absolute() {
            return Err(invalid("absolute_codex_executable_required"));
        }
        let executable = executable
            .canonicalize()
            .map_err(|_| invalid("codex_executable_unavailable"))?;
        if !executable.is_file() {
            return Err(invalid("codex_executable_is_not_a_file"));
        }
        let before =
            executable_digest(&executable).map_err(|_| invalid("codex_executable_hash_failed"))?;
        let version = probe_text(&executable, &["--version"], 4096)?;
        let version = version.trim();
        let engine_version = version
            .strip_prefix("codex-cli ")
            .filter(|value| valid_identity(value))
            .ok_or_else(|| invalid("unrecognized_codex_version"))?
            .to_owned();
        let help = probe_text(&executable, &["exec", "--help"], LINE_LIMIT)?;
        let grammar_supported = [
            "--json",
            "--ignore-user-config",
            "--ephemeral",
            "--sandbox",
            "workspace-write",
            "--cd",
            "--skip-git-repo-check",
            "--color",
            "--model",
        ]
        .iter()
        .all(|flag| help.contains(flag));
        let after =
            executable_digest(&executable).map_err(|_| invalid("codex_executable_hash_failed"))?;
        if before != after {
            return Err(invalid("codex_executable_changed_during_probe"));
        }
        Ok(Self {
            executable,
            executable_sha256: before.to_string(),
            engine_version,
            help_sha256: digest_bytes(help.as_bytes())?.to_string(),
            grammar_supported,
            live_verified: false,
        })
    }
    pub fn executable(&self) -> &Path {
        &self.executable
    }
    pub fn executable_sha256(&self) -> &str {
        &self.executable_sha256
    }
    pub fn engine_version(&self) -> &str {
        &self.engine_version
    }
    pub fn grammar_supported(&self) -> bool {
        self.grammar_supported
    }
    pub fn live_verified(&self) -> bool {
        self.live_verified
    }
    pub fn blockers(&self, capability: &CapabilityReport) -> Vec<LiveBlocker> {
        let mut blockers = Vec::new();
        if !self.grammar_supported {
            blockers.push(LiveBlocker::CliGrammarUnsupported);
        }
        if capability.profile != IsolationProfile::Restricted
            || !capability.available
            || !capability.protects_control_state
            || !capability.contains_descendants
        {
            blockers.push(LiveBlocker::RestrictedIsolationUnavailable);
        }
        blockers.extend([
            LiveBlocker::AuthenticatedTransportUnavailable,
            LiveBlocker::RestrictedNetworkEgressUnavailable,
            LiveBlocker::LiveConformanceNotVerified,
        ]);
        blockers
    }
}

/// Values supplied by explicit trusted project configuration. No default model
/// or reasoning effort is selected by this adapter. Prompts are stdin, never argv.
pub struct CodexLaunchOptions {
    pub model: String,
    pub reasoning_effort: Option<String>,
    pub auth_profile: String,
    pub workspace: PathBuf,
    pub prompt: Vec<u8>,
    pub deadline_unix_ms: u64,
    pub cancellation: ProcessCancellation,
}

/// No Debug/Serialize implementation: the planned request contains private
/// prompt bytes. A plan is not an authenticated profile or dispatch permit.
pub struct CodexLaunchPlan {
    request: SpawnRequest,
    engine_version: String,
    auth_profile: String,
    blockers: Vec<LiveBlocker>,
}
impl CodexLaunchPlan {
    pub fn prepare(
        probe: &CodexInstalledProbe,
        options: CodexLaunchOptions,
        capability: &CapabilityReport,
    ) -> Result<Self, StoreError> {
        if !valid_identity(&options.model)
            || !valid_identity(&options.auth_profile)
            || options.reasoning_effort.as_deref().is_some_and(|value| {
                !matches!(
                    value,
                    "none" | "minimal" | "low" | "medium" | "high" | "xhigh"
                )
            })
            || options.prompt.is_empty()
            || options.prompt.len() > 1_048_576
            || options.prompt.contains(&0)
            || std::str::from_utf8(&options.prompt).is_err()
            || options.deadline_unix_ms == 0
        {
            return Err(invalid("invalid_explicit_codex_configuration"));
        }
        if !options.workspace.is_absolute() {
            return Err(invalid("absolute_codex_workspace_required"));
        }
        let workspace = options
            .workspace
            .canonicalize()
            .map_err(|_| invalid("codex_workspace_unavailable"))?;
        if !workspace.is_dir() || workspace == Path::new("/") {
            return Err(invalid("invalid_codex_workspace"));
        }
        let mut args: Vec<String> = [
            "exec",
            "--json",
            "--ignore-user-config",
            "--ephemeral",
            "--sandbox",
            "workspace-write",
            "--skip-git-repo-check",
            "--color",
            "never",
            "--model",
            &options.model,
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        if let Some(effort) = options.reasoning_effort {
            args.push("--config".into());
            args.push(format!("model_reasoning_effort=\"{effort}\""));
        }
        args.extend([
            "--cd".into(),
            workspace
                .to_str()
                .ok_or_else(|| invalid("non_utf8_codex_workspace"))?
                .to_owned(),
            "-".into(),
        ]);
        let request = SpawnRequest {
            executable: probe.executable.clone(),
            executable_digest: Digest::new(&probe.executable_sha256)
                .map_err(|_| invalid("invalid_codex_executable_digest"))?,
            args,
            stdin: options.prompt,
            cwd: workspace.clone(),
            workspace,
            workspace_writable: true,
            read_only_paths: vec![],
            writable_paths: vec![],
            environment: BTreeMap::new(),
            deadline_unix_ms: options.deadline_unix_ms,
            stdout_limit: OUTPUT_LIMIT,
            stderr_limit: LINE_LIMIT,
            termination_grace_ms: 1000,
            isolation: IsolationProfile::Restricted,
            cancellation: options.cancellation,
        };
        Ok(Self {
            request,
            engine_version: probe.engine_version.clone(),
            auth_profile: options.auth_profile,
            blockers: probe.blockers(capability),
        })
    }
    pub fn blockers(&self) -> &[LiveBlocker] {
        &self.blockers
    }
    pub fn arguments(&self) -> &[String] {
        &self.request.args
    }
    pub fn auth_profile(&self) -> &str {
        &self.auth_profile
    }
    pub fn receipt_binding(
        &self,
        operation_id: &str,
        epoch: u64,
    ) -> Result<CodexReceiptBinding, StoreError> {
        CodexReceiptBinding::from_trusted_launch(
            operation_id,
            &self.engine_version,
            &self.request,
            epoch,
        )
    }
    /// Presently refuses every live launch because neither the authenticated
    /// egress backend nor a live conformance receipt exists. There is no Boolean
    /// override, fixture fallback, ambient credential mount or sandbox bypass.
    pub fn into_spawn_request(self) -> Result<SpawnRequest, Failure> {
        if !self.blockers.is_empty() {
            return Err(Failure::new(
                FailureCause::Policy,
                EffectCertainty::NoEffect,
                "live Codex requires verified restricted authentication, egress and conformance",
            ));
        }
        Ok(self.request)
    }
}

/// Trusted controller binding captured before dispatch. It cannot authorize a
/// process. A collector must compare it with the actual supervisor receipt.
#[derive(Clone, Debug)]
pub struct CodexReceiptBinding {
    operation_id: String,
    engine_version: String,
    executable_digest: Digest,
    request_digest: Digest,
    epoch: u64,
}
impl CodexReceiptBinding {
    pub fn from_trusted_launch(
        operation_id: &str,
        engine_version: &str,
        request: &SpawnRequest,
        epoch: u64,
    ) -> Result<Self, StoreError> {
        if !valid_identity(operation_id)
            || !valid_identity(engine_version)
            || epoch == 0
            || request.isolation != IsolationProfile::Restricted
        {
            return Err(invalid("invalid_codex_receipt_binding"));
        }
        let request_digest =
            request_digest(request).map_err(|_| invalid("codex_request_digest_failed"))?;
        Ok(Self {
            operation_id: operation_id.into(),
            engine_version: engine_version.into(),
            executable_digest: request.executable_digest.clone(),
            request_digest,
            epoch,
        })
    }
}

pub struct DecodedCodexReceipt {
    /// Engine completion remains separate from candidate verification.
    pub outcome: ExecutionOutcome,
    pub session_id: Option<String>,
    pub usage: Option<NativeUsageReceipt>,
    pub accounting_complete: bool,
    pub receipt_digest: Digest,
}

/// Decode only supervisor-collected bytes. No transcript/text is persisted in
/// the returned receipt. An incomplete or failed stream cannot settle usage.
pub fn decode_receipt(
    binding: &CodexReceiptBinding,
    receipt: &ProcessReceipt,
) -> Result<DecodedCodexReceipt, Failure> {
    if receipt.operation_id != binding.operation_id
        || receipt.request_digest != binding.request_digest
        || receipt.profile != IsolationProfile::Restricted
        || receipt.identity.pid_namespace == 0
    {
        return Err(protocol_failure("Codex process receipt binding mismatch"));
    }
    for output in [&receipt.stdout, &receipt.stderr] {
        if output.truncated
            || output.total_bytes != output.bytes.len() as u64
            || output.bytes.len() > OUTPUT_LIMIT
            || digest_bytes(&output.bytes)
                .map_err(|_| protocol_failure("Codex stream hashing failed"))?
                != output.sha256
        {
            return Err(protocol_failure(
                "Codex stream is truncated or does not match collector digest",
            ));
        }
    }
    let stdout = std::str::from_utf8(&receipt.stdout.bytes)
        .map_err(|_| protocol_failure("Codex stdout is not UTF-8"))?;
    let stderr = std::str::from_utf8(&receipt.stderr.bytes)
        .map_err(|_| protocol_failure("Codex stderr is not UTF-8"))?;
    let mut decoder = StreamDecoder::with_limits(
        EngineKind::Codex,
        &binding.operation_id,
        binding.epoch,
        DecoderLimits {
            max_line_bytes: LINE_LIMIT,
            max_total_bytes: OUTPUT_LIMIT,
            max_records: 4096,
        },
    );
    let mut session_id = None;
    let mut usage: Option<UsageSample> = None;
    for line in stdout.lines() {
        if line.len() > LINE_LIMIT {
            return Err(protocol_failure(
                "Codex JSONL record exceeds configured bound",
            ));
        }
        let record: serde_json::Value =
            serde_json::from_str(line).map_err(|_| protocol_failure("malformed Codex JSONL"))?;
        if !matches!(
            record.get("type").and_then(serde_json::Value::as_str),
            Some(
                "thread.started"
                    | "turn.started"
                    | "turn.completed"
                    | "turn.failed"
                    | "error"
                    | "item.started"
                    | "item.updated"
                    | "item.completed"
            )
        ) {
            return Err(protocol_failure("unverified Codex event grammar"));
        }
        for event in decoder.stdout_line(line)? {
            match event {
                ExecutionEvent::Started { native_session_id } => {
                    session_id = Some(native_session_id)
                }
                ExecutionEvent::Usage(sample) => {
                    if usage.replace(sample).is_some() {
                        return Err(protocol_failure(
                            "multiple terminal usage records for a single Codex invocation",
                        ));
                    }
                }
                // Builder prose is deliberately discarded, including DONE.
                _ => {}
            }
        }
    }
    for line in stderr.lines() {
        decoder.stderr_line(line)?;
    }
    let outcome = decoder.finish(receipt.exit_code, receipt.termination);
    let clean_process = receipt.termination == Termination::Confirmed
        && receipt.teardown_scope == TeardownScope::IsolatedPidNamespace
        && receipt.stop_cause == ProcessStopCause::Exited
        && receipt.stdin_delivered;
    let mut outcome = outcome;
    if !clean_process && outcome.status == CompletionStatus::Completed {
        outcome.status = CompletionStatus::Failed;
        outcome.failure = Some(protocol_failure("Codex process did not stop cleanly"));
    }
    let accounting_complete = clean_process
        && outcome.status == CompletionStatus::Completed
        && usage.as_ref().is_some_and(|sample| {
            sample
                .input_tokens
                .zip(sample.output_tokens)
                .is_some_and(|(input, output)| input.checked_add(output).is_some())
        });
    if usage.as_ref().is_some_and(|sample| {
        sample
            .input_tokens
            .zip(sample.output_tokens)
            .is_some_and(|(input, output)| input.checked_add(output).is_none())
    }) {
        return Err(protocol_failure("Codex terminal usage arithmetic overflow"));
    }
    let source = format!("provider:codex-cli:{}", binding.engine_version);
    let provenance = serde_json::json!({
        "schema_version":1, "collector":"codex-native-receipt-v1", "operation_id":binding.operation_id,
        "engine_version":binding.engine_version, "executable_sha256":binding.executable_digest.as_str(),
        "request_sha256":binding.request_digest.as_str(), "epoch":binding.epoch,
        "session_id":session_id, "stdout_sha256":receipt.stdout.sha256.as_str(),
        "stderr_sha256":receipt.stderr.sha256.as_str(), "stdout_bytes":receipt.stdout.total_bytes,
        "stderr_bytes":receipt.stderr.total_bytes, "pid":receipt.identity.pid,
        "process_group_id":receipt.identity.process_group_id,"start_ticks":receipt.identity.start_ticks,
        "boot_id":receipt.identity.boot_id,"pid_namespace":receipt.identity.pid_namespace,"exit_code":receipt.exit_code,
        "teardown_confirmed":receipt.termination == Termination::Confirmed,
        "teardown_scope":format!("{:?}", receipt.teardown_scope),
        "stop_cause":format!("{:?}", receipt.stop_cause),
        "stdin_delivered":receipt.stdin_delivered,"accounting_complete":accounting_complete,
        "input_tokens":usage.as_ref().and_then(|sample|sample.input_tokens),
        "output_tokens":usage.as_ref().and_then(|sample|sample.output_tokens),
    });
    let bytes = serde_json::to_vec(&provenance)
        .map_err(|_| protocol_failure("Codex receipt encoding failed"))?;
    let receipt_digest =
        digest_bytes(&bytes).map_err(|_| protocol_failure("Codex receipt hashing failed"))?;
    let usage = usage.map(|sample| NativeUsageReceipt {
        source,
        session_id: sample.session_id,
        receipt_digest: receipt_digest.clone(),
        input_tokens: sample.input_tokens,
        output_tokens: sample.output_tokens,
        terminal: accounting_complete,
    });
    Ok(DecodedCodexReceipt {
        outcome,
        session_id,
        usage,
        accounting_complete,
        receipt_digest,
    })
}

fn probe_text(executable: &Path, args: &[&str], limit: usize) -> Result<String, StoreError> {
    let mut command = Command::new(executable);
    command
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", "/nonexistent")
        .env("LC_ALL", "C")
        .args(args);
    let output = capture(command, limit).map_err(|_| invalid("codex_read_only_probe_failed"))?;
    if !output.status.success() {
        return Err(invalid("codex_read_only_probe_nonzero_exit"));
    }
    String::from_utf8(output.stdout).map_err(|_| invalid("codex_probe_not_utf8"))
}
fn valid_identity(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && !value.starts_with('-')
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':' | b'/')
        })
}
fn invalid(code: &'static str) -> StoreError {
    StoreError::Invalid(code.into())
}
fn protocol_failure(message: &'static str) -> Failure {
    Failure::new(FailureCause::Protocol, EffectCertainty::Unknown, message)
}
