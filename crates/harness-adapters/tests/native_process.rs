#![cfg(target_os = "linux")]

use harness_adapters::native_process::{
    executable_digest, request_digest, NativeProcessSupervisor,
};
use harness_adapters::{records::digest_bytes, sqlite::SqliteStore, synthetic};
use harness_application::authorization::{
    AuthenticatedPrincipal, Authorizer, ExecutionBoundary, PolicyRepository,
};
use harness_application::execution::{SessionScope, Termination};
use harness_application::native_journal::{
    NativeDispatchJournal,
    NativeDispatchPermit,
    NativeIntent,
    NativeMetering,
    NativeOwner,
};
use harness_application::native_process::*;
use harness_application::persistence::{BuilderLifecycleStore, RunRegistrationStore};
use harness_domain::{policy::Role, EngineId, PrincipalId};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

struct Fixture {
    _control: tempfile::TempDir,
    workspace: tempfile::TempDir,
    supervisor: NativeProcessSupervisor,
    executable: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let executable = std::fs::canonicalize("/usr/bin/python3").unwrap();
        Self {
            _control: tempfile::tempdir().unwrap(),
            workspace: tempfile::tempdir().unwrap(),
            supervisor: NativeProcessSupervisor::new()
                .allow_controlled_fixture(&executable)
                .unwrap(),
            executable,
        }
    }

    fn request(&self, code: &str) -> SpawnRequest {
        let workspace = std::fs::canonicalize(self.workspace.path()).unwrap();
        SpawnRequest {
            executable: self.executable.clone(),
            executable_digest: executable_digest(&self.executable).unwrap(),
            args: vec!["-c".into(), code.into()],
            stdin: Vec::new(),
            cwd: workspace.clone(),
            workspace,
            workspace_writable: true,
            read_only_paths: Vec::new(),
            writable_paths: Vec::new(),
            environment: BTreeMap::new(),
            deadline_unix_ms: now() + 5_000,
            stdout_limit: 4096,
            stderr_limit: 4096,
            termination_grace_ms: 300,
            isolation: IsolationProfile::ControlledFixture,
            cancellation: ProcessCancellation::default(),
        }
    }

    async fn permit(&self, request: &SpawnRequest) -> NativeDispatchPermit {
        let store = SqliteStore::open(self._control.path().join("state.db")).unwrap();
        let restricted = request.isolation == IsolationProfile::Restricted;
        let engine = if restricted {
            "codex"
        } else {
            "native-fixture"
        };
        let mut policy = synthetic::policy();
        policy.allowed_engines = vec![engine.into()];
        policy.require_sandbox = restricted;
        store.install_policy(policy).await.unwrap();
        let principal =
            AuthenticatedPrincipal::local_owner(PrincipalId::new("local-owner").unwrap());
        let scope = synthetic::scope("supervisor-run", "supervisor-attempt").unwrap();
        let run = store
            .create_run(
                &principal,
                synthetic::registration(&scope, synthetic::contract().unwrap()),
            )
            .await
            .unwrap();
        let boundary = if restricted {
            ExecutionBoundary::VerifiedSandbox
        } else {
            ExecutionBoundary::UserProcess
        };
        let grant = Authorizer::new(&store)
            .authorize_attempt(
                &principal,
                scope,
                EngineId::new(engine).unwrap(),
                100,
                boundary,
            )
            .await
            .unwrap();
        let lease = store
            .begin_attempt(grant, run.revision, run.fence)
            .await
            .unwrap();
        let binding = SessionScope {
            engine_id: EngineId::new(engine).unwrap(),
            engine_version: "fixture-v1".into(),
            auth_profile: "no-secrets".into(),
            project_id: lease.scope().project_id().clone(),
            workspace_id: "fixed-fixture-workspace".into(),
            role: Role::Builder,
            policy_digest: store
                .current_policy(lease.scope().project_id())
                .await
                .unwrap()
                .digest,
        };
        store
            .prepare_native(
                &principal,
                NativeIntent {
                    operation_id: "native-op".into(),
                    owner: NativeOwner::Builder(lease),
                    binding,
                    request_digest: request_digest(request).unwrap(),
                    workspace_digest: digest_bytes(b"fixture-tree").unwrap(),
                    profile: if restricted {
                        "restricted-sandbox"
                    } else {
                        "controlled-fixture"
                    }
                    .into(),
                    model: Some("fixture-v1".into()),
                    metering: if restricted {
                        NativeMetering::ProviderTokens
                    } else {
                        NativeMetering::UnmeteredFixture
                    },
                },
            )
            .await
            .unwrap();
        let permit = NativeDispatchPermit::claim(&store, &principal, "native-op")
            .await
            .unwrap();
        assert!(NativeDispatchPermit::claim(&store, &principal, "native-op")
            .await
            .is_err());
        permit
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

async fn wait_for(path: &Path) {
    for _ in 0..200 {
        if path.exists() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("fixture did not become ready");
}

fn pid_live(pid: &str) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .ok()
        .is_some_and(|stat| {
            stat.rsplit_once(") ")
                .is_some_and(|(_, rest)| !rest.starts_with('Z') && !rest.starts_with('X'))
        })
}

#[tokio::test]
async fn claimed_process_reads_stdin_uses_literal_argv_and_filtered_environment() {
    let f = Fixture::new();
    let mut request = f.request("import sys,os; assert set(os.environ) <= {'PATH','LANG','LC_ALL','HOME'}; print(sys.argv[1]); print(sys.stdin.read()); print('diagnostic',file=sys.stderr)");
    request
        .args
        .push("$(touch accidental-effect) ; literal".into());
    request.stdin = b"private input".to_vec();
    let permit = f.permit(&request).await;
    let session = f.supervisor.start(request, permit).await.unwrap();
    assert!(session.identity().start_ticks > 0);
    let receipt = session.finish().await.unwrap();
    assert_eq!(receipt.termination, Termination::Confirmed);
    assert_eq!(receipt.teardown_scope, TeardownScope::OwnedProcessGroup);
    assert_eq!(receipt.stop_cause, ProcessStopCause::Exited);
    assert_eq!(receipt.exit_code, Some(0));
    assert!(receipt.stdin_delivered);
    assert!(String::from_utf8(receipt.stdout.bytes)
        .unwrap()
        .contains("private input"));
    assert_eq!(receipt.stderr.total_bytes, 11);
    assert!(!f.workspace.path().join("accidental-effect").exists());
}

#[tokio::test]
async fn changed_payload_after_claim_is_denied_before_spawn() {
    let f = Fixture::new();
    let mut request = f.request("open('effect','w').write('bad')");
    let permit = f.permit(&request).await;
    request.stdin.push(1);
    let error = match f.supervisor.start(request, permit).await {
        Ok(_) => panic!("tampered spawn"),
        Err(error) => error,
    };
    assert_eq!(error.kind, ProcessErrorKind::ClaimMismatch);
    assert!(!error.effect_may_have_occurred);
    assert!(!f.workspace.path().join("effect").exists());
}

#[tokio::test]
async fn fixture_executable_requires_explicit_trusted_allowlist() {
    let f = Fixture::new();
    let request = f.request("open('effect','w').write('bad')");
    let permit = f.permit(&request).await;
    assert!(NativeProcessSupervisor::new()
        .start(request, permit)
        .await
        .is_err());
    assert!(!f.workspace.path().join("effect").exists());
}

#[tokio::test]
async fn large_both_pipe_output_is_bounded_drained_and_stopped() {
    let f = Fixture::new();
    let request = f.request("import os; a=b'x'*8192\nwhile True:\n os.write(1,a); os.write(2,a)");
    let permit = f.permit(&request).await;
    let receipt = f
        .supervisor
        .start(request, permit)
        .await
        .unwrap()
        .finish()
        .await
        .unwrap();
    assert_eq!(receipt.stop_cause, ProcessStopCause::OutputLimit);
    assert_eq!(receipt.termination, Termination::Confirmed);
    assert!(receipt.stdout.bytes.len() <= 4096 && receipt.stderr.bytes.len() <= 4096);
    assert!(receipt.stdout.truncated || receipt.stderr.truncated);
    assert!(receipt.stdout.total_bytes > 4096 || receipt.stderr.total_bytes > 4096);
}

#[tokio::test]
async fn cancellation_escalates_and_stops_child_and_grandchild() {
    let f = Fixture::new();
    let request = f.request("import os,time,signal\nsignal.signal(signal.SIGTERM,signal.SIG_IGN)\nif os.fork()==0:\n if os.fork()==0:\n  open('grandchild','w').write(str(os.getpid()))\n else:\n  open('child','w').write(str(os.getpid()))\nelse:\n open('parent','w').write(str(os.getpid()))\ntime.sleep(30)");
    let permit = f.permit(&request).await;
    let session = f.supervisor.start(request, permit).await.unwrap();
    wait_for(&f.workspace.path().join("grandchild")).await;
    session.cancel();
    let receipt = session.finish().await.unwrap();
    assert_eq!(receipt.stop_cause, ProcessStopCause::Cancelled);
    assert_eq!(receipt.termination, Termination::Confirmed);
    for name in ["parent", "child", "grandchild"] {
        assert!(!pid_live(
            &std::fs::read_to_string(f.workspace.path().join(name)).unwrap()
        ));
    }
}

#[tokio::test]
async fn launcher_exit_does_not_leave_its_child_running() {
    let f = Fixture::new();
    let request = f.request("import os,time\nif os.fork()==0:\n open('child','w').write(str(os.getpid())); time.sleep(30)\nelse:\n time.sleep(0.1)");
    let permit = f.permit(&request).await;
    let receipt = f
        .supervisor
        .start(request, permit)
        .await
        .unwrap()
        .finish()
        .await
        .unwrap();
    assert_eq!(receipt.exit_code, Some(0));
    assert_eq!(receipt.termination, Termination::Confirmed);
    assert!(!pid_live(
        &std::fs::read_to_string(f.workspace.path().join("child")).unwrap()
    ));
}

#[tokio::test]
async fn deadline_and_blocked_stdin_do_not_deadlock_teardown() {
    let f = Fixture::new();
    let mut request = f.request("import time;time.sleep(30)");
    // Includes durable SQLite setup under parallel CI contention; still ends
    // much earlier than the fixture's 30-second sleep.
    request.deadline_unix_ms = now() + 3_000;
    request.stdin = vec![b'x'; 1_048_576];
    let permit = f.permit(&request).await;
    let receipt = f
        .supervisor
        .start(request, permit)
        .await
        .unwrap()
        .finish()
        .await
        .unwrap();
    assert_eq!(receipt.stop_cause, ProcessStopCause::TimedOut);
    assert_eq!(receipt.termination, Termination::Confirmed);
    assert!(!receipt.stdin_delivered);
}

#[tokio::test]
async fn dropping_session_requests_cleanup_and_old_start_marker_is_not_live_owner() {
    let f = Fixture::new();
    let request = f.request("import time;open('ready','w').close();time.sleep(30)");
    let permit = f.permit(&request).await;
    let session = f.supervisor.start(request, permit).await.unwrap();
    wait_for(&f.workspace.path().join("ready")).await;
    let identity = session.identity().clone();
    let mut reused = identity.clone();
    reused.start_ticks += 1;
    let mut other_namespace = identity.clone();
    other_namespace.pid_namespace += 1;
    assert_eq!(
        f.supervisor.inspect(&other_namespace),
        ProcessObservation::IdentityChanged
    );
    assert_eq!(
        f.supervisor
            .inspect_tree(&other_namespace, IsolationProfile::ControlledFixture),
        ProcessTreeObservation::IdentityChanged
    );
    assert_eq!(
        f.supervisor.inspect(&reused),
        ProcessObservation::IdentityChanged
    );
    assert_eq!(
        f.supervisor
            .inspect_tree(&reused, IsolationProfile::ControlledFixture),
        ProcessTreeObservation::IdentityChanged
    );
    drop(session);
    for _ in 0..200 {
        if f.supervisor.inspect(&identity) == ProcessObservation::Absent {
            assert_eq!(
                f.supervisor
                    .inspect_tree(&identity, IsolationProfile::ControlledFixture),
                ProcessTreeObservation::Stopped
            );
            assert_eq!(
                f.supervisor
                    .inspect_tree(&identity, IsolationProfile::Restricted),
                ProcessTreeObservation::Unknown
            );
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("dropped process session did not reap its leader");
}

#[tokio::test]
async fn dangerous_environment_and_overlapping_mounts_fail_before_spawn() {
    for mutate in [0, 1] {
        let f = Fixture::new();
        let mut request = f.request("open('effect','w').close()");
        if mutate == 0 {
            request
                .environment
                .insert("LD_PRELOAD".into(), "/tmp/evil.so".into());
        } else {
            request.read_only_paths.push(request.workspace.clone());
        }
        let permit = f.permit(&request).await;
        assert!(f.supervisor.start(request, permit).await.is_err());
        assert!(!f.workspace.path().join("effect").exists());
    }
}

#[tokio::test]
async fn restricted_profile_is_never_downgraded_to_fixture_execution() {
    let f = Fixture::new();
    let capability = f.supervisor.capability(IsolationProfile::Restricted).await;
    let mut request = f.request("open('effect','w').close()");
    request.isolation = IsolationProfile::Restricted;
    let permit = f.permit(&request).await;
    let result = f.supervisor.start(request, permit).await;
    if capability.available {
        let receipt = result.unwrap().finish().await.unwrap();
        assert_eq!(receipt.profile, IsolationProfile::Restricted);
        assert_eq!(receipt.exit_code, Some(0));
    } else {
        assert!(result.is_err());
        assert!(!f.workspace.path().join("effect").exists());
    }
    let fixture = f
        .supervisor
        .capability(IsolationProfile::ControlledFixture)
        .await;
    assert!(!fixture.protects_control_state && !fixture.contains_descendants);
}

#[tokio::test]
async fn fixture_escape_holding_a_pipe_is_unknown_instead_of_confirmed_cleanup() {
    let f = Fixture::new();
    let mut request = f.request("import os,time\nif os.fork()==0:\n os.setsid();open('escaped','w').write(str(os.getpid()));time.sleep(1.5)\nelse:\n time.sleep(0.1)");
    request.termination_grace_ms = 100;
    let permit = f.permit(&request).await;
    let session = f.supervisor.start(request, permit).await.unwrap();
    let error = match session.finish().await {
        Ok(_) => panic!("escaped fixture was incorrectly reported terminated"),
        Err(error) => error,
    };
    assert!(error.effect_may_have_occurred);
    assert_eq!(error.code, "stdout_not_closed_after_teardown");
    let pid = std::fs::read_to_string(f.workspace.path().join("escaped")).unwrap();
    // Fixture is self-limiting; retain its directory until the escaped child
    // exits so the test leaves no surviving process or unowned cleanup task.
    for _ in 0..400 {
        if !pid_live(&pid) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("self-limiting escaped fixture survived its deadline");
}
