use harness_adapters::{records::digest_bytes, sqlite::SqliteStore, synthetic};
use harness_application::authorization::{
    AuthenticatedPrincipal, Authorizer, ExecutionBoundary, PolicyRepository,
};
use harness_application::execution::SessionScope;
use harness_application::native_journal::*;
use harness_application::persistence::{
    AttemptLease,
    BuilderLifecycleStore, BuilderStore,
    RunReader,
    RunRegistrationStore,
    VerificationLifecycleStore,
};
use harness_domain::{policy::Role, EngineId, PrincipalId};
use rusqlite::Connection;

// Redacted metadata fixtures for storage invariant tests. Real process tests
// obtain these bytes from the supervisor-backed stage and receipt codec implementations.
fn exited_fixture(op: &NativeOperationView, identity: &str) -> NativeObservationKind {
    let restricted = matches!(
        op.profile.as_str(),
        "restricted-sandbox" | "native-checker-isolated"
    );
    let bytes=serde_json::to_vec(&serde_json::json!({
        "schema_version":1,"operation":op.operation_id,"request_digest":op.request_digest.as_str(),
        "process_identity":identity,"profile":if restricted{"Restricted"}else{"ControlledFixture"},
        "exit_code":0,"termination":"Confirmed","teardown_scope":if restricted{"IsolatedPidNamespace"}else{"OwnedProcessGroup"},"stop_cause":"Exited",
        "stdout_sha256":digest_bytes(b"").unwrap().as_str(),"stdout_bytes":0,"stdout_truncated":false,
        "stderr_sha256":digest_bytes(b"").unwrap().as_str(),"stderr_bytes":0,"stderr_truncated":false,
        "stdin_delivered":true,"elapsed_ms":1,"leader_peak_rss_bytes":0
    })).unwrap();
    NativeObservationKind::Exited {
        process_identity: identity.into(),
        exit_code: Some(0),
        teardown_confirmed: true,
        receipt_digest: digest_bytes(&bytes).unwrap(),
        receipt_bytes: bytes,
    }
}

struct Fixture {
    directory: tempfile::TempDir,
    store: SqliteStore,
    principal: AuthenticatedPrincipal,
    lease: AttemptLease,
}
impl Fixture {
    async fn new(provider: bool) -> Self {
        let directory = match std::env::var_os("HARNESS_NATIVE_CRASH_PARENT") {
            Some(parent) => tempfile::tempdir_in(parent).unwrap(),
            None => tempfile::tempdir().unwrap(),
        };
        let store = SqliteStore::open(directory.path().join("state.db")).unwrap();
        let mut policy = synthetic::policy();
        policy.allowed_engines = vec![if provider { "codex" } else { "native-fixture" }.into()];
        policy.require_sandbox = provider;
        store.install_policy(policy).await.unwrap();
        let principal =
            AuthenticatedPrincipal::local_owner(PrincipalId::new("local-owner").unwrap());
        let scope = synthetic::scope("native-run", "native-attempt").unwrap();
        let v = store
            .create_run(
                &principal,
                synthetic::registration(&scope, synthetic::contract().unwrap()),
            )
            .await
            .unwrap();
        let g = Authorizer::new(&store)
            .authorize_attempt(
                &principal,
                scope,
                EngineId::new(if provider { "codex" } else { "native-fixture" }).unwrap(),
                100,
                if provider {
                    ExecutionBoundary::VerifiedSandbox
                } else {
                    ExecutionBoundary::UserProcess
                },
            )
            .await
            .unwrap();
        let lease = store.begin_attempt(g, v.revision, v.fence).await.unwrap();
        Self {
            directory,
            store,
            principal,
            lease,
        }
    }
    async fn intent(&self, provider: bool) -> NativeIntent {
        NativeIntent {
            operation_id: "op-1".into(),
            owner: NativeOwner::Builder(self.lease.clone()),
            binding: SessionScope {
                engine_id: EngineId::new(if provider { "codex" } else { "native-fixture" })
                    .unwrap(),
                engine_version: "test-v1".into(),
                auth_profile: "test-account".into(),
                project_id: self.lease.scope().project_id().clone(),
                workspace_id: "test-workspace".into(),
                role: Role::Builder,
                policy_digest: self
                    .store
                    .current_policy(self.lease.scope().project_id())
                    .await
                    .unwrap()
                    .digest,
            },
            request_digest: digest_bytes(b"request").unwrap(),
            workspace_digest: digest_bytes(b"workspace").unwrap(),
            profile: if provider {
                "restricted-sandbox"
            } else {
                "controlled-fixture"
            }
            .into(),
            model: Some("fixture-v1".into()),
            metering: if provider {
                NativeMetering::ProviderTokens
            } else {
                NativeMetering::UnmeteredFixture
            },
        }
    }
    async fn claimed(&self, provider: bool) {
        self.store
            .prepare_native(&self.principal, self.intent(provider).await)
            .await
            .unwrap();
        let permit = NativeDispatchPermit::claim(&self.store, &self.principal, "op-1")
            .await
            .unwrap();
        assert_eq!(permit.operation_id(), "op-1");
    }
    async fn observe(&self, id: &str, kind: NativeObservationKind) -> NativeOperationView {
        self.store
            .observe_native(
                &self.principal,
                "op-1",
                NativeObservation {
                    observation_id: id.into(),
                    kind,
                },
            )
            .await
            .unwrap()
    }
    async fn stopped(&self) {
        self.observe(
            "spawn",
            NativeObservationKind::Running {
                process_identity: "linux:boot:start:pgid".into(),
            },
        )
        .await;
        self.observe(
            "exit",
            exited_fixture(
                &self.store.load_native("op-1").await.unwrap(),
                "linux:boot:start:pgid",
            ),
        )
        .await;
    }
    fn receipt(
        &self,
        provider: bool,
        input: Option<u64>,
        output: Option<u64>,
        terminal: bool,
    ) -> NativeUsageReceipt {
        NativeUsageReceipt {
            source: if provider {
                "provider:codex-turn-v1"
            } else {
                "trusted-fixture-v1"
            }
            .into(),
            session_id: "native-session".into(),
            receipt_digest: digest_bytes(b"usage").unwrap(),
            input_tokens: input,
            output_tokens: output,
            terminal,
        }
    }
    fn db(&self) -> Connection {
        Connection::open(self.directory.path().join("state.db")).unwrap()
    }
}

#[tokio::test]
async fn native_intent_claim_and_terminal_survive_reopen_and_exact_replay() {
    let f = Fixture::new(false).await;
    f.claimed(false).await;
    f.stopped().await;
    f.observe(
        "effect",
        NativeObservationKind::Effect {
            effect_digest: digest_bytes(b"candidate").unwrap(),
            collector: "trusted-test-collector".into(),
        },
    )
    .await;
    let receipt = f.receipt(false, Some(0), Some(0), true);
    let v = f
        .observe("usage", NativeObservationKind::Usage(receipt.clone()))
        .await;
    assert_eq!(v.state, NativeState::TerminalConfirmed);
    assert!(v.usage_complete);
    assert_eq!(v.observed_tokens, Some(0));
    let reopened = SqliteStore::open(f.directory.path().join("state.db")).unwrap();
    assert!(NativeDispatchPermit::claim(&reopened, &f.principal, "op-1")
        .await
        .is_err());
    let replay = reopened
        .observe_native(
            &f.principal,
            "op-1",
            NativeObservation {
                observation_id: "usage".into(),
                kind: NativeObservationKind::Usage(receipt),
            },
        )
        .await
        .unwrap();
    assert_eq!(replay.observations, 4);
    assert_eq!(
        f.db()
            .query_row("SELECT count(*) FROM usage_events", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        1
    );
}

#[tokio::test]
async fn concurrent_claims_have_one_winner_and_failed_journal_rolls_back() {
    let f = Fixture::new(false).await;
    f.store
        .prepare_native(&f.principal, f.intent(false).await)
        .await
        .unwrap();
    let db = f.db();
    db.execute_batch("CREATE TRIGGER fail_native_claim BEFORE INSERT ON events WHEN NEW.event_type='native_claimed' BEGIN SELECT RAISE(ABORT,'injected'); END;").unwrap();
    assert!(NativeDispatchPermit::claim(&f.store, &f.principal, "op-1")
        .await
        .is_err());
    assert_eq!(
        f.store.load_native("op-1").await.unwrap().state,
        NativeState::Prepared
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM dispatch_claims", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    db.execute_batch("DROP TRIGGER fail_native_claim").unwrap();
    let second = SqliteStore::open(f.directory.path().join("state.db")).unwrap();
    let (a, b) = tokio::join!(
        NativeDispatchPermit::claim(&f.store, &f.principal, "op-1"),
        NativeDispatchPermit::claim(&second, &f.principal, "op-1")
    );
    assert_eq!(usize::from(a.is_ok()) + usize::from(b.is_ok()), 1);
}

#[tokio::test]
async fn lost_spawn_receipt_quarantines_and_never_allows_blind_retry() {
    let f = Fixture::new(false).await;
    f.claimed(false).await;
    f.observe(
        "lost-ack",
        NativeObservationKind::Unknown {
            reason: "controller restart before process receipt".into(),
        },
    )
    .await;
    let reopened = SqliteStore::open(f.directory.path().join("state.db")).unwrap();
    let v = reopened.load_native("op-1").await.unwrap();
    assert_eq!(v.state, NativeState::OutcomeUnknown);
    assert!(v.quarantined);
    assert!(NativeDispatchPermit::claim(&reopened, &f.principal, "op-1")
        .await
        .is_err());
    assert!(reopened
        .observe_native(
            &f.principal,
            "op-1",
            NativeObservation {
                observation_id: "invented-stop".into(),
                kind: NativeObservationKind::ReconciledStopped {
                    process_identity: "linux:invented:pid".into(),
                    receipt_digest: digest_bytes(b"untrusted").unwrap()
                }
            }
        )
        .await
        .is_err());
}

#[tokio::test]
async fn known_identity_reconciliation_requires_exact_process_and_preserves_usage_unknown() {
    let f = Fixture::new(true).await;
    f.claimed(true).await;
    f.observe(
        "spawn",
        NativeObservationKind::Running {
            process_identity: "linux:boot:start:pgid".into(),
        },
    )
    .await;
    f.observe(
        "lost-ack",
        NativeObservationKind::Unknown {
            reason: "lost controller acknowledgement".into(),
        },
    )
    .await;
    assert!(f
        .store
        .observe_native(
            &f.principal,
            "op-1",
            NativeObservation {
                observation_id: "wrong-stop".into(),
                kind: NativeObservationKind::ReconciledStopped {
                    process_identity: "linux:boot:other:pgid".into(),
                    receipt_digest: digest_bytes(b"stop").unwrap()
                }
            }
        )
        .await
        .is_err());
    let v = f
        .observe(
            "stop",
            NativeObservationKind::ReconciledStopped {
                process_identity: "linux:boot:start:pgid".into(),
                receipt_digest: digest_bytes(b"stop").unwrap(),
            },
        )
        .await;
    assert!(!v.quarantined);
    assert!(!v.usage_complete);
    let v = f
        .observe(
            "effect",
            NativeObservationKind::Effect {
                effect_digest: digest_bytes(b"candidate").unwrap(),
                collector: "trusted".into(),
            },
        )
        .await;
    assert_eq!(v.state, NativeState::EffectConfirmed);
    assert_eq!(v.observed_tokens, None);
    let v = f
        .observe(
            "known-usage",
            NativeObservationKind::Usage(f.receipt(true, Some(10), Some(2), true)),
        )
        .await;
    assert_eq!(v.state, NativeState::EffectConfirmed);
    assert!(v.usage_complete);
    assert_eq!(v.observed_tokens, Some(12));
    let db = f.db();
    assert_eq!(
        db.query_row("SELECT count(*) FROM artifacts", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        0,
        "inventory does not reconstruct the original exit receipt"
    );
    assert!(db
        .execute(
            "UPDATE native_operations SET state='terminal' WHERE operation_id='op-1'",
            []
        )
        .is_err());
    let (budget_state, observed): (String, i64) = db
        .query_row(
            "SELECT state,observed_tokens FROM budget_reservations",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(budget_state, "held");
    assert_eq!(observed, 12);
    let reopened = SqliteStore::open(f.directory.path().join("state.db")).unwrap();
    let v = reopened.load_native("op-1").await.unwrap();
    assert_eq!(v.state, NativeState::EffectConfirmed);
    assert!(v.usage_complete);
    assert_eq!(v.observed_tokens, Some(12));
}

#[tokio::test]
async fn provider_usage_missing_counter_overflow_and_replay_do_not_fabricate_zero() {
    let f = Fixture::new(true).await;
    f.claimed(true).await;
    f.stopped().await;
    f.observe(
        "effect",
        NativeObservationKind::Effect {
            effect_digest: digest_bytes(b"candidate").unwrap(),
            collector: "trusted".into(),
        },
    )
    .await;
    let partial = f
        .observe(
            "partial",
            NativeObservationKind::Usage(f.receipt(true, Some(10), None, true)),
        )
        .await;
    assert!(!partial.usage_complete);
    assert_eq!(partial.observed_tokens, Some(10));
    assert_ne!(partial.state, NativeState::TerminalConfirmed);
    assert!(f
        .store
        .observe_native(
            &f.principal,
            "op-1",
            NativeObservation {
                observation_id: "overflow".into(),
                kind: NativeObservationKind::Usage(f.receipt(true, Some(u64::MAX), Some(1), true))
            }
        )
        .await
        .is_err());
    let terminal = f
        .observe(
            "complete",
            NativeObservationKind::Usage(f.receipt(true, Some(180), Some(50), true)),
        )
        .await;
    assert_eq!(terminal.observed_tokens, Some(230));
    assert_eq!(terminal.state, NativeState::TerminalConfirmed);
    assert_eq!(
        f.store
            .load_run(f.lease.scope().run_id())
            .await
            .unwrap()
            .charged_tokens,
        230
    );
    assert!(f
        .store
        .observe_native(
            &f.principal,
            "op-1",
            NativeObservation {
                observation_id: "complete".into(),
                kind: NativeObservationKind::Usage(f.receipt(true, Some(181), Some(50), true))
            }
        )
        .await
        .is_err());
}

#[tokio::test]
async fn stale_policy_principal_and_bare_pid_fail_without_mutation() {
    let f = Fixture::new(false).await;
    f.claimed(false).await;
    let prior = f.store.load_native("op-1").await.unwrap().observations;
    assert!(f
        .store
        .observe_native(
            &f.principal,
            "op-1",
            NativeObservation {
                observation_id: "pid-only".into(),
                kind: NativeObservationKind::Running {
                    process_identity: "42".into()
                }
            }
        )
        .await
        .is_err());
    let impostor = AuthenticatedPrincipal::local_owner(PrincipalId::new("other-owner").unwrap());
    assert!(f
        .store
        .observe_native(
            &impostor,
            "op-1",
            NativeObservation {
                observation_id: "wrong-owner".into(),
                kind: NativeObservationKind::Unknown {
                    reason: "not authorized".into()
                }
            }
        )
        .await
        .is_err());
    let mut policy = synthetic::policy();
    policy.revision = 2;
    policy.allowed_engines = vec!["native-fixture".into()];
    f.store.install_policy(policy).await.unwrap();
    assert!(f
        .store
        .observe_native(
            &f.principal,
            "op-1",
            NativeObservation {
                observation_id: "stale".into(),
                kind: NativeObservationKind::Unknown {
                    reason: "policy rotated".into()
                }
            }
        )
        .await
        .is_err());
    assert_eq!(
        f.store.load_native("op-1").await.unwrap().observations,
        prior
    );
}

#[tokio::test]
async fn continuation_is_model_scope_and_expiry_bound_without_minting_spawn_authority() {
    let f = Fixture::new(false).await;
    f.claimed(false).await;
    f.stopped().await;
    f.observe(
        "usage",
        NativeObservationKind::Usage(f.receipt(false, Some(0), Some(0), true)),
    )
    .await;
    let op = f.store.load_native("op-1").await.unwrap();
    let binding = ContinuationBinding {
        engine: "native-fixture".into(),
        model: "fixture-v1".into(),
        auth_profile: "test-account".into(),
        session_id: "native-session".into(),
        workspace_digest: op.workspace_digest.clone(),
        policy_digest: op.policy_digest.clone(),
        revision: op.revision,
        fence: op.fence,
    };
    let wrong = ContinuationBinding {
        model: "wrong-model".into(),
        ..binding.clone()
    };
    assert!(f
        .store
        .issue_continuation(
            &f.principal,
            ContinuationGrantRequest {
                grant_id: "wrong".into(),
                operation_id: "op-1".into(),
                binding: wrong,
                expires_at_unix_ms: 1001
            },
            1000
        )
        .await
        .is_err());
    f.store
        .issue_continuation(
            &f.principal,
            ContinuationGrantRequest {
                grant_id: "continue".into(),
                operation_id: "op-1".into(),
                binding: binding.clone(),
                expires_at_unix_ms: 2000,
            },
            1000,
        )
        .await
        .unwrap();
    let changed = ContinuationBinding {
        workspace_digest: digest_bytes(b"other workspace").unwrap(),
        ..binding.clone()
    };
    assert!(f
        .store
        .claim_continuation(&f.principal, "continue", changed, 1100)
        .await
        .is_err());
    let claim = f
        .store
        .claim_continuation(&f.principal, "continue", binding.clone(), 1100)
        .await
        .unwrap();
    assert_eq!(claim.binding, binding);
    assert!(f
        .store
        .claim_continuation(&f.principal, "continue", binding.clone(), 1101)
        .await
        .is_err());
    assert!(NativeDispatchPermit::claim(&f.store, &f.principal, "op-1")
        .await
        .is_err());
    f.store
        .issue_continuation(
            &f.principal,
            ContinuationGrantRequest {
                grant_id: "expired".into(),
                operation_id: "op-1".into(),
                binding: binding.clone(),
                expires_at_unix_ms: 1200,
            },
            1100,
        )
        .await
        .unwrap();
    assert!(f
        .store
        .claim_continuation(&f.principal, "expired", binding, 1200)
        .await
        .is_err());
}

#[tokio::test]
async fn observation_rollback_keeps_receipt_ledger_and_projection_atomic() {
    let f = Fixture::new(false).await;
    f.claimed(false).await;
    f.stopped().await;
    let db = f.db();
    db.execute_batch("CREATE TRIGGER fail_native_observed BEFORE INSERT ON events WHEN NEW.event_type='native_observed' BEGIN SELECT RAISE(ABORT,'injected observation journal failure'); END;").unwrap();
    let receipt = f.receipt(false, Some(0), Some(0), true);
    assert!(f
        .store
        .observe_native(
            &f.principal,
            "op-1",
            NativeObservation {
                observation_id: "usage".into(),
                kind: NativeObservationKind::Usage(receipt.clone())
            }
        )
        .await
        .is_err());
    assert_eq!(
        db.query_row("SELECT count(*) FROM usage_events", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert!(!f.store.load_native("op-1").await.unwrap().usage_complete);
    db.execute_batch("DROP TRIGGER fail_native_observed")
        .unwrap();
    f.observe("usage", NativeObservationKind::Usage(receipt))
        .await;
    assert_eq!(
        db.query_row("SELECT count(*) FROM usage_events", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
}

#[tokio::test]
async fn sql_guards_prevent_native_settlement_and_candidate_before_proofs() {
    let f = Fixture::new(false).await;
    f.claimed(false).await;
    let db = f.db();
    db.pragma_update(None, "foreign_keys", true).unwrap();
    db.pragma_update(None, "recursive_triggers", true).unwrap();
    assert!(db.execute("UPDATE budget_reservations SET state='settled',observed_tokens=0 WHERE attempt_id='native-attempt'",[]).is_err());
    assert!(db.execute("UPDATE native_operations SET state='terminal',teardown_confirmed=1,usage_complete=1,observed_tokens=0 WHERE operation_id='op-1'",[]).is_err());
    assert_eq!(
        f.store.load_native("op-1").await.unwrap().state,
        NativeState::Claimed
    );
    assert!(db.execute("DELETE FROM native_operations", []).is_err());
}

#[tokio::test]
#[ignore = "invoked by abrupt_exit_reopens_native_claim_boundaries"]
async fn native_crash_helper() {
    let stage = std::env::var("HARNESS_NATIVE_CRASH_STAGE").unwrap();
    let f = Fixture::new(false).await;
    f.store
        .prepare_native(&f.principal, f.intent(false).await)
        .await
        .unwrap();
    if stage != "prepared" {
        let _permit = NativeDispatchPermit::claim(&f.store, &f.principal, "op-1")
            .await
            .unwrap();
    }
    if stage == "running" || stage == "terminal" {
        f.observe(
            "spawn",
            NativeObservationKind::Running {
                process_identity: "linux:boot:start:pgid".into(),
            },
        )
        .await;
    }
    if stage == "terminal" {
        f.observe(
            "exit",
            exited_fixture(
                &f.store.load_native("op-1").await.unwrap(),
                "linux:boot:start:pgid",
            ),
        )
        .await;
        f.observe(
            "effect",
            NativeObservationKind::Effect {
                effect_digest: digest_bytes(b"candidate").unwrap(),
                collector: "trusted".into(),
            },
        )
        .await;
        f.observe(
            "usage",
            NativeObservationKind::Usage(f.receipt(false, Some(0), Some(0), true)),
        )
        .await;
    }
    std::fs::write(
        std::env::var_os("HARNESS_NATIVE_CRASH_PATH").unwrap(),
        f.directory.path().join("state.db").to_str().unwrap(),
    )
    .unwrap();
    // Abrupt process exit: no async/runtime or store/TempDir destructors run.
    std::process::exit(73);
}

#[tokio::test]
async fn abrupt_exit_reopens_native_claim_boundaries() {
    for (stage, expected) in [
        ("prepared", NativeState::Prepared),
        ("claimed", NativeState::Claimed),
        ("running", NativeState::RunningObserved),
        ("terminal", NativeState::TerminalConfirmed),
    ] {
        let parent = tempfile::tempdir().unwrap();
        let marker = parent.path().join("database-path");
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "native_crash_helper", "--nocapture"])
            .env("HARNESS_NATIVE_CRASH_PARENT", parent.path())
            .env("HARNESS_NATIVE_CRASH_STAGE", stage)
            .env("HARNESS_NATIVE_CRASH_PATH", &marker)
            .output()
            .unwrap();
        assert_eq!(
            result.status.code(),
            Some(73),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let path = std::fs::read_to_string(marker).unwrap();
        let store = SqliteStore::open(path).unwrap();
        let op = store.load_native("op-1").await.unwrap();
        assert_eq!(op.state, expected);
        let principal =
            AuthenticatedPrincipal::local_owner(PrincipalId::new("local-owner").unwrap());
        if stage == "prepared" {
            assert!(NativeDispatchPermit::claim(&store, &principal, "op-1")
                .await
                .is_ok());
        } else {
            assert!(NativeDispatchPermit::claim(&store, &principal, "op-1")
                .await
                .is_err());
        }
        if stage == "claimed" || stage == "running" {
            let unknown = store
                .observe_native(
                    &principal,
                    "op-1",
                    NativeObservation {
                        observation_id: "controller-restart".into(),
                        kind: NativeObservationKind::Unknown {
                            reason: "controller restarted before terminal receipt".into(),
                        },
                    },
                )
                .await
                .unwrap();
            assert!(unknown.quarantined);
            assert_eq!(unknown.state, NativeState::OutcomeUnknown);
        }
    }
}

#[tokio::test]
async fn unresolved_native_operation_blocks_generic_failure_and_owner_replacement() {
    use harness_application::persistence::{PersistedRunState, StoreError};
    use harness_domain::{EffectCertainty, Failure, FailureCause};

    let f = Fixture::new(false).await;
    f.claimed(false).await;
    f.observe(
        "spawn",
        NativeObservationKind::Running {
            process_identity: "linux:boot:start:pgid".into(),
        },
    )
    .await;
    let run = f.lease.scope().run_id();
    let before = f.store.load_run(run).await.unwrap();
    for (cause, certainty) in [
        (FailureCause::Product, EffectCertainty::Confirmed),
        (FailureCause::Cancelled, EffectCertainty::NoEffect),
        (FailureCause::Timeout, EffectCertainty::Unknown),
    ] {
        let result = f
            .store
            .record_failure(
                f.lease.clone(),
                Failure::new(cause, certainty, "native operation is unresolved"),
                None,
            )
            .await;
        assert!(matches!(result, Err(StoreError::Conflict)));
        let after = f.store.load_run(run).await.unwrap();
        assert_eq!(after.state, PersistedRunState::Running);
        assert_eq!(after.revision, before.revision);
        assert_eq!(after.fence, before.fence);
        assert_eq!(after.charged_tokens, before.charged_tokens);
        assert_eq!(after.event_count, before.event_count);
    }
    let replacement = synthetic::scope("native-run", "replacement-attempt").unwrap();
    let grant = Authorizer::new(&f.store)
        .authorize_attempt(
            &f.principal,
            replacement,
            EngineId::new("native-fixture").unwrap(),
            100,
            ExecutionBoundary::UserProcess,
        )
        .await
        .unwrap();
    assert!(f
        .store
        .begin_attempt(grant, before.revision, before.fence)
        .await
        .is_err());
    let op = f.store.load_native("op-1").await.unwrap();
    assert_eq!(op.state, NativeState::RunningObserved);
    assert!(!op.teardown_confirmed);
}

#[tokio::test]
async fn rotated_current_owner_can_abandon_unclaimed_native_intent() {
    use harness_application::maintenance::BuilderAbandonmentStore;

    let f = Fixture::new(false).await;
    let old = f.intent(false).await;
    f.store.prepare_native(&f.principal, old).await.unwrap();
    let mut policy = synthetic::policy();
    policy.revision = 2;
    policy.owner = "replacement-owner".into();
    policy.allowed_engines = vec!["native-fixture".into()];
    f.store.install_policy(policy).await.unwrap();
    assert!(f
        .store
        .abandon_unclaimed_builder(&f.principal, f.lease.clone(), "stale".into())
        .await
        .is_err());
    let owner = AuthenticatedPrincipal::local_owner(
        PrincipalId::new("replacement-owner").unwrap(),
    );
    let view = f
        .store
        .abandon_unclaimed_builder(&owner, f.lease.clone(), "never dispatched".into())
        .await
        .unwrap();
    assert_eq!(view.charged_tokens, 0);
    assert_eq!(
        f.store.load_native("op-1").await.unwrap().state,
        NativeState::Abandoned
    );
    assert!(NativeDispatchPermit::claim(&f.store, &owner, "op-1")
        .await
        .is_err());
}

#[tokio::test]
async fn native_preclaim_abandonment_is_zero_effect_and_can_never_claim() {
    use harness_application::maintenance::BuilderAbandonmentStore;
    let f = Fixture::new(false).await;
    f.store
        .prepare_native(&f.principal, f.intent(false).await)
        .await
        .unwrap();
    let v = f
        .store
        .abandon_unclaimed_builder(
            &f.principal,
            f.lease.clone(),
            "explicit cancel before any dispatch".into(),
        )
        .await
        .unwrap();
    assert_eq!(v.charged_tokens, 0);
    assert_eq!(
        f.store.load_native("op-1").await.unwrap().state,
        NativeState::Abandoned
    );
    assert!(NativeDispatchPermit::claim(&f.store, &f.principal, "op-1")
        .await
        .is_err());
    assert_eq!(
        f.db()
            .query_row("SELECT count(*) FROM dispatch_claims", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn native_checker_has_distinct_claim_and_can_be_abandoned_only_before_claim() {
    use harness_application::persistence::{VerificationRequest, VerificationStart};
    use harness_domain::{InvocationId, VerificationId};
    let f = Fixture::new(false).await;
    f.claimed(false).await;
    f.stopped().await;
    let contract = synthetic::contract().unwrap();
    let (candidate, bytes) = synthetic::candidate(f.lease.scope(), &contract).unwrap();
    f.observe(
        "effect",
        NativeObservationKind::Effect {
            effect_digest: candidate.manifest_digest().clone(),
            collector: "trusted-test-collector".into(),
        },
    )
    .await;
    f.observe(
        "usage",
        NativeObservationKind::Usage(f.receipt(false, Some(0), Some(0), true)),
    )
    .await;
    let v = f
        .store
        .freeze_candidate(f.lease.clone(), candidate.clone(), bytes, Some(0))
        .await
        .unwrap();
    let policy = f
        .store
        .current_policy(f.lease.scope().project_id())
        .await
        .unwrap();
    let bypass=f.db().execute("INSERT INTO verification_runs(verification_id,candidate_id,run_id,contract_digest,verifier_execution_id,verifier_profile,policy_digest,state,reserved_tokens,budget_state) VALUES('synthetic-bypass',?1,?2,?3,'synthetic-bypass-execution','synthetic',?4,'running',1,'held')",rusqlite::params![candidate.id().as_str(),f.lease.scope().run_id().as_str(),contract.digest().as_str(),policy.digest.as_str()]);
    assert!(
        bypass.is_err(),
        "direct SQL cannot reserve a synthetic checker for a native candidate"
    );
    let qa = f
        .store
        .begin_verification(
            &f.principal,
            f.lease.scope().run_id(),
            v.revision,
            VerificationRequest {
                id: VerificationId::new("qa-native").unwrap(),
                candidate_id: candidate.id().clone(),
                verifier_execution_id: InvocationId::new("qa-execution").unwrap(),
                verifier_profile: "native-checker-controlled".into(),
                reserved_tokens: 1,
            },
            VerificationStart::ReserveOnly,
        )
        .await
        .unwrap();
    let binding = SessionScope {
        engine_id: EngineId::new("native-checker").unwrap(),
        engine_version: "checker-v1".into(),
        auth_profile: "no-credentials".into(),
        project_id: f.lease.scope().project_id().clone(),
        workspace_id: "qa-workspace".into(),
        role: Role::Evaluator,
        policy_digest: f
            .store
            .current_policy(f.lease.scope().project_id())
            .await
            .unwrap()
            .digest,
    };
    f.store
        .prepare_native(
            &f.principal,
            NativeIntent {
                operation_id: "qa-op".into(),
                owner: NativeOwner::Verification(qa.clone()),
                binding,
                request_digest: digest_bytes(b"checker-request").unwrap(),
                workspace_digest: candidate.manifest_digest().clone(),
                profile: "native-checker-controlled".into(),
                model: None,
                metering: NativeMetering::UnmeteredChecker,
            },
        )
        .await
        .unwrap();
    let qa_permit = NativeDispatchPermit::claim(&f.store, &f.principal, "qa-op")
        .await
        .unwrap();
    assert_eq!(qa_permit.operation_id(), "qa-op");
    assert!(f
        .store
        .abandon_unclaimed_verification(&f.principal, qa.clone(), "too late".into())
        .await
        .is_err());
    let db = f.db();
    assert_eq!(
        db.query_row("SELECT count(*) FROM dispatch_claims", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM verification_dispatch_claims",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
    let commit = synthetic::verification(
        &candidate,
        &contract,
        qa.provenance(),
        synthetic::Scenario::Pass,
    )
    .unwrap();
    let effect = harness_adapters::records::native_verification_digest(&commit).unwrap();
    let kinds = [
        (
            "qa-running",
            NativeObservationKind::Running {
                process_identity: "linux:qa-boot:qa-start:qa-group".into(),
            },
        ),
        (
            "qa-exited",
            exited_fixture(
                &f.store.load_native("qa-op").await.unwrap(),
                "linux:qa-boot:qa-start:qa-group",
            ),
        ),
        (
            "qa-effect",
            NativeObservationKind::Effect {
                effect_digest: effect,
                collector: "independent-test-checker".into(),
            },
        ),
        (
            "qa-usage",
            NativeObservationKind::Usage(NativeUsageReceipt {
                source: UNMETERED_CHECKER_SOURCE.into(),
                session_id: "qa-session".into(),
                receipt_digest: digest_bytes(b"qa-usage").unwrap(),
                input_tokens: Some(0),
                output_tokens: Some(0),
                terminal: true,
            }),
        ),
    ];
    for (id, kind) in kinds {
        f.store
            .observe_native(
                &f.principal,
                "qa-op",
                NativeObservation {
                    observation_id: id.into(),
                    kind,
                },
            )
            .await
            .unwrap();
    }
    assert_eq!(
        f.store.load_native("qa-op").await.unwrap().state,
        NativeState::TerminalConfirmed
    );
    assert_eq!(
        db.query_row(
            "SELECT observed_tokens FROM verification_runs WHERE verification_id='qa-native'",
            [],
            |r| r.get::<_, Option<i64>>(0)
        )
        .unwrap(),
        None,
        "running QA remains held until decision commit"
    );
    let accepted = f
        .store
        .commit_verification(qa, commit, Some(0))
        .await
        .unwrap();
    assert_eq!(
        accepted.state,
        harness_application::persistence::PersistedRunState::Accepted
    );
    assert_eq!(accepted.charged_tokens, 0);
    assert_eq!(
        db.query_row(
            "SELECT observed_tokens FROM verification_runs WHERE verification_id='qa-native'",
            [],
            |r| r.get::<_, Option<i64>>(0)
        )
        .unwrap(),
        Some(0)
    );
    assert!(NativeDispatchPermit::claim(&f.store, &f.principal, "op-1")
        .await
        .is_err());
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn real_process_inventory_reconciles_owned_group_without_accepting_or_replaying() {
    use harness_adapters::native_process::{
        executable_digest, request_digest, NativeProcessSupervisor,
    };
    use harness_adapters::sqlite::native_inventory::Sha256InventoryHasher;
    use harness_application::native_process::*;
    use harness_application::native_recovery::{NativeInventoryReader, NativeInventoryState, NativeReconciler};
    use std::collections::BTreeMap;
    use std::time::{SystemTime, UNIX_EPOCH};
    let f = Fixture::new(false).await;
    let work = tempfile::tempdir().unwrap();
    let executable = std::fs::canonicalize("/usr/bin/python3").unwrap();
    let request = SpawnRequest {
        executable_digest: executable_digest(&executable).unwrap(),
        executable: executable.clone(),
        args: vec![
            "-I".into(),
            "-S".into(),
            "-c".into(),
            "import time;time.sleep(0.05)".into(),
        ],
        stdin: Vec::new(),
        cwd: work.path().to_path_buf(),
        workspace: work.path().to_path_buf(),
        workspace_writable: true,
        read_only_paths: vec![],
        writable_paths: vec![],
        environment: BTreeMap::new(),
        deadline_unix_ms: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64
            + 5000,
        stdout_limit: 4096,
        stderr_limit: 4096,
        termination_grace_ms: 250,
        isolation: IsolationProfile::ControlledFixture,
        cancellation: ProcessCancellation::default(),
    };
    let mut intent = f.intent(false).await;
    intent.request_digest = request_digest(&request).unwrap();
    f.store.prepare_native(&f.principal, intent).await.unwrap();
    let permit = NativeDispatchPermit::claim(&f.store, &f.principal, "op-1")
        .await
        .unwrap();
    let supervisor = NativeProcessSupervisor::new()
        .allow_controlled_fixture(&executable)
        .unwrap();
    let process = supervisor.start(request, permit).await.unwrap();
    let identity = harness_application::native_run::identity_text(process.identity());
    f.observe(
        "running",
        NativeObservationKind::Running {
            process_identity: identity,
        },
    )
    .await;
    f.observe(
        "controller-lost",
        NativeObservationKind::Unknown {
            reason: "simulated lost durable terminal acknowledgement".into(),
        },
    )
    .await;
    let receipt = process.finish().await.unwrap();
    assert_eq!(receipt.exit_code, Some(0));
    let reopened = SqliteStore::open(f.directory.path().join("state.db")).unwrap();
    let reconciler = NativeReconciler {
        inspection: NativeInventoryReader {
            reader: &reopened,
            inventory: &supervisor,
        },
        observations: &reopened,
        hasher: &Sha256InventoryHasher,
    };
    let report = reconciler.inspection.inspect("op-1").await.unwrap();
    assert_eq!(report.inventory, NativeInventoryState::StoppedOwnedGroup);
    let result = reconciler
        .reconcile_stopped(&f.principal, "op-1")
        .await
        .unwrap();
    assert!(!result.operation.quarantined);
    assert_eq!(result.operation.state, NativeState::ExitedObserved);
    assert!(!result.operation.usage_complete);
    assert!(result.operation.effect_digest.is_none());
    assert!(NativeDispatchPermit::claim(&reopened, &f.principal, "op-1")
        .await
        .is_err());
    assert_eq!(
        reopened
            .load_run(f.lease.scope().run_id())
            .await
            .unwrap()
            .decision_count,
        0
    );
}

#[tokio::test]
async fn partial_usage_keeps_each_component_high_water_and_rejects_regression() {
    let f = Fixture::new(true).await;
    f.claimed(true).await;
    f.observe(
        "input-only",
        NativeObservationKind::Usage(f.receipt(true, Some(180), None, false)),
    )
    .await;
    let partial = f
        .observe(
            "output-only",
            NativeObservationKind::Usage(f.receipt(true, None, Some(50), false)),
        )
        .await;
    assert_eq!(partial.observed_tokens, Some(230));
    assert!(!partial.usage_complete);
    assert_eq!(
        f.store
            .load_run(f.lease.scope().run_id())
            .await
            .unwrap()
            .charged_tokens,
        230
    );
    let before = partial.observations;
    for (id, input, output) in [
        ("total-regressed", 100, 50),
        ("component-regressed", 170, 60),
    ] {
        assert!(f
            .store
            .observe_native(
                &f.principal,
                "op-1",
                NativeObservation {
                    observation_id: id.into(),
                    kind: NativeObservationKind::Usage(f.receipt(
                        true,
                        Some(input),
                        Some(output),
                        true
                    ))
                }
            )
            .await
            .is_err());
    }
    assert_eq!(
        f.store.load_native("op-1").await.unwrap().observations,
        before
    );
    assert_eq!(
        f.db()
            .query_row("SELECT count(*) FROM usage_events", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
    let v = f
        .observe(
            "complete",
            NativeObservationKind::Usage(f.receipt(true, Some(180), Some(50), true)),
        )
        .await;
    assert!(v.usage_complete);
    assert_ne!(
        v.state,
        NativeState::TerminalConfirmed,
        "usage alone cannot prove process or effect"
    );
}

#[tokio::test]
async fn terminal_receipt_must_match_existing_ledger_session_and_components() {
    use harness_application::accounting::{AccountingScope, UsageMode, UsageSample};
    let f = Fixture::new(true).await;
    f.claimed(true).await;
    let scope = AccountingScope {
        engine_id: EngineId::new("codex").unwrap(),
        auth_profile: "test-account".into(),
        project_id: f.lease.scope().project_id().clone(),
    };
    f.store
        .bind_usage_session(
            &f.lease,
            scope.clone(),
            "native-session".into(),
            0,
            UsageMode::TurnDelta,
            true,
        )
        .await
        .unwrap();
    f.store
        .record_usage(
            &f.lease,
            scope,
            UsageSample {
                event_key: "stream-event".into(),
                session_id: "native-session".into(),
                epoch: 0,
                mode: UsageMode::TurnDelta,
                input_tokens: Some(20),
                output_tokens: Some(10),
            },
        )
        .await
        .unwrap();
    let mut wrong = f.receipt(true, Some(20), Some(10), true);
    wrong.session_id = "other-session".into();
    assert!(f
        .store
        .observe_native(
            &f.principal,
            "op-1",
            NativeObservation {
                observation_id: "wrong-session".into(),
                kind: NativeObservationKind::Usage(wrong)
            }
        )
        .await
        .is_err());
    assert!(f
        .store
        .observe_native(
            &f.principal,
            "op-1",
            NativeObservation {
                observation_id: "wrong-components".into(),
                kind: NativeObservationKind::Usage(f.receipt(true, Some(15), Some(15), true))
            }
        )
        .await
        .is_err());
    let v = f
        .observe(
            "exact",
            NativeObservationKind::Usage(f.receipt(true, Some(20), Some(10), true)),
        )
        .await;
    assert!(v.usage_complete);
    assert_eq!(v.observed_tokens, Some(30));
    assert_eq!(
        f.db()
            .query_row("SELECT count(*) FROM usage_events", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        1,
        "terminal receipt must not charge streamed usage twice"
    );
}

#[tokio::test]
async fn exit_receipt_requires_redacted_hash_preimage_and_persists_it_atomically() {
    let f = Fixture::new(false).await;
    f.claimed(false).await;
    f.observe(
        "spawn",
        NativeObservationKind::Running {
            process_identity: "linux:boot:start:pgid".into(),
        },
    )
    .await;
    let op = f.store.load_native("op-1").await.unwrap();
    let good = exited_fixture(&op, "linux:boot:start:pgid");
    for fault in [
        "hash",
        "oversized",
        "secret-field",
        "operation",
        "missing-fields",
    ] {
        let mut bad = good.clone();
        if let NativeObservationKind::Exited {
            receipt_digest,
            receipt_bytes,
            ..
        } = &mut bad
        {
            if fault == "hash" {
                receipt_bytes.push(b' ');
            } else if fault == "oversized" {
                *receipt_bytes = vec![b' '; 65_537];
                *receipt_digest = digest_bytes(receipt_bytes).unwrap();
            } else {
                let mut value: serde_json::Value = serde_json::from_slice(receipt_bytes).unwrap();
                match fault {
                    "secret-field" => {
                        value["stdout"] = serde_json::json!("must-not-persist-transcript")
                    }
                    "operation" => value["operation"] = serde_json::json!("another-operation"),
                    "missing-fields" => value = serde_json::json!({}),
                    _ => unreachable!(),
                };
                *receipt_bytes = serde_json::to_vec(&value).unwrap();
                *receipt_digest = digest_bytes(receipt_bytes).unwrap();
            }
        }
        assert!(f
            .store
            .observe_native(
                &f.principal,
                "op-1",
                NativeObservation {
                    observation_id: format!("bad-{fault}"),
                    kind: bad
                }
            )
            .await
            .is_err());
        assert_eq!(
            f.db()
                .query_row("SELECT count(*) FROM artifacts", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
    let db = f.db();
    assert!(db.execute("INSERT INTO native_observations(operation_id,observation_id,sequence,kind,payload_json) VALUES('op-1','missing-artifact',2,'exited',?1)",[serde_json::json!({"process_identity":"linux:boot:start:pgid","exit_code":0,"teardown_confirmed":true,"receipt_digest":digest_bytes(b"missing").unwrap().as_str(),"receipt_bytes":7}).to_string()]).is_err());
    db.execute_batch("CREATE TRIGGER fail_exit_journal BEFORE INSERT ON events WHEN NEW.event_type='native_observed' BEGIN SELECT RAISE(ABORT,'injected'); END;").unwrap();
    assert!(f
        .store
        .observe_native(
            &f.principal,
            "op-1",
            NativeObservation {
                observation_id: "exit".into(),
                kind: good.clone()
            }
        )
        .await
        .is_err());
    assert_eq!(
        db.query_row("SELECT count(*) FROM artifacts", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        f.store.load_native("op-1").await.unwrap().state,
        NativeState::RunningObserved
    );
    db.execute_batch("DROP TRIGGER fail_exit_journal").unwrap();
    f.observe("exit", good.clone()).await;
    if let NativeObservationKind::Exited {
        receipt_digest,
        receipt_bytes,
        ..
    } = &good
    {
        let (size, content): (i64, Vec<u8>) = db
            .query_row(
                "SELECT byte_count,content FROM artifacts WHERE artifact_digest=?1",
                [receipt_digest.as_str()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(size as usize, receipt_bytes.len());
        assert_eq!(content, *receipt_bytes);
        assert_eq!(digest_bytes(&content).unwrap(), *receipt_digest);
        let recorded:i64=db.query_row("SELECT json_extract(payload_json,'$.receipt_bytes') FROM native_observations WHERE operation_id='op-1' AND observation_id='exit'",[],|r|r.get(0)).unwrap();
        assert_eq!(recorded, size);
    }
    f.observe("exit", good).await;
    assert_eq!(
        db.query_row("SELECT count(*) FROM artifacts", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
}
