use clap::{Parser, Subcommand, ValueEnum};
use harness_adapters::catalog::ENGINE_CATALOG;
use harness_adapters::engine_protocol::WatchCancellation;
use harness_adapters::records::parse_contract;
use harness_adapters::sqlite::SqliteStore;
use harness_adapters::synthetic::{self, Scenario};
use harness_application::authorization::{
    AuthenticatedPrincipal, ExecutionBoundary, PolicyRepository,
};
use harness_application::execution::{EngineSelection, ExecutionRequest, SessionScope};
use harness_application::persistence::{PersistedRunState, RunReader, RunView, StoreError};
use harness_application::run_executor::{RunCommand, RunExecutor};
use harness_domain::{EngineId, InvocationId, PrincipalId, RunId, VerificationId};
use harness_protocol::{DemoResult, SCHEMA_VERSION};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::time::{SystemTime, UNIX_EPOCH};
mod native;
mod native_controller;

#[derive(Parser)]
#[command(
    name = "harness",
    version,
    about = "Rust Agent Harness — durable state and controlled native fixtures"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    /// Native process, durable journal and independent verification operations.
    Native {
        #[command(subcommand)]
        command: native::NativeCommand,
    },
    /// Demonstrate persisted state/evidence/budget; no live agent is invoked.
    Demo {
        #[arg(long, value_enum, default_value = "pass")]
        scenario: DemoScenario,
        #[arg(long, default_value = "harness-demo.sqlite3")]
        database: PathBuf,
    },
    /// Reopen a durable run without dispatching or retrying anything.
    Status {
        #[arg(long)]
        database: PathBuf,
        #[arg(long)]
        run: String,
    },
    /// Explicitly upgrade an existing durable database; never creates a missing file.
    Migrate {
        #[arg(long)]
        database: PathBuf,
    },
    /// Runtime engines stay disabled until installed CLI conformance passes.
    Engines,
    /// Validate and hash the schema-v2 acceptance contract.
    CheckContract { file: PathBuf },
    /// Print input digests and criterion references for a proposed plan.
    PlanningContext {
        #[arg(long)]
        policy: PathBuf,
        #[arg(long)]
        contract: PathBuf,
        #[arg(long)]
        routes: PathBuf,
    },
    /// Validate a local plan proposal and optionally render a Builder handoff.
    /// Read-only; does not authorize or dispatch any execution.
    CheckPlan {
        file: PathBuf,
        #[arg(long)]
        policy: PathBuf,
        #[arg(long)]
        contract: PathBuf,
        #[arg(long)]
        routes: PathBuf,
        #[arg(long)]
        step: Option<String>,
    },
    /// Approve a single-step plan for an existing ready task. Local owner only.
    /// No dispatch; migrate the existing DB explicitly first.
    ApprovePlan {
        file: PathBuf,
        #[arg(long)]
        database: PathBuf,
        #[arg(long)]
        run: String,
        #[arg(long)]
        routes: PathBuf,
    },
    /// Inspect a stored approved step. Read-only, not an admission permit.
    InspectPlanStep {
        #[arg(long)]
        database: PathBuf,
        #[arg(long)]
        run: String,
        #[arg(long)]
        step: String,
    },
}
#[derive(Clone, Copy, ValueEnum)]
enum DemoScenario {
    Pass,
    Fail,
    Missing,
    Stale,
    Unknown,
    Denied,
}
impl From<DemoScenario> for Scenario {
    fn from(value: DemoScenario) -> Self {
        match value {
            DemoScenario::Pass => Self::Pass,
            DemoScenario::Fail => Self::Fail,
            DemoScenario::Missing => Self::Missing,
            DemoScenario::Stale => Self::Stale,
            DemoScenario::Unknown => Self::Unknown,
            DemoScenario::Denied => Self::Denied,
        }
    }
}
#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    match execute(Cli::parse()).await {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!(
                "{}",
                serde_json::json!({"schema_version":SCHEMA_VERSION,"error":error.to_string()})
            );
            ExitCode::from(3)
        }
    }
}
async fn execute(cli: Cli) -> Result<u8, Box<dyn std::error::Error>> {
    match cli.command {
        Command::Native { command } => native::execute(command).await,
        Command::Engines => {
            let engines:Vec<_>=ENGINE_CATALOG.iter().map(|e|serde_json::json!({"id":e.id,"executable":e.executable,"implementation":"offline_protocol_only","local_capabilities":"unprobed","execution_enabled":false,"planned_transport":e.planned_transport})).collect();
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &serde_json::json!({"schema_version":SCHEMA_VERSION,"engines":engines})
                )?
            );
            Ok(0)
        }
        Command::CheckContract { file } => {
            let contract = parse_contract(&std::fs::read(file)?)?;
            println!(
                "{}",
                serde_json::json!({"schema_version":SCHEMA_VERSION,"valid":true,"contract_id":contract.id().as_str(),"version":contract.version(),"digest":contract.digest().as_str(),"required_checks":contract.requirements().count()})
            );
            Ok(0)
        }
        Command::PlanningContext {
            policy,
            contract,
            routes,
        } => {
            let report = harness_adapters::plan_input::planning_context(
                &read_planning_input(&policy)?,
                &read_planning_input(&contract)?,
                &read_planning_input(&routes)?,
            )?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            Ok(0)
        }
        Command::CheckPlan {
            file,
            policy,
            contract,
            routes,
            step,
        } => {
            let report = harness_adapters::plan_input::check_plan(
                &read_planning_input(&file)?,
                &read_planning_input(&policy)?,
                &read_planning_input(&contract)?,
                &read_planning_input(&routes)?,
                step.as_deref(),
            )?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            Ok(0)
        }
        Command::ApprovePlan {
            file,
            database,
            run,
            routes,
        } => {
            let run = RunId::new(run)?;
            let principal = AuthenticatedPrincipal::local_owner(PrincipalId::new("local-owner")?);
            let report = SqliteStore::approve_plan_existing(
                database,
                principal,
                run,
                read_planning_input(&file)?,
                read_planning_input(&routes)?,
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            Ok(0)
        }
        Command::InspectPlanStep {
            database,
            run,
            step,
        } => {
            let report = SqliteStore::inspect_plan_step(database, RunId::new(run)?, step).await?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            Ok(0)
        }
        Command::Status { database, run } => {
            let run = RunId::new(run)?;
            let store = SqliteStore::open_read_only(&database)?;
            let view = store.load_run(&run).await?;
            print_view(view, &database, None)?;
            Ok(0)
        }
        Command::Migrate { database } => {
            SqliteStore::migrate_existing(&database)?;
            println!(
                "{}",
                serde_json::json!({"schema_version": SCHEMA_VERSION, "migration_completed": true})
            );
            Ok(0)
        }
        Command::Demo { scenario, database } => demo(scenario.into(), database).await,
    }
}
// The operator supplies local, trusted file paths. This is a bounded read,
// not a sandbox for concurrent adversarial replacement of filesystem entries.
fn read_planning_input(path: &std::path::Path) -> std::io::Result<Vec<u8>> {
    use std::io::{Error, ErrorKind, Read};
    let limit = harness_adapters::plan_input::MAX_PLANNING_INPUT_BYTES;
    let metadata = std::fs::symlink_metadata(path)?;
    if !metadata.is_file() || metadata.len() > limit as u64 {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "invalid planning input file",
        ));
    }
    let file = std::fs::File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "invalid planning input file",
        ));
    }
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "planning input exceeds byte limit",
        ));
    }
    Ok(bytes)
}

async fn demo(scenario: Scenario, database: PathBuf) -> Result<u8, Box<dyn std::error::Error>> {
    let store = SqliteStore::open(&database)?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let scope = synthetic::scope(
        &format!("demo-{}-{stamp}", std::process::id()),
        &format!("attempt-{}-{stamp}", std::process::id()),
    )?;
    match store.current_policy(scope.project_id()).await {
        Ok(_) => {}
        Err(StoreError::NotFound) => {
            store.install_policy(synthetic::policy()).await?;
        }
        Err(e) => return Err(e.into()),
    }
    let contract = synthetic::contract()?;
    let principal =
        AuthenticatedPrincipal::local_owner(PrincipalId::new(if scenario == Scenario::Denied {
            "untrusted-client"
        } else {
            "local-owner"
        })?);
    let policy = store.current_policy(scope.project_id()).await?;
    let engine = EngineId::new("synthetic")?;
    let command = RunCommand {
        registration: synthetic::registration(&scope, contract),
        request: ExecutionRequest {
            scope: scope.clone(),
            selection: EngineSelection {
                engine_id: engine.clone(),
                model: None,
                reasoning_effort: None,
                auth_profile: "synthetic".into(),
            },
            session_scope: SessionScope {
                engine_id: engine,
                engine_version: "synthetic-v2".into(),
                auth_profile: "synthetic".into(),
                project_id: scope.project_id().clone(),
                workspace_id: format!("{}:fixture", scope.run_id()),
                role: harness_domain::policy::Role::Builder,
                policy_digest: policy.digest,
            },
            resume: None,
            prompt: "synthetic demonstration only".into(),
            deadline: Instant::now() + Duration::from_secs(60),
            cancellation: Arc::new(WatchCancellation::new()),
        },
        boundary: ExecutionBoundary::Synthetic,
        builder_tokens: 500,
        verification_tokens: 20,
        verification_id: VerificationId::new(format!("{}:qa", scope.attempt_id()))?,
        verifier_execution_id: InvocationId::new(format!("{}:qa-execution", scope.attempt_id()))?,
        verifier_profile: "synthetic".into(),
    };
    let stages = synthetic::SyntheticStages(scenario);
    let result = RunExecutor::new(&store, &store)
        .run_once(&principal, command, &stages, &stages)
        .await?;
    let code = match result.view.state {
        PersistedRunState::Accepted => 0,
        PersistedRunState::NeedsRepair => 2,
        _ => 3,
    };
    print_view(result.view, &database, result.detail)?;
    Ok(code)
}

fn print_view(
    view: RunView,
    database: &std::path::Path,
    detail: Option<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    let status = match view.state {
        PersistedRunState::Ready => "ready",
        PersistedRunState::Running => "running",
        PersistedRunState::AwaitingVerification => "awaiting_verification",
        PersistedRunState::Accepted => "accepted",
        PersistedRunState::NeedsRepair => "needs_repair",
        PersistedRunState::Blocked => "blocked",
        PersistedRunState::OutcomeUnknown => "outcome_unknown",
        PersistedRunState::Cancelled => "cancelled",
    };
    let result = DemoResult {
        schema_version: SCHEMA_VERSION,
        synthetic: true,
        persistence: "sqlite_wal".into(),
        database: database.display().to_string(),
        run_id: view.scope.run_id().to_string(),
        status: status.into(),
        accepted: view.state == PersistedRunState::Accepted,
        revision: view.revision,
        events: view.event_count,
        evidence: view.evidence_count,
        decisions: view.decision_count,
        charged_tokens: view.charged_tokens,
        token_limit: view.token_limit,
        monetary_cost: None,
        detail,
    };
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}
