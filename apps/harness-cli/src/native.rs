use clap::{Subcommand, ValueEnum};
use harness_adapters::live_codex::CodexInstalledProbe;
use harness_adapters::native_fixture::{self, FixtureScenario, NativeFixture};
use harness_adapters::native_process::NativeProcessSupervisor;
use harness_adapters::sqlite::SqliteStore;
use harness_application::authorization::{AuthenticatedPrincipal, PolicyRepository};
use harness_application::native_journal::NativeOperationReader;
use harness_application::native_process::{IsolationProfile, ProcessSupervisor};
use harness_application::native_recovery::{NativeInventoryReader, NativeReconciler};
use harness_application::native_run::{
    NativeCheckpoint, NativeCheckpoints, NativeExecutionDriver, NativeRunExecutor,
};
use harness_application::persistence::{PersistedRunState, RunReader};
use harness_domain::*;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Subcommand)]
pub enum NativeCommand {
    /// Authenticated local controller; fixture jobs require explicit opt-in.
    Serve {
        #[arg(long)]
        database: PathBuf,
        #[arg(long)]
        fixture_root: Option<PathBuf>,
        #[arg(long)]
        max_requests: Option<usize>,
    },
    /// Send a bounded typed command to the authenticated local controller.
    Client {
        #[arg(long)]
        database: PathBuf,
        #[command(subcommand)]
        command: ControllerCommand,
    },
    /// Read-only installed CLI and kernel capability probe; never invokes a model.
    Probe {
        #[arg(long)]
        codex: Option<PathBuf>,
    },
    /// Execute an explicit safe fixture with real OS processes and file oracle.
    Fixture {
        #[arg(long)]
        root: PathBuf,
        #[arg(long, default_value = "native-fixture-run")]
        run: String,
        #[arg(long, value_enum, default_value = "pass")]
        scenario: Scenario,
        /// Controlled-fixture crash injection only; exit97 deliberately skips teardown.
        #[arg(long, value_enum)]
        fault: Option<Fault>,
    },
    /// Inventory native operations; never reissues a consumed dispatch permit.
    Inspect {
        #[arg(long)]
        database: PathBuf,
        #[arg(long)]
        run: String,
    },
    /// Quarantine interrupted claims. Does not infer effects or usage from a PID.
    Reconcile {
        #[arg(long)]
        database: PathBuf,
        #[arg(long)]
        run: String,
    },
    /// Produce a verified online backup; the destination must not already exist.
    Backup {
        #[arg(long)]
        database: PathBuf,
        #[arg(long)]
        output: PathBuf,
    },
}
#[derive(Clone, Copy, ValueEnum)]
pub enum Scenario {
    Pass,
    Fail,
    Missing,
    MalformedChecker,
}
#[derive(Subcommand)]
pub enum ControllerCommand {
    Capabilities,
    Status {
        #[arg(long)]
        run: String,
    },
    Inventory {
        #[arg(long)]
        run: String,
    },
    RunFixture {
        #[arg(long)]
        run: String,
        #[arg(long, value_enum, default_value = "pass")]
        scenario: Scenario,
    },
}
impl ControllerCommand {
    fn into_local(self) -> harness_adapters::native_control::LocalCommand {
        use harness_adapters::native_control::{LocalCommand, LocalFixtureScenario};
        match self {
            Self::Capabilities => LocalCommand::Capabilities {},
            Self::Status { run } => LocalCommand::Status { run_id: run },
            Self::Inventory { run } => LocalCommand::Inventory { run_id: run },
            Self::RunFixture { run, scenario } => LocalCommand::RunFixture {
                run_id: run,
                scenario: match scenario {
                    Scenario::Pass => LocalFixtureScenario::Pass,
                    Scenario::Fail => LocalFixtureScenario::Fail,
                    Scenario::Missing => LocalFixtureScenario::Missing,
                    Scenario::MalformedChecker => LocalFixtureScenario::MalformedChecker,
                },
            },
        }
    }
}
#[derive(Clone, Copy, ValueEnum)]
pub enum Fault {
    #[value(name = "after-intent")]
    Intent,
    #[value(name = "after-claim")]
    Claim,
    #[value(name = "after-spawn")]
    Spawn,
    #[value(name = "after-exit")]
    Exit,
    #[value(name = "after-effect")]
    Effect,
    #[value(name = "after-usage")]
    Usage,
    #[value(name = "after-freeze")]
    Freeze,
    #[value(name = "after-decision")]
    Decision,
    #[value(name = "checker-after-intent")]
    CheckerIntent,
    #[value(name = "checker-after-claim")]
    CheckerClaim,
    #[value(name = "checker-after-spawn")]
    CheckerSpawn,
    #[value(name = "checker-after-exit")]
    CheckerExit,
    #[value(name = "checker-after-effect")]
    CheckerEffect,
    #[value(name = "checker-after-usage")]
    CheckerUsage,
}
impl Fault {
    fn target(self) -> (&'static str, NativeCheckpoint) {
        use NativeCheckpoint as C;
        match self {
            Self::Intent => ("builder", C::AfterIntent),
            Self::Claim => ("builder", C::AfterClaim),
            Self::Spawn => ("builder", C::AfterSpawn),
            Self::Exit => ("builder", C::AfterExit),
            Self::Effect => ("builder", C::AfterEffect),
            Self::Usage => ("builder", C::AfterUsage),
            Self::Freeze => ("builder", C::AfterFreeze),
            Self::Decision => ("verification", C::AfterDecision),
            Self::CheckerIntent => ("verification", C::AfterIntent),
            Self::CheckerClaim => ("verification", C::AfterClaim),
            Self::CheckerSpawn => ("verification", C::AfterSpawn),
            Self::CheckerExit => ("verification", C::AfterExit),
            Self::CheckerEffect => ("verification", C::AfterEffect),
            Self::CheckerUsage => ("verification", C::AfterUsage),
        }
    }
}
struct Faults(Option<Fault>);
impl NativeCheckpoints for Faults {
    fn reached(&self, role: &str, checkpoint: NativeCheckpoint) {
        if self.0.is_some_and(|fault| fault.target() == (role, checkpoint)) {
            std::process::exit(97);
        }
    }
}

pub async fn execute(command: NativeCommand) -> Result<u8, Box<dyn std::error::Error>> {
    match command {
        NativeCommand::Serve {
            database,
            fixture_root,
            max_requests,
        } => crate::native_controller::serve(database, fixture_root, max_requests).await,
        NativeCommand::Client { database, command } => {
            crate::native_controller::client(database, command.into_local()).await
        }
        NativeCommand::Probe { codex } => {
            let supervisor = NativeProcessSupervisor::new();
            let restricted = supervisor.capability(IsolationProfile::Restricted).await;
            let fixture = supervisor
                .capability(IsolationProfile::ControlledFixture)
                .await;
            let codex = codex
                .map(|path| CodexInstalledProbe::inspect(&path))
                .transpose()?;
            let blockers = codex.as_ref().map(|probe| probe.blockers(&restricted));
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &json!({"schema_version":1,"os":std::env::consts::OS,"controller":harness_adapters::native_control::capability(),"restricted":{"available":restricted.available,"backend":restricted.backend,"detail":restricted.detail_code,"protects_control_state":restricted.protects_control_state,"contains_descendants":restricted.contains_descendants},"controlled_fixture":{"available":fixture.available,"security_isolation":false},"codex":codex,"live_blockers":blockers,"live_execution_enabled":false})
                )?
            );
            Ok(0)
        }
        NativeCommand::Fixture {
            root,
            run,
            scenario,
            fault,
        } => fixture(root, run, scenario, fault).await,
        NativeCommand::Inspect { database, run } => inspect(&database, &run).await,
        NativeCommand::Reconcile { database, run } => reconcile(&database, &run).await,
        NativeCommand::Backup { database, output } => {
            SqliteStore::backup_existing(database, output.clone()).await?;
            println!(
                "{}",
                json!({"schema_version":1,"backup_created":true,"path":output,"backup_validated":true})
            );
            Ok(0)
        }
    }
}

async fn fixture(
    root: PathBuf,
    run: String,
    scenario: Scenario,
    fault: Option<Fault>,
) -> Result<u8, Box<dyn std::error::Error>> {
    let command = native_fixture::run_command(&run, "Controlled native fixture")?;
    let run_id = command.scope.run_id().clone();
    let supervisor = NativeProcessSupervisor::new();
    if !supervisor
        .capability(IsolationProfile::ControlledFixture)
        .await
        .available
    {
        return Err("controlled native process profile is unavailable on this OS".into());
    }
    let git = tool(&["/usr/local/bin/git", "/usr/bin/git"])?;
    let python = tool(&["/usr/local/bin/python3", "/usr/bin/python3"])?;
    let supervisor = supervisor.allow_controlled_fixture(&python)?;
    // Only a fresh explicit fixture directory is writable. Never initialize or
    // overwrite a user's existing repository/database as a side effect.
    fs::create_dir(&root)?;
    let root = fs::canonicalize(root)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700))?;
    }
    let repository = root.join("repository");
    fs::create_dir(&repository)?;
    let commit = fixture_repository(&git, &repository)?;
    let database = root.join("state.sqlite3");
    harness_adapters::native_control::prepare_database_file(&database)?;
    let store = SqliteStore::open(&database)?;
    store.install_policy(native_fixture::policy()).await?;
    let policy = store.current_policy(command.scope.project_id()).await?;
    let stages = NativeFixture::new(
        git,
        python,
        repository,
        commit,
        root.join("execution"),
        policy.digest,
        match scenario {
            Scenario::Pass => FixtureScenario::Pass,
            Scenario::Fail => FixtureScenario::Fail,
            Scenario::Missing => FixtureScenario::Missing,
            Scenario::MalformedChecker => FixtureScenario::MalformedChecker,
        },
    );
    let checkpoints = Faults(fault);
    let executor = NativeRunExecutor {
        store: &store,
        maintenance: &store,
        policies: &store,
        builder: &stages,
        checker: &stages,
        execution: NativeExecutionDriver::new(
            &store,
            &store,
            &supervisor,
            &stages,
            &checkpoints,
        ),
    };
    let principal = AuthenticatedPrincipal::local_owner(PrincipalId::new("local-owner")?);
    let result = executor.run_once(&principal, command).await?;
    let accepted = result.view.state == PersistedRunState::Accepted && result.native_complete;
    let view = store.load_run(&run_id).await?;
    let operations = store.list_native(view.scope.run_id()).await?;
    let report = json!({"schema_version":1,"profile":"controlled-native-fixture","live_engine":false,"security_isolation":false,"accepted":accepted,"native_complete":result.native_complete,"state":format!("{:?}",view.state),"run_id":view.scope.run_id().as_str(),"database":database,"candidate":view.current_candidate.as_ref().map(CandidateId::as_str),"decision_count":view.decision_count,"evidence_count":view.evidence_count,"charged_tokens":view.charged_tokens,"operations":operations.iter().map(operation_json).collect::<Vec<_>>(),"detail_code":result.detail_code});
    let bytes = serde_json::to_vec_pretty(&report)?;
    fs::write(root.join("result.json"), &bytes)?;
    println!("{}", String::from_utf8(bytes)?);
    Ok(if accepted { 0 } else { 2 })
}

async fn inspect(database: &Path, run: &str) -> Result<u8, Box<dyn std::error::Error>> {
    let run = RunId::new(run)?;
    let store = SqliteStore::open_read_only(database)?;
    report_inventory(&store, &run).await
}

async fn reconcile(database: &Path, run: &str) -> Result<u8, Box<dyn std::error::Error>> {
    let run = RunId::new(run)?;
    let database = harness_adapters::native_control::canonical_database_path(database)?;
    if !database.is_file() {
        return Err("database does not exist".into());
    }
    let store = SqliteStore::open(&database)?;
    let view = store.load_run(&run).await?;
    let policy = store.current_policy(view.scope.project_id()).await?;
    // Local CLI is the trusted local-owner composition root. A network
    // request must use native_control authentication, never this constructor.
    let principal = AuthenticatedPrincipal::local_owner(PrincipalId::new("local-owner")?);
    if policy.owner != *principal.id() {
        return Err("local principal does not own this policy".into());
    }
    let supervisor = NativeProcessSupervisor::new();
    let hasher = harness_adapters::sqlite::native_inventory::Sha256InventoryHasher;
    let reconciler = NativeReconciler {
        inspection: NativeInventoryReader {
            reader: &store,
            inventory: &supervisor,
        },
        observations: &store,
        hasher: &hasher,
    };
    reconciler.reconcile_run(&principal, &run).await?;
    report_inventory(&store, &run).await
}

async fn report_inventory(
    store: &(impl RunReader + NativeOperationReader),
    run: &RunId,
) -> Result<u8, Box<dyn std::error::Error>> {
    let view = store.load_run(run).await?;
    let operations = store.list_native(run).await?;
    let supervisor = NativeProcessSupervisor::new();
    let inspector = NativeInventoryReader {
        reader: store,
        inventory: &supervisor,
    };
    let mut inventory = Vec::new();
    for operation in &operations {
        let report = inspector.inspect(&operation.operation_id).await?;
        inventory.push(json!({"operation_id":operation.operation_id,"inventory":format!("{:?}",report.inventory)}));
    }
    println!(
        "{}",
        serde_json::to_string_pretty(
            &json!({"schema_version":1,"run_id":run.as_str(),"state":format!("{:?}",view.state),"reconciliation":"no_automatic_retry_or_inferred_effect","operations":operations.iter().map(operation_json).collect::<Vec<_>>(),"inventory":inventory})
        )?
    );
    Ok(0)
}
fn operation_json(
    view: &harness_application::native_journal::NativeOperationView,
) -> serde_json::Value {
    json!({"operation_id":view.operation_id,"role":view.role,"profile":view.profile,"state":format!("{:?}",view.state),"revision":view.revision,"fence":view.fence,"request_digest":view.request_digest.as_str(),"process_identity":view.process_identity,"teardown_confirmed":view.teardown_confirmed,"effect_digest":view.effect_digest.as_ref().map(Digest::as_str),"usage_complete":view.usage_complete,"observed_tokens":view.observed_tokens,"quarantined":view.quarantined,"observations":view.observations})
}
pub(crate) fn tool(paths: &[&str]) -> Result<PathBuf, Box<dyn std::error::Error>> {
    paths
        .iter()
        .map(PathBuf::from)
        .find(|path| path.is_file())
        .ok_or_else(|| "required fixture tool unavailable".into())
        .and_then(|path| fs::canonicalize(path).map_err(Into::into))
}
pub(crate) fn fixture_repository(
    git: &Path,
    repository: &Path,
) -> Result<String, Box<dyn std::error::Error>> {
    let invoke = |args: &[&str]| -> Result<String, Box<dyn std::error::Error>> {
        let output = Command::new(git)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", "/nonexistent")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .arg("-C")
            .arg(repository)
            .args(args)
            .output()?;
        if !output.status.success() {
            return Err("trusted Git fixture setup failed".into());
        }
        Ok(String::from_utf8(output.stdout)?.trim().into())
    };
    invoke(&["init", "--quiet"])?;
    fs::write(repository.join("value.txt"), "0\n")?;
    invoke(&["add", "value.txt"])?;
    invoke(&[
        "-c",
        "user.name=Native Fixture",
        "-c",
        "user.email=fixture@example.invalid",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "--quiet",
        "-m",
        "Tạo fixture native",
    ])?;
    invoke(&["rev-parse", "HEAD"])
}
