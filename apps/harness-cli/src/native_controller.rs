//! Linux local controller composition. Socket commands never carry a principal,
//! program, argv, engine selection or filesystem path. Fixture jobs require an
//! explicit controller configuration and continue after a client disconnects.

use harness_adapters::native_control::{
    self, AuthenticatedLocalSession, ControllerGuard, LocalCommand, LocalFixtureScenario,
};
use harness_adapters::native_fixture::{self, FixtureScenario, NativeFixture};
use harness_adapters::native_process::NativeProcessSupervisor;
use harness_adapters::records::digest_bytes;
use harness_adapters::sqlite::SqliteStore;
use harness_application::authorization::{AuthenticatedPrincipal, PolicyRepository};
use harness_application::native_journal::NativeOperationReader;
use harness_application::native_process::{IsolationProfile, ProcessSupervisor};
use harness_application::native_run::{
    NativeCheckpoint, NativeCheckpoints, NativeExecutionDriver, NativeRunCommand, NativeRunExecutor,
};
use harness_application::persistence::{RunReader, StoreError};
use harness_domain::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{oneshot, Semaphore};
use tokio::task::JoinSet;

type CliResult = Result<u8, Box<dyn std::error::Error>>;

#[derive(Clone)]
struct FixtureJobs {
    root: PathBuf,
    repository: PathBuf,
    commit: String,
    git: PathBuf,
    python: PathBuf,
    supervisor: NativeProcessSupervisor,
}

pub async fn serve(
    database: PathBuf,
    fixture_root: Option<PathBuf>,
    max_requests: Option<usize>,
) -> CliResult {
    let capability = native_control::capability();
    if !capability.available {
        println!(
            "{}",
            json!({"schema_version":1,"controller_available":false,"capability":capability,"live_jobs_enabled":false})
        );
        return Ok(3);
    }
    if fixture_root.is_some()
        && !NativeProcessSupervisor::new()
            .capability(IsolationProfile::ControlledFixture)
            .await
            .available
    {
        println!(
            "{}",
            json!({"schema_version":1,"controller_available":false,"error":"controlled_fixture_profile_unavailable"})
        );
        return Ok(3);
    }
    let database = native_control::canonical_database_path(&database)?;
    let control_path = database.with_extension("control");
    // Singleton authority precedes opening SQLite or installing any policy.
    let guard = Arc::new(ControllerGuard::acquire(&control_path)?);
    native_control::prepare_database_file(&database)?;
    let store = SqliteStore::open(&database)?;
    let fixture_jobs = match fixture_root {
        Some(root) => {
            let config = tokio::task::spawn_blocking(move || {
                prepare_fixture_jobs(root).map_err(|error| error.to_string())
            })
            .await?
            .map_err(std::io::Error::other)?;
            ensure_fixture_policy(&store).await?;
            Some(config)
        }
        None => None,
    };
    println!(
        "{}",
        json!({"schema_version":1,"controller_ready":true,"socket":guard.endpoint(),"fixture_jobs_enabled":fixture_jobs.is_some(),"live_jobs_enabled":false,"security_isolation":false})
    );
    let admission = Arc::new(Semaphore::new(1));
    let mut jobs = JoinSet::new();
    let mut handled = 0_usize;
    while max_requests.is_none_or(|limit| handled < limit) {
        while let Some(result) = jobs.try_join_next() {
            if !matches!(result, Ok(Ok(()))) {
                eprintln!(
                    "{}",
                    json!({"schema_version":1,"controller_job_event":"incomplete_check_durable_status"})
                );
            }
        }
        let listener = guard.clone();
        let accepted =
            tokio::task::spawn_blocking(move || listener.accept(Duration::from_secs(2))).await?;
        let session = match accepted {
            Ok(Some(session)) => session,
            Ok(None) => continue,
            // A disconnected or malformed client never kills running jobs.
            Err(_) => {
                tokio::time::sleep(Duration::from_millis(10)).await;
                continue;
            }
        };
        handled += 1;
        let Some(command) = session.command().cloned() else {
            reply(session, json!({"error":"unsupported_platform"})).await;
            continue;
        };
        let response = match command {
            LocalCommand::Capabilities {} => {
                json!({"schema_version":1,"fixture_jobs_enabled":fixture_jobs.is_some(),"live_jobs_enabled":false,"controller":native_control::capability(),"profile":"controlled-fixture-only","security_isolation":false})
            }
            LocalCommand::Status { run_id } => status(&store, &run_id).await,
            LocalCommand::Inventory { run_id } => inventory(&store, &run_id).await,
            LocalCommand::RunFixture { run_id, scenario } => {
                let Some(config) = fixture_jobs.clone() else {
                    reply(session,json!({"schema_version":1,"submitted":false,"error":"fixture_jobs_disabled"})).await;
                    continue;
                };
                if run_id.len() > 128 {
                    reply(session,json!({"schema_version":1,"submitted":false,"error":"fixture_run_id_too_long"})).await;
                    continue;
                }
                let command = match native_fixture::run_command(
                    &run_id,
                    "Controller-owned native fixture",
                ) {
                    Ok(command) => command,
                    Err(_) => {
                        reply(session, json!({"schema_version":1,"submitted":false,"error":"invalid_fixture_request"})).await;
                        continue;
                    }
                };
                let slot = match admission.clone().try_acquire_owned() {
                    Ok(slot) => slot,
                    Err(_) => {
                        reply(
                            session,
                            json!({"schema_version":1,"submitted":false,"error":"controller_busy"}),
                        )
                        .await;
                        continue;
                    }
                };
                match store.load_run(command.scope.run_id()).await {
                    Err(StoreError::NotFound) => {}
                    Ok(_) => {
                        reply(session,json!({"schema_version":1,"submitted":false,"error":"run_already_exists","run_id":run_id})).await;
                        continue;
                    }
                    Err(_) => {
                        reply(session,json!({"schema_version":1,"submitted":false,"error":"run_lookup_unavailable"})).await;
                        continue;
                    }
                }
                let (tx, ack) = oneshot::channel();
                let job_store = store.clone();
                jobs.spawn(async move {
                    let _slot = slot;
                    run_fixture_job(job_store, config, command, scenario, tx).await
                });
                // A positive submission acknowledgement follows durable intent.
                // If the client goes away, neither the job nor its permit drops.
                match tokio::time::timeout(Duration::from_millis(1200), ack).await {
                    Ok(Ok(())) => {
                        json!({"schema_version":1,"submitted":true,"durable_intent":true,"quality_accepted":false,"run_id":run_id,"profile":"controlled-native-fixture"})
                    }
                    Ok(Err(_)) => {
                        json!({"schema_version":1,"submitted":false,"quality_accepted":false,"run_id":run_id,"error":"job_preparation_failed_check_status"})
                    }
                    Err(_) => {
                        json!({"schema_version":1,"submitted":null,"quality_accepted":false,"run_id":run_id,"error":"ack_unknown_poll_status_do_not_resubmit"})
                    }
                }
            }
        };
        reply(session, response).await;
    }
    // Bounded test-mode serving still owns accepted jobs until they finish.
    // An ordinary client disconnect does not reach this controller exit path.
    while let Some(result) = jobs.join_next().await {
        if !matches!(result, Ok(Ok(()))) {
            eprintln!(
                "{}",
                json!({"schema_version":1,"controller_job_event":"incomplete_check_durable_status"})
            );
        }
    }
    drop(guard);
    Ok(0)
}

pub async fn client(database: PathBuf, command: LocalCommand) -> CliResult {
    let capability = native_control::capability();
    if !capability.available {
        println!(
            "{}",
            json!({"schema_version":1,"controller_available":false,"capability":capability})
        );
        return Ok(3);
    }
    let database = native_control::canonical_database_path(&database)?;
    let control_path = database.with_extension("control");
    let (command, response) = tokio::task::spawn_blocking(move || {
        let response = native_control::request(&control_path, &command, Duration::from_secs(3))?;
        Ok::<_, native_control::ControlError>((command, response))
    })
    .await??;
    let reply: Value = serde_json::from_str(&response)?;
    println!("{response}");
    Ok(reply_exit_code(&command, &reply))
}

/// Transport success is not command success. Submission is not acceptance.
/// Unknown ACKs remain non-successful; the server reply instructs status polling.
fn reply_exit_code(command: &LocalCommand, reply: &Value) -> u8 {
    if reply.get("error").is_some() || reply["schema_version"].as_u64() != Some(1) {
        return 2;
    }
    let successful = match command {
        LocalCommand::Capabilities {} => {
            reply["controller"]["available"].is_boolean()
                && reply["fixture_jobs_enabled"].is_boolean()
                && reply["live_jobs_enabled"].is_boolean()
        }
        LocalCommand::Status { run_id } => {
            reply["run_id"].as_str() == Some(run_id.as_str())
                && reply["state"]
                    .as_str()
                    .is_some_and(|state| !state.is_empty())
        }
        LocalCommand::Inventory { run_id } => {
            reply["run_id"].as_str() == Some(run_id.as_str()) && reply["operations"].is_array()
        }
        LocalCommand::RunFixture { run_id, .. } => {
            reply["run_id"].as_str() == Some(run_id.as_str())
                && reply["submitted"].as_bool() == Some(true)
                && reply["durable_intent"].as_bool() == Some(true)
                && reply["quality_accepted"].as_bool() == Some(false)
        }
    };
    if successful {
        0
    } else {
        2
    }
}

async fn reply(session: AuthenticatedLocalSession, response: Value) {
    let text = response.to_string();
    let _ = tokio::task::spawn_blocking(move || session.respond(&text)).await;
}

async fn status(store: &impl RunReader, run: &str) -> Value {
    let Ok(run) = RunId::new(run) else {
        return json!({"error":"invalid_run_id"});
    };
    match store.load_run(&run).await {
        Ok(view) => {
            json!({"schema_version":1,"run_id":run.as_str(),"state":format!("{:?}",view.state),"revision":view.revision,"fence":view.fence,"charged_tokens":view.charged_tokens,"decision_count":view.decision_count,"evidence_count":view.evidence_count})
        }
        Err(StoreError::NotFound) => {
            json!({"schema_version":1,"run_id":run.as_str(),"error":"run_not_found"})
        }
        Err(_) => json!({"schema_version":1,"error":"status_unavailable"}),
    }
}

async fn inventory(store: &impl NativeOperationReader, run: &str) -> Value {
    let Ok(run) = RunId::new(run) else {
        return json!({"error":"invalid_run_id"});
    };
    match store.list_native(&run).await {
        Ok(items) => {
            json!({"schema_version":1,"run_id":run.as_str(),"operations":items.iter().map(|item|json!({"operation_id":item.operation_id,"state":format!("{:?}",item.state),"profile":item.profile,"process_identity":item.process_identity,"quarantined":item.quarantined,"teardown_confirmed":item.teardown_confirmed,"usage_complete":item.usage_complete,"observed_tokens":item.observed_tokens})).collect::<Vec<_>>()})
        }
        Err(_) => json!({"schema_version":1,"error":"inventory_unavailable"}),
    }
}

struct DurableAck(Mutex<Option<oneshot::Sender<()>>>);
impl NativeCheckpoints for DurableAck {
    fn reached(&self, role: &str, checkpoint: NativeCheckpoint) {
        if role == "builder" && checkpoint == NativeCheckpoint::AfterIntent {
            if let Ok(mut sender) = self.0.lock() {
                if let Some(sender) = sender.take() {
                    let _ = sender.send(());
                }
            }
        }
    }
}

async fn run_fixture_job(
    store: SqliteStore,
    config: FixtureJobs,
    command: NativeRunCommand,
    scenario: LocalFixtureScenario,
    acknowledgement: oneshot::Sender<()>,
) -> Result<(), StoreError> {
    let policy = store.current_policy(command.scope.project_id()).await?;
    let root = config
        .root
        .join(digest_bytes(command.scope.run_id().as_str().as_bytes())?.as_str());
    let stages = NativeFixture::new(
        config.git,
        config.python,
        config.repository,
        config.commit,
        root,
        policy.digest,
        match scenario {
            LocalFixtureScenario::Pass => FixtureScenario::Pass,
            LocalFixtureScenario::Fail => FixtureScenario::Fail,
            LocalFixtureScenario::Missing => FixtureScenario::Missing,
            LocalFixtureScenario::MalformedChecker => FixtureScenario::MalformedChecker,
        },
    );
    let ack = DurableAck(Mutex::new(Some(acknowledgement)));
    let principal =
        AuthenticatedPrincipal::local_owner(PrincipalId::new("local-owner").map_err(invalid)?);
    let executor = NativeRunExecutor {
        store: &store,
        maintenance: &store,
        policies: &store,
        builder: &stages,
        checker: &stages,
        execution: NativeExecutionDriver::new(&store, &store, &config.supervisor, &stages, &ack),
    };
    let result = executor.run_once(&principal, command).await?;
    if !result.native_complete {
        return Err(StoreError::Unavailable(
            "controller_fixture_incomplete".into(),
        ));
    }
    Ok(())
}

fn prepare_fixture_jobs(root: PathBuf) -> Result<FixtureJobs, Box<dyn std::error::Error>> {
    let git = crate::native::tool(&["/usr/local/bin/git", "/usr/bin/git"])?;
    let python = crate::native::tool(&["/usr/local/bin/python3", "/usr/bin/python3"])?;
    // No existing user checkout is modified. Restart uses read-only service or
    // a new explicitly chosen fixture root; old outputs remain for reconciliation.
    fs::create_dir(&root)?;
    let root = fs::canonicalize(root)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700))?;
    }
    let repository = root.join("repository");
    fs::create_dir(&repository)?;
    let commit = crate::native::fixture_repository(&git, &repository)?;
    let jobs = root.join("jobs");
    fs::create_dir(&jobs)?;
    let supervisor = NativeProcessSupervisor::new().allow_controlled_fixture(&python)?;
    Ok(FixtureJobs {
        root: jobs,
        repository,
        commit,
        git,
        python,
        supervisor,
    })
}

async fn ensure_fixture_policy(store: &SqliteStore) -> Result<(), StoreError> {
    let configuration = native_fixture::policy();
    let project = ProjectId::new(configuration.project_id.as_str()).map_err(invalid)?;
    match store.current_policy(&project).await {
        Ok(policy) if policy.owner.as_str() == "local-owner" => Ok(()),
        Ok(_) => Err(StoreError::AuthorizationDenied(
            "local fixture owner mismatch",
        )),
        Err(StoreError::NotFound) => store.install_policy(configuration).await.map(|_| ()),
        Err(error) => Err(error),
    }
}

fn invalid(error: impl std::fmt::Display) -> StoreError {
    StoreError::Invalid(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use harness_adapters::records::PolicyConfiguration;

    #[test]
    fn controller_reply_distinguishes_submission_from_acceptance_and_error() {
        let command = LocalCommand::RunFixture {
            run_id: "run".into(),
            scenario: LocalFixtureScenario::Pass,
        };
        let submitted = json!({"schema_version":1,"run_id":"run","submitted":true,
            "durable_intent":true,"quality_accepted":false});
        assert_eq!(reply_exit_code(&command, &submitted), 0);
        for reply in [
            json!({"schema_version":1,"submitted":false,"error":"controller_busy"}),
            json!({"schema_version":1,"submitted":null,"error":"ack_unknown_poll_status_do_not_resubmit"}),
            json!({"schema_version":1,"run_id":"run","submitted":true,"quality_accepted":false}),
            json!({"schema_version":1,"run_id":"other","submitted":true,"durable_intent":true,"quality_accepted":false}),
            json!(null),
        ] {
            assert_eq!(reply_exit_code(&command, &reply), 2);
        }
    }

    #[test]
    fn controller_query_requires_matching_success_reply() {
        let status = LocalCommand::Status {
            run_id: "run".into(),
        };
        assert_eq!(
            reply_exit_code(
                &status,
                &json!({"schema_version":1,"run_id":"run","state":"Running"})
            ),
            0
        );
        assert_eq!(
            reply_exit_code(
                &status,
                &json!({"schema_version":1,"run_id":"run","error":"run_not_found"})
            ),
            2
        );
        assert_eq!(
            reply_exit_code(
                &status,
                &json!({"schema_version":1,"run_id":"other","state":"Running"})
            ),
            2
        );
        let inventory = LocalCommand::Inventory {
            run_id: "run".into(),
        };
        assert_eq!(
            reply_exit_code(
                &inventory,
                &json!({"schema_version":1,"run_id":"run","operations":[]})
            ),
            0
        );
        assert_eq!(
            reply_exit_code(
                &inventory,
                &json!({"schema_version":1,"run_id":"run","operations":null})
            ),
            2
        );
    }

    #[test]
    fn durable_ack_fires_only_after_builder_intent_and_is_one_shot() {
        let (tx, mut rx) = oneshot::channel();
        let checkpoint = DurableAck(Mutex::new(Some(tx)));
        checkpoint.reached("verification", NativeCheckpoint::AfterIntent);
        checkpoint.reached("builder", NativeCheckpoint::AfterClaim);
        assert!(rx.try_recv().is_err());
        checkpoint.reached("builder", NativeCheckpoint::AfterIntent);
        assert!(rx.try_recv().is_ok());
        checkpoint.reached("builder", NativeCheckpoint::AfterIntent);
    }
    #[tokio::test]
    async fn missing_controller_capability_never_opens_database() {
        if native_control::capability().available {
            return;
        }
        let temp = tempfile::tempdir().unwrap();
        let db = temp.path().join("state.sqlite3");
        assert_eq!(serve(db.clone(), None, Some(0)).await.unwrap(), 3);
        assert!(!db.exists());
        assert!(!db.with_extension("control").exists());
    }
    #[tokio::test]
    #[cfg(target_os = "linux")]
    async fn controlled_job_finishes_after_acknowledgement_receiver_disconnects() {
        let temp = tempfile::tempdir().unwrap();
        let store = SqliteStore::open(temp.path().join("state.sqlite3")).unwrap();
        ensure_fixture_policy(&store).await.unwrap();
        let config = prepare_fixture_jobs(temp.path().join("fixtures")).unwrap();
        let (tx, receiver) = oneshot::channel();
        drop(receiver);
        run_fixture_job(
            store.clone(),
            config,
            native_fixture::run_command("disconnected-fixture", "Controller-owned native fixture")
                .unwrap(),
            LocalFixtureScenario::Pass,
            tx,
        )
        .await
        .unwrap();
        let run = RunId::new("disconnected-fixture").unwrap();
        let view = store.load_run(&run).await.unwrap();
        assert_eq!(
            view.state,
            harness_application::persistence::PersistedRunState::Accepted
        );
        let operations = store.list_native(&run).await.unwrap();
        assert_eq!(operations.len(), 2);
        assert!(operations.iter().all(|operation| operation.state
            == harness_application::native_journal::NativeState::TerminalConfirmed));
    }

    #[tokio::test]
    async fn stored_policy_owner_is_not_adopted_as_the_authenticated_controller_identity() {
        let temp = tempfile::tempdir().unwrap();
        let store = SqliteStore::open(temp.path().join("state.sqlite3")).unwrap();
        store
            .install_policy(PolicyConfiguration {
                schema_version: 1,
                project_id: "native-fixture-project".into(),
                revision: 1,
                owner: "different-owner".into(),
                allowed_engines: vec!["native-fixture".into()],
                require_sandbox: false,
                run_token_limit: 1000,
                attempt_token_limit: 500,
            })
            .await
            .unwrap();
        assert!(matches!(
            ensure_fixture_policy(&store).await,
            Err(StoreError::AuthorizationDenied(_))
        ));
        assert_eq!(
            store
                .current_policy(&ProjectId::new("native-fixture-project").unwrap())
                .await
                .unwrap()
                .owner
                .as_str(),
            "different-owner"
        );
    }
}
