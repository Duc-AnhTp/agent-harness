use harness_adapters::engine_protocol::{
    AccountingScope, DecoderLimits, EngineKind, FixtureEngine, FixtureFrame, FixtureScript,
    StreamDecoder, UsageLedger, WatchCancellation,
};
use harness_application::execution::{
    CancellationSignal, Capability, CapabilitySnapshot, CapabilitySource, CompletionStatus,
    EngineSelection, ExecutionEvent, ExecutionRequest, NativeSession, SessionScope, Support,
    Termination, UsageMode, UsageSample,
};
use harness_domain::policy::Role;
use harness_domain::{
    AttemptId, Digest, EffectCertainty, EngineId, ExecutionScope, FailureCause, ProjectId,
    RecoveryAction, RunId, StepExecutionId, TaskId,
};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

const ENGINES: [EngineKind; 3] = [EngineKind::Codex, EngineKind::Claude, EngineKind::Agy];

fn fixture(kind: EngineKind, scenario: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/engines")
        .join(kind.id())
        .join(format!("{scenario}.ndjson"));
    std::fs::read_to_string(path).expect("checked-in synthetic fixture")
}

fn feed(kind: EngineKind, text: &str) -> (StreamDecoder, Vec<ExecutionEvent>) {
    let mut decoder = StreamDecoder::new(kind, "fixture-invocation", 0);
    let mut events = Vec::new();
    for line in text.lines() {
        events.extend(
            decoder
                .stdout_line(line)
                .expect("valid synthetic protocol record"),
        );
    }
    (decoder, events)
}

fn session_scope(kind: EngineKind) -> SessionScope {
    SessionScope {
        engine_id: EngineId::new(kind.id()).unwrap(),
        engine_version: "synthetic-protocol-v1".into(),
        auth_profile: "fixture-auth".into(),
        project_id: ProjectId::new("project").unwrap(),
        workspace_id: "fixture-workspace".into(),
        role: Role::Builder,
        policy_digest: Digest::new("1".repeat(64)).unwrap(),
    }
}

fn request(kind: EngineKind, deadline: Instant) -> ExecutionRequest {
    let session_scope = session_scope(kind);
    ExecutionRequest {
        scope: ExecutionScope::new(
            ProjectId::new("project").unwrap(),
            TaskId::new("task").unwrap(),
            1,
            RunId::new("run").unwrap(),
            StepExecutionId::new("step").unwrap(),
            AttemptId::new("attempt").unwrap(),
        )
        .unwrap(),
        selection: EngineSelection {
            engine_id: EngineId::new(kind.id()).unwrap(),
            model: None,
            reasoning_effort: None,
            auth_profile: "fixture-auth".into(),
        },
        session_scope,
        resume: None,
        prompt: "synthetic fixture only".into(),
        deadline,
        cancellation: Arc::new(WatchCancellation::new()),
    }
}

#[test]
fn all_engines_decode_completion_and_usage_without_quality_authority() {
    for kind in ENGINES {
        let (decoder, events) = feed(kind, &fixture(kind, "success"));
        let usages: Vec<_> = events
            .iter()
            .filter_map(|event| match event {
                ExecutionEvent::Usage(usage) => Some(usage),
                _ => None,
            })
            .collect();
        assert_eq!(
            usages.len(),
            1,
            "step/main-loop counters must not be double-counted"
        );
        assert_eq!(usages[0].input_tokens, Some(112));
        assert_eq!(usages[0].output_tokens, Some(7));
        let outcome = decoder.finish(Some(0), Termination::Confirmed);
        assert_eq!(outcome.status, CompletionStatus::Completed, "{kind:?}");
        assert!(outcome.failure.is_none());
        // No candidate, VerifiedEvidence or AcceptanceDecision is produced.
    }
}

#[test]
fn all_engines_reject_denials_even_with_zero_exit() {
    for kind in ENGINES {
        let (mut decoder, _) = feed(kind, &fixture(kind, "denied"));
        if kind == EngineKind::Agy {
            decoder
                .stderr_line("soft-denied: synthetic command requires approval")
                .unwrap();
        }
        let outcome = decoder.finish(Some(0), Termination::Confirmed);
        assert_eq!(outcome.status, CompletionStatus::Denied, "{kind:?}");
        assert_eq!(
            outcome.failure.unwrap().recovery_action(),
            RecoveryAction::Reconcile
        );
    }
}

#[test]
fn all_engines_preserve_quota_failure_and_uncertain_effects() {
    for kind in ENGINES {
        let (decoder, _) = feed(kind, &fixture(kind, "quota"));
        let outcome = decoder.finish(Some(0), Termination::Confirmed);
        assert_eq!(outcome.status, CompletionStatus::QuotaLimited, "{kind:?}");
        let failure = outcome.failure.unwrap();
        assert_eq!(failure.cause(), FailureCause::Quota);
        assert_eq!(failure.certainty(), EffectCertainty::Unknown);
    }
}

#[test]
fn malformed_and_truncated_output_never_becomes_completion() {
    for kind in ENGINES {
        let first = fixture(kind, "success").lines().next().unwrap().to_owned();
        let mut decoder = StreamDecoder::new(kind, "fixture-invocation", 0);
        decoder.stdout_line(&first).unwrap();
        assert!(decoder.stdout_line("{broken JSON").is_err());
        assert!(
            decoder.stdout_line(&first).is_err(),
            "failure must be sticky"
        );
        assert_eq!(
            decoder.finish(Some(0), Termination::Confirmed).status,
            CompletionStatus::ProtocolError
        );
        let mut truncated = StreamDecoder::new(kind, "fixture-invocation", 0);
        truncated.stdout_line(&first).unwrap();
        assert_eq!(
            truncated.finish(Some(0), Termination::Confirmed).status,
            CompletionStatus::ProtocolError
        );
    }
}

#[test]
fn process_and_protocol_completion_are_both_required() {
    for kind in ENGINES {
        let (decoder, _) = feed(kind, &fixture(kind, "success"));
        assert_eq!(
            decoder.finish(Some(7), Termination::Confirmed).status,
            CompletionStatus::Failed
        );
        let (decoder, _) = feed(kind, &fixture(kind, "success"));
        let outcome = decoder.finish(Some(0), Termination::Unknown);
        assert_eq!(outcome.status, CompletionStatus::Failed);
        assert_eq!(
            outcome.failure.unwrap().certainty(),
            EffectCertainty::Unknown
        );
    }
}

#[test]
fn decoder_enforces_line_total_and_record_limits() {
    for kind in ENGINES {
        for limits in [
            DecoderLimits {
                max_line_bytes: 4,
                max_total_bytes: 100_000,
                max_records: 10,
            },
            DecoderLimits {
                max_line_bytes: 100_000,
                max_total_bytes: 4,
                max_records: 10,
            },
            DecoderLimits {
                max_line_bytes: 100_000,
                max_total_bytes: 100_000,
                max_records: 0,
            },
        ] {
            let mut decoder = StreamDecoder::with_limits(kind, "fixture", 0, limits);
            assert!(decoder
                .stdout_line(fixture(kind, "success").lines().next().unwrap())
                .is_err());
            assert_eq!(
                decoder.finish(Some(0), Termination::Confirmed).status,
                CompletionStatus::ProtocolError
            );
        }
    }
}

#[test]
fn resume_rejects_every_changed_authority_or_workspace_boundary() {
    for kind in ENGINES {
        let expected = session_scope(kind);
        let session = NativeSession {
            id: format!("{}-fixture-session", kind.id()),
            scope: expected.clone(),
        };
        session.validate_resume(&expected).unwrap();
        let mut variations = Vec::new();
        let mut altered = expected.clone();
        altered.auth_profile = "other-auth".into();
        variations.push(altered);
        let mut altered = expected.clone();
        altered.workspace_id = "other-workspace".into();
        variations.push(altered);
        let mut altered = expected.clone();
        altered.project_id = ProjectId::new("other-project").unwrap();
        variations.push(altered);
        let mut altered = expected.clone();
        altered.role = Role::Evaluator;
        variations.push(altered);
        let mut altered = expected.clone();
        altered.engine_id = EngineId::new("other-engine").unwrap();
        variations.push(altered);
        let mut altered = expected.clone();
        altered.engine_version = "other-version".into();
        variations.push(altered);
        let mut altered = expected.clone();
        altered.policy_digest = Digest::new("2".repeat(64)).unwrap();
        variations.push(altered);
        for variation in variations {
            assert!(session.validate_resume(&variation).is_err());
        }
        let mut decoder = StreamDecoder::new(kind, "resume-invocation", 0);
        decoder.expect_session("wrong-session").unwrap();
        assert!(decoder
            .stdout_line(fixture(kind, "success").lines().next().unwrap())
            .is_err());
    }
}

#[test]
fn agy_unknown_stderr_fails_closed_until_a_live_grammar_is_probed() {
    let (mut decoder, _) = feed(EngineKind::Agy, &fixture(EngineKind::Agy, "success"));
    decoder
        .stderr_line("unclassified future diagnostic")
        .unwrap();
    assert_eq!(
        decoder.finish(Some(0), Termination::Confirmed).status,
        CompletionStatus::ProtocolError
    );
}

#[test]
fn claude_main_loop_usage_is_not_falsely_reported_as_total_usage() {
    let text = fixture(EngineKind::Claude, "success");
    let mut records: Vec<serde_json::Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    records[1].as_object_mut().unwrap().remove("modelUsage");
    let mut decoder = StreamDecoder::new(EngineKind::Claude, "invocation", 0);
    let mut unknown = false;
    for record in records {
        for event in decoder.stdout_line(&record.to_string()).unwrap() {
            if let ExecutionEvent::Usage(sample) = event {
                unknown = sample.input_tokens.is_none() && sample.output_tokens.is_none();
            }
        }
    }
    assert!(unknown);
}

fn sample(key: &str, input: Option<u64>, output: Option<u64>) -> UsageSample {
    UsageSample {
        event_key: key.into(),
        session_id: "session".into(),
        epoch: 0,
        mode: UsageMode::SessionCumulative,
        input_tokens: input,
        output_tokens: output,
    }
}

fn accounting_scope() -> AccountingScope {
    AccountingScope {
        engine_id: EngineId::new("fixture-engine").unwrap(),
        auth_profile: "fixture-profile".into(),
        project_id: ProjectId::new("fixture-project").unwrap(),
    }
}

#[test]
fn cumulative_usage_is_differenced_and_replays_are_idempotent() {
    let mut ledger = UsageLedger::default();
    ledger
        .register_fresh(
            &accounting_scope(),
            "session",
            0,
            UsageMode::SessionCumulative,
        )
        .unwrap();
    assert_eq!(
        ledger
            .apply(&accounting_scope(), &sample("first", Some(112), Some(7)))
            .unwrap()
            .input_tokens,
        Some(112)
    );
    let second = sample("second", Some(138), Some(10));
    let delta = ledger.apply(&accounting_scope(), &second).unwrap();
    assert_eq!(
        (delta.input_tokens, delta.output_tokens),
        (Some(26), Some(3))
    );
    assert!(
        ledger
            .apply(&accounting_scope(), &second)
            .unwrap()
            .duplicate
    );
    assert!(ledger
        .apply(&accounting_scope(), &sample("second", Some(140), Some(10)))
        .is_err());
}

#[test]
fn rejected_usage_records_do_not_advance_counters_or_consume_identity() {
    let mut ledger = UsageLedger::default();
    ledger
        .restore_baseline(
            &accounting_scope(),
            "session",
            0,
            UsageMode::SessionCumulative,
            Some(100),
            Some(10),
        )
        .unwrap();
    assert!(ledger
        .apply(&accounting_scope(), &sample("next", Some(120), Some(9)))
        .is_err());
    let delta = ledger
        .apply(&accounting_scope(), &sample("next", Some(120), Some(15)))
        .unwrap();
    assert_eq!(
        (delta.input_tokens, delta.output_tokens),
        (Some(20), Some(5))
    );
}

#[test]
fn restored_and_unknown_baselines_do_not_reset_session_budget() {
    let mut restored = UsageLedger::default();
    restored
        .restore_baseline(
            &accounting_scope(),
            "session",
            0,
            UsageMode::SessionCumulative,
            Some(100),
            Some(10),
        )
        .unwrap();
    assert_eq!(
        restored
            .apply(
                &accounting_scope(),
                &sample("restored", Some(125), Some(15))
            )
            .unwrap()
            .input_tokens,
        Some(25)
    );
    let mut unknown = UsageLedger::default();
    unknown
        .restore_baseline(
            &accounting_scope(),
            "session",
            0,
            UsageMode::SessionCumulative,
            None,
            None,
        )
        .unwrap();
    assert!(unknown
        .apply(&accounting_scope(), &sample("unknown", Some(125), Some(15)))
        .is_err());
    assert_eq!(
        unknown
            .apply(&accounting_scope(), &sample("missing", None, None))
            .unwrap()
            .input_tokens,
        None
    );
    assert!(UsageLedger::default()
        .apply(
            &accounting_scope(),
            &sample("unregistered", Some(1), Some(1))
        )
        .is_err());
}

#[test]
fn delta_accounting_requires_stable_identity_and_cannot_mix_modes() {
    let mut ledger = UsageLedger::default();
    ledger
        .register_fresh(&accounting_scope(), "session", 0, UsageMode::TurnDelta)
        .unwrap();
    let mut item = sample("turn", Some(12), Some(3));
    assert!(ledger.apply(&accounting_scope(), &item).is_err());
    item.mode = UsageMode::TurnDelta;
    assert_eq!(
        ledger
            .apply(&accounting_scope(), &item)
            .unwrap()
            .input_tokens,
        Some(12)
    );
    assert!(ledger.apply(&accounting_scope(), &item).unwrap().duplicate);
}

#[test]
fn documentation_or_fixture_support_cannot_enable_live_execution() {
    let mut snapshot = CapabilitySnapshot {
        engine_id: EngineId::new("codex").unwrap(),
        engine_version: Some("fixture-version".into()),
        source: CapabilitySource::OfflineFixture,
        capabilities: BTreeMap::from([(Capability::EventStream, Support::Supported)]),
    };
    assert!(snapshot.require_live(&[Capability::EventStream]).is_err());
    snapshot.source = CapabilitySource::LiveProbe;
    assert!(snapshot.require_live(&[Capability::EventStream]).is_ok());
    assert!(snapshot.require_live(&[Capability::Quota]).is_err());
}

#[tokio::test]
async fn bounded_stream_finish_drains_instead_of_deadlocking() {
    for kind in ENGINES {
        let mut script = FixtureScript::stdout(&fixture(kind, "success"));
        script.channel_capacity = 1;
        let engine = FixtureEngine::new(kind, script);
        let handle = engine
            .start_fixture(request(kind, Instant::now() + Duration::from_secs(2)))
            .await
            .unwrap();
        let outcome = tokio::time::timeout(Duration::from_secs(1), handle.finish())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(outcome.status, CompletionStatus::Completed);
        assert_eq!(engine.active_producers(), 0);
    }
}

fn blocked_script(kind: EngineKind) -> FixtureScript {
    let mut script = FixtureScript::stdout(&fixture(kind, "success"));
    script
        .frames
        .insert(1, FixtureFrame::Delay(Duration::from_secs(10)));
    script
}

#[tokio::test]
async fn cancellation_is_confirmed_before_the_terminal_outcome() {
    for kind in ENGINES {
        let engine = FixtureEngine::new(kind, blocked_script(kind));
        let mut handle = engine
            .start_fixture(request(kind, Instant::now() + Duration::from_secs(2)))
            .await
            .unwrap();
        assert!(matches!(
            handle.next_event().await.unwrap(),
            Some(ExecutionEvent::Started { .. })
        ));
        assert_eq!(engine.active_producers(), 1);
        handle.request_cancel();
        let outcome = tokio::time::timeout(Duration::from_secs(1), handle.finish())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(outcome.status, CompletionStatus::Cancelled);
        assert_eq!(outcome.termination, Termination::Confirmed);
        assert_eq!(engine.active_producers(), 0);
    }
}

#[tokio::test]
async fn deadlines_interrupt_a_stalled_producer() {
    for kind in ENGINES {
        let engine = FixtureEngine::new(kind, blocked_script(kind));
        let handle = engine
            .start_fixture(request(kind, Instant::now() + Duration::from_millis(50)))
            .await
            .unwrap();
        let outcome = tokio::time::timeout(Duration::from_secs(1), handle.finish())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(outcome.status, CompletionStatus::TimedOut);
        assert_eq!(engine.active_producers(), 0);
    }
}

#[tokio::test]
async fn preflight_stop_requests_never_start_a_producer() {
    for kind in ENGINES {
        let engine = FixtureEngine::new(kind, blocked_script(kind));
        let cancelled = request(kind, Instant::now() + Duration::from_secs(1));
        cancelled.cancellation.request_cancel();
        assert!(engine.start_fixture(cancelled).await.is_err());
        let expired = request(kind, Instant::now() - Duration::from_secs(1));
        assert!(engine.start_fixture(expired).await.is_err());
        assert_eq!(engine.active_producers(), 0);
    }
}

#[tokio::test]
async fn terminal_event_is_emitted_once_and_finish_remains_available() {
    let kind = EngineKind::Claude;
    let engine = FixtureEngine::new(kind, FixtureScript::stdout(&fixture(kind, "success")));
    let mut handle = engine
        .start_fixture(request(kind, Instant::now() + Duration::from_secs(2)))
        .await
        .unwrap();
    let mut terminals = 0;
    while let Some(event) = handle.next_event().await.unwrap() {
        if matches!(event, ExecutionEvent::Terminal(_)) {
            terminals += 1;
        }
    }
    assert_eq!(terminals, 1);
    assert!(handle.next_event().await.unwrap().is_none());
    assert_eq!(
        handle.finish().await.unwrap().status,
        CompletionStatus::Completed
    );
}

#[tokio::test]
async fn a_cancellation_before_subscription_is_not_lost() {
    let signal = WatchCancellation::new();
    signal.request_cancel();
    tokio::time::timeout(Duration::from_millis(100), signal.cancelled())
        .await
        .unwrap();
}

#[tokio::test]
async fn finishing_successfully_does_not_cancel_the_callers_signal() {
    let kind = EngineKind::Codex;
    let engine = FixtureEngine::new(kind, FixtureScript::stdout(&fixture(kind, "success")));
    let request = request(kind, Instant::now() + Duration::from_secs(1));
    let signal = Arc::clone(&request.cancellation);
    engine
        .start_fixture(request)
        .await
        .unwrap()
        .finish()
        .await
        .unwrap();
    assert!(!signal.is_cancelled());
}

#[tokio::test]
async fn dropping_a_pending_next_event_future_does_not_lose_the_session() {
    let kind = EngineKind::Codex;
    let mut script = FixtureScript::stdout(&fixture(kind, "success"));
    script
        .frames
        .insert(0, FixtureFrame::Delay(Duration::from_millis(20)));
    let engine = FixtureEngine::new(kind, script);
    let mut handle = engine
        .start_fixture(request(kind, Instant::now() + Duration::from_secs(1)))
        .await
        .unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(1), handle.next_event())
            .await
            .is_err()
    );
    assert_eq!(
        handle.finish().await.unwrap().status,
        CompletionStatus::Completed
    );
    assert_eq!(engine.active_producers(), 0);
}

#[test]
fn late_activity_and_malformed_security_fields_cannot_hide_behind_prior_success() {
    let (mut codex, _) = feed(EngineKind::Codex, &fixture(EngineKind::Codex, "success"));
    assert!(codex
        .stdout_line(r#"{"type":"turn.completed","usage":{"input_tokens":112,"output_tokens":7}}"#)
        .is_err());
    assert_eq!(
        codex.finish(Some(0), Termination::Confirmed).status,
        CompletionStatus::ProtocolError
    );
    let mut claude = StreamDecoder::new(EngineKind::Claude, "invocation", 0);
    claude
        .stdout_line(r#"{"type":"system","subtype":"init","session_id":"fixture"}"#)
        .unwrap();
    assert!(claude.stdout_line(r#"{"type":"result","subtype":"success","is_error":false,"permission_denials":"malformed"}"#).is_err());
    assert_eq!(
        claude.finish(Some(0), Termination::Confirmed).status,
        CompletionStatus::ProtocolError
    );
}

#[test]
fn malformed_claude_identity_cannot_be_treated_as_absent() {
    let mut decoder = StreamDecoder::new(EngineKind::Claude, "qa", 0);
    decoder
        .stdout_line(r#"{"type":"system","subtype":"init","session_id":"session"}"#)
        .unwrap();
    assert!(decoder
        .stdout_line(r#"{"type":"result","subtype":"success","is_error":false,"session_id":42}"#)
        .is_err());
    assert_eq!(
        decoder.finish(Some(0), Termination::Confirmed).status,
        CompletionStatus::ProtocolError
    );
}
#[test]
fn agy_success_with_unknown_error_is_not_completed() {
    let mut decoder = StreamDecoder::new(EngineKind::Agy, "qa", 0);
    decoder
        .stdout_line(r#"{"event":"init","conversation_id":"s"}"#)
        .unwrap();
    assert!(decoder.stdout_line(r#"{"event":"result","result":{"conversation_id":"s","status":"SUCCESS","error":{"code":"unrecognized"}}}"#).is_err());
    assert_eq!(
        decoder.finish(Some(0), Termination::Confirmed).status,
        CompletionStatus::ProtocolError
    );
}
#[test]
fn conflicting_terminal_records_and_stderr_prose_are_not_completion() {
    for kind in ENGINES {
        let (mut decoder, _) = feed(kind, &fixture(kind, "success"));
        let terminal = fixture(kind, "success")
            .lines()
            .find(|line| {
                line.contains("turn.completed")
                    || line.contains("\"result\"") && !line.contains("task_notification")
            })
            .unwrap()
            .to_owned();
        assert!(decoder.stdout_line(&terminal).is_err());
        assert_ne!(
            decoder.finish(Some(0), Termination::Confirmed).status,
            CompletionStatus::Completed
        );
        let (mut decoder, _) = feed(kind, &fixture(kind, "success"));
        decoder
            .stderr_line("example documentation: permission denied is a possible error")
            .unwrap();
        assert_eq!(
            decoder.finish(Some(0), Termination::Confirmed).status,
            CompletionStatus::ProtocolError
        );
    }
}

#[test]
fn accounting_scope_separates_identical_native_sessions_and_event_ids() {
    let mut ledger = UsageLedger::default();
    let first = accounting_scope();
    let mut second = first.clone();
    second.auth_profile = "different-profile".into();
    ledger
        .register_fresh(&first, "session", 0, UsageMode::SessionCumulative)
        .unwrap();
    ledger
        .register_fresh(&second, "session", 0, UsageMode::SessionCumulative)
        .unwrap();
    let first_delta = ledger
        .apply(&first, &sample("event", Some(20), Some(2)))
        .unwrap();
    let second_delta = ledger
        .apply(&second, &sample("event", Some(40), Some(4)))
        .unwrap();
    assert_eq!(first_delta.input_tokens, Some(20));
    assert_eq!(second_delta.input_tokens, Some(40));
    assert!(
        ledger
            .apply(&first, &sample("event", Some(20), Some(2)))
            .unwrap()
            .duplicate
    );
}

#[test]
fn codex_error_cannot_be_overwritten_by_success() {
    let mut decoder = StreamDecoder::new(EngineKind::Codex, "fixture-error", 0);
    for line in [
        r#"{"type":"thread.started","thread_id":"fixture-session"}"#,
        r#"{"type":"turn.started"}"#,
        r#"{"type":"error","message":"unclassified engine error"}"#,
    ] {
        decoder.stdout_line(line).unwrap();
    }
    assert!(decoder
        .stdout_line(r#"{"type":"turn.completed","usage":{"input_tokens":10,"output_tokens":2}}"#)
        .is_err());
    let outcome = decoder.finish(Some(0), Termination::Confirmed);
    assert_eq!(outcome.status, CompletionStatus::ProtocolError);
    assert!(outcome.failure.is_some());
}
