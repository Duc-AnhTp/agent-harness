use harness_adapters::live_codex::{decode_receipt, CodexReceiptBinding};
use harness_adapters::native_process::request_digest;
use harness_adapters::records::digest_bytes;
use harness_application::execution::{CompletionStatus, Termination};
use harness_application::native_process::{
    IsolationProfile, ProcessCancellation, ProcessIdentity, ProcessOutput, ProcessReceipt,
    ProcessStopCause, SpawnRequest, TeardownScope,
};
use harness_domain::Digest;
use std::collections::BTreeMap;
use std::path::PathBuf;

fn request() -> SpawnRequest {
    SpawnRequest {
        executable: PathBuf::from("/trusted/codex"),
        executable_digest: Digest::new("a".repeat(64)).unwrap(),
        args: vec!["exec".into(), "--json".into(), "-".into()],
        stdin: b"private task prompt".to_vec(),
        cwd: PathBuf::from("/isolated/workspace"),
        workspace: PathBuf::from("/isolated/workspace"),
        workspace_writable: true,
        read_only_paths: vec![],
        writable_paths: vec![],
        environment: BTreeMap::new(),
        deadline_unix_ms: 123,
        stdout_limit: 8192,
        stderr_limit: 8192,
        termination_grace_ms: 100,
        isolation: IsolationProfile::Restricted,
        cancellation: ProcessCancellation::default(),
    }
}
fn binding() -> CodexReceiptBinding {
    CodexReceiptBinding::from_trusted_launch("operation-1", "0.172.0-alpha.2", &request(), 2)
        .unwrap()
}
fn stream(input: &str, output: &str) -> String {
    format!("{{\"type\":\"thread.started\",\"thread_id\":\"session-1\"}}\n{{\"type\":\"turn.started\"}}\n{{\"type\":\"turn.completed\",\"usage\":{{\"input_tokens\":{input},\"output_tokens\":{output}}}}}\n")
}
fn output(bytes: &[u8]) -> ProcessOutput {
    ProcessOutput {
        bytes: bytes.to_vec(),
        total_bytes: bytes.len() as u64,
        truncated: false,
        sha256: digest_bytes(bytes).unwrap(),
    }
}
fn receipt(stdout: &str, stderr: &str) -> ProcessReceipt {
    ProcessReceipt {
        operation_id: "operation-1".into(),
        request_digest: request_digest(&request()).unwrap(),
        identity: ProcessIdentity {
            pid: 100,
            process_group_id: 100,
            start_ticks: 12,
            boot_id: "fixture-boot".into(),
            pid_namespace: 1,
        },
        profile: IsolationProfile::Restricted,
        exit_code: Some(0),
        termination: Termination::Confirmed,
        teardown_scope: TeardownScope::IsolatedPidNamespace,
        stop_cause: ProcessStopCause::Exited,
        stdout: output(stdout.as_bytes()),
        stderr: output(stderr.as_bytes()),
        stdin_delivered: true,
        elapsed_ms: 10,
        leader_peak_rss_bytes: 1000,
    }
}

#[test]
fn complete_supervised_jsonl_produces_bound_terminal_token_receipt_not_acceptance() {
    let receipt = receipt(&stream("12", "4"), "");
    let parsed = decode_receipt(&binding(), &receipt).unwrap();
    assert_eq!(parsed.outcome.status, CompletionStatus::Completed);
    assert_eq!(parsed.session_id.as_deref(), Some("session-1"));
    assert!(parsed.accounting_complete);
    let usage = parsed.usage.unwrap();
    assert_eq!(usage.source, "provider:codex-cli:0.172.0-alpha.2");
    assert_eq!(
        (usage.input_tokens, usage.output_tokens),
        (Some(12), Some(4))
    );
    assert!(usage.terminal);
    assert_eq!(usage.receipt_digest, parsed.receipt_digest);
}

#[test]
fn missing_terminal_counter_stays_unknown_instead_of_zero() {
    let parsed = decode_receipt(&binding(), &receipt(&stream("null", "4"), "")).unwrap();
    assert_eq!(parsed.outcome.status, CompletionStatus::Completed);
    assert!(!parsed.accounting_complete);
    let usage = parsed.usage.unwrap();
    assert_eq!(usage.input_tokens, None);
    assert_eq!(usage.output_tokens, Some(4));
    assert!(!usage.terminal);
}

#[test]
fn done_text_and_exit_zero_without_terminal_event_do_not_complete() {
    let stdout = "{\"type\":\"thread.started\",\"thread_id\":\"session-1\"}\n{\"type\":\"turn.started\"}\n{\"type\":\"item.completed\",\"item\":{\"type\":\"agent_message\",\"text\":\"DONE all checks passed\"}}\n";
    let parsed = decode_receipt(&binding(), &receipt(stdout, "")).unwrap();
    assert_eq!(parsed.outcome.status, CompletionStatus::ProtocolError);
    assert!(!parsed.accounting_complete);
    assert!(parsed.usage.is_none());
}

#[test]
fn engine_error_is_sticky_even_if_later_record_claims_success() {
    let stdout = stream("12", "4").replacen(
        "{\"type\":\"turn.completed\"",
        "{\"type\":\"error\",\"message\":\"failure\"}\n{\"type\":\"turn.completed\"",
        1,
    );
    assert!(decode_receipt(&binding(), &receipt(&stdout, "")).is_err());
}

#[test]
fn unknown_stderr_preserves_observed_counts_but_prevents_settlement() {
    let parsed = decode_receipt(
        &binding(),
        &receipt(&stream("12", "4"), "unclassified private diagnostic\n"),
    )
    .unwrap();
    assert_eq!(parsed.outcome.status, CompletionStatus::ProtocolError);
    assert!(!parsed.accounting_complete);
    let usage = parsed.usage.unwrap();
    assert_eq!(usage.input_tokens, Some(12));
    assert!(!usage.terminal);
}

#[test]
fn truncation_changed_digest_and_invalid_json_are_not_terminal_usage() {
    let mut changed = receipt(&stream("12", "4"), "");
    changed.stdout.truncated = true;
    assert!(decode_receipt(&binding(), &changed).is_err());
    let mut changed = receipt(&stream("12", "4"), "");
    changed.stdout.sha256 = Digest::new("f".repeat(64)).unwrap();
    assert!(decode_receipt(&binding(), &changed).is_err());
    for invalid in [
        "not json\n",
        "{\"type\":\"unknown-new-protocol\"}\n",
        "{\"type\":\"turn.completed\"}\n",
    ] {
        assert!(decode_receipt(&binding(), &receipt(invalid, "")).is_err());
    }
}

#[test]
fn stale_operation_request_profile_and_executable_bindings_are_rejected() {
    let mut changed = receipt(&stream("12", "4"), "");
    changed.operation_id = "another-operation".into();
    assert!(decode_receipt(&binding(), &changed).is_err());
    let mut changed = receipt(&stream("12", "4"), "");
    changed.profile = IsolationProfile::ControlledFixture;
    assert!(decode_receipt(&binding(), &changed).is_err());
    let mut other_request = request();
    other_request.executable_digest = Digest::new("b".repeat(64)).unwrap();
    let changed_binding = CodexReceiptBinding::from_trusted_launch(
        "operation-1",
        "0.172.0-alpha.2",
        &other_request,
        2,
    )
    .unwrap();
    assert!(decode_receipt(&changed_binding, &receipt(&stream("12", "4"), "")).is_err());
}

#[test]
fn namespace_is_required_and_part_of_usage_receipt_provenance() {
    let mut changed = receipt(&stream("12", "4"), "");
    let original = decode_receipt(&binding(), &changed).unwrap().receipt_digest;
    changed.identity.pid_namespace = 0;
    assert!(decode_receipt(&binding(), &changed).is_err());
    changed.identity.pid_namespace = 2;
    let different = decode_receipt(&binding(), &changed).unwrap().receipt_digest;
    assert_ne!(original, different);
}

#[test]
fn unknown_teardown_cancel_timeout_and_undelivered_prompt_prevent_settlement() {
    for stop in [
        ProcessStopCause::Cancelled,
        ProcessStopCause::TimedOut,
        ProcessStopCause::OutputLimit,
    ] {
        let mut changed = receipt(&stream("12", "4"), "");
        changed.stop_cause = stop;
        let parsed = decode_receipt(&binding(), &changed).unwrap();
        assert_ne!(parsed.outcome.status, CompletionStatus::Completed);
        assert!(!parsed.accounting_complete);
    }
    let mut changed = receipt(&stream("12", "4"), "");
    changed.termination = Termination::Unknown;
    assert!(
        !decode_receipt(&binding(), &changed)
            .unwrap()
            .accounting_complete
    );
    let mut changed = receipt(&stream("12", "4"), "");
    changed.stdin_delivered = false;
    assert!(
        !decode_receipt(&binding(), &changed)
            .unwrap()
            .accounting_complete
    );
}

#[test]
fn terminal_overflow_duplicate_and_cross_session_records_are_rejected() {
    let mut wrong_scope = receipt(&stream("12", "4"), "");
    wrong_scope.teardown_scope = TeardownScope::OwnedProcessGroup;
    assert!(
        !decode_receipt(&binding(), &wrong_scope)
            .unwrap()
            .accounting_complete
    );
    assert!(decode_receipt(
        &binding(),
        &receipt(&stream(&u64::MAX.to_string(), "1"), "")
    )
    .is_err());
    let doubled = format!(
        "{}{{\"type\":\"turn.completed\",\"usage\":{{\"input_tokens\":1,\"output_tokens\":1}}}}\n",
        stream("12", "4")
    );
    assert!(decode_receipt(&binding(), &receipt(&doubled, "")).is_err());
    let cross = stream("12", "4").replace(
        "\"turn.completed\"",
        "\"turn.completed\",\"thread_id\":\"different-session\"",
    );
    assert!(decode_receipt(&binding(), &receipt(&cross, "")).is_err());
}

#[cfg(unix)]
#[test]
fn help_probe_and_launch_plan_do_not_grant_live_execution_or_read_ambient_auth() {
    use harness_adapters::live_codex::{
        CodexInstalledProbe, CodexLaunchOptions, CodexLaunchPlan, LiveBlocker,
    };
    use harness_application::native_process::CapabilityReport;
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let executable = temp.path().join("codex-probe-fixture");
    std::fs::write(&executable, "#!/bin/sh\nif [ \"$1\" = --version ]; then printf 'codex-cli 0.172.0-alpha.2\\n'; elif [ \"$1\" = exec ] && [ \"$2\" = --help ]; then printf '%s\\n' '--json --ignore-user-config --ephemeral --sandbox workspace-write --cd --skip-git-repo-check --color --model'; else exit 91; fi\n").unwrap();
    std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
    let probe = CodexInstalledProbe::inspect(&executable).unwrap();
    assert!(probe.grammar_supported());
    assert!(!probe.live_verified());
    let capability = CapabilityReport {
        profile: IsolationProfile::Restricted,
        available: true,
        os: "fixture".into(),
        backend: "not-live".into(),
        detail_code: "fixture".into(),
        protects_control_state: true,
        contains_descendants: true,
    };
    let options = || CodexLaunchOptions {
        model: "explicit-model".into(),
        reasoning_effort: None,
        auth_profile: "project-profile".into(),
        workspace: temp.path().to_path_buf(),
        prompt: b"private prompt not in argv".to_vec(),
        deadline_unix_ms: 123,
        cancellation: ProcessCancellation::default(),
    };
    let plan = CodexLaunchPlan::prepare(&probe, options(), &capability).unwrap();
    assert!(plan
        .blockers()
        .contains(&LiveBlocker::AuthenticatedTransportUnavailable));
    assert!(plan
        .blockers()
        .contains(&LiveBlocker::RestrictedNetworkEgressUnavailable));
    assert!(plan
        .arguments()
        .iter()
        .all(|arg| !arg.contains("private prompt")));
    assert!(plan
        .arguments()
        .iter()
        .all(|arg| !arg.contains("dangerously")));
    assert!(plan.into_spawn_request().is_err());
    let mut invalid = options();
    invalid.model = "--unsafe-model".into();
    assert!(CodexLaunchPlan::prepare(&probe, invalid, &capability).is_err());
}
