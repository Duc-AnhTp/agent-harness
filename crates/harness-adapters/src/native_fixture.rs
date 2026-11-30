//! An explicit controlled native fixture: real child processes, files, Git
//! objects and checker, with no model call and no claimed security isolation.
use crate::checker::{self, CHECKER_SCRIPT};
use crate::git_snapshot::{self, BaseIdentity, FrozenSnapshot};
use crate::native_process::{executable_digest, request_digest};
use crate::process_receipt;
use crate::records::{digest_bytes, invalid, parse_contract, PolicyConfiguration};
use harness_application::authorization::ExecutionBoundary;
use harness_application::execution::{BoxFuture, SessionScope};
use harness_application::native_journal::NativeMetering;
use harness_application::native_process::{
    IsolationProfile, ProcessCancellation, ProcessReceipt, SpawnRequest,
};
use harness_application::native_run::{
    NativeBuilderStage, NativeBuiltCandidate, NativeCheckerStage, NativeExecutionSpec,
    NativeRunCommand, NativeVerifiedCandidate, ProcessReceiptCodec,
};
use harness_application::persistence::{RunRegistration, StoreError};
use harness_domain::*;
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

const FIXTURE_PROJECT: &str = "native-fixture-project";
const FIXTURE_ENGINE: &str = "native-fixture";

const BUILDER_SCRIPT: &str = r#"import json,pathlib,sys
cfg=json.load(sys.stdin)
root=pathlib.Path.cwd()
target=root/'value.txt'
if cfg['scenario']=='missing':
    target.unlink(missing_ok=True)
else:
    target.write_text('42\n' if cfg['scenario']=='pass' else '41\n',encoding='utf-8')
count=root/'effect-count.txt'
previous=int(count.read_text()) if count.exists() else 0
count.write_text(str(previous+1),encoding='utf-8')
print('{"schema_version":1,"completed":true}')
"#;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FixtureScenario {
    Pass,
    Fail,
    Missing,
    MalformedChecker,
}
#[derive(Clone)]
pub struct NativeFixture {
    pub git: PathBuf,
    pub python: PathBuf,
    pub repository: PathBuf,
    pub commit: String,
    pub root: PathBuf,
    pub policy_digest: Digest,
    pub scenario: FixtureScenario,
    state: Arc<Mutex<FixtureState>>,
}
#[derive(Default)]
struct FixtureState {
    base: Option<BaseIdentity>,
    snapshot: Option<FrozenSnapshot>,
}
impl NativeFixture {
    pub fn new(
        git: PathBuf,
        python: PathBuf,
        repository: PathBuf,
        commit: String,
        root: PathBuf,
        policy_digest: Digest,
        scenario: FixtureScenario,
    ) -> Self {
        Self {
            git,
            python,
            repository,
            commit,
            root,
            policy_digest,
            scenario,
            state: Arc::new(Mutex::new(FixtureState::default())),
        }
    }
    fn builder(&self) -> PathBuf {
        self.root.join("builder")
    }
    fn snapshot(&self) -> Result<FrozenSnapshot, StoreError> {
        self.state
            .lock()
            .map_err(|_| invalid("fixture state poisoned"))?
            .snapshot
            .clone()
            .ok_or_else(|| invalid("candidate has not been frozen"))
    }
    fn prepare_builder_sync(
        &self,
        scope: &ExecutionScope,
    ) -> Result<NativeExecutionSpec, StoreError> {
        fs::create_dir(&self.root).map_err(invalid)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&self.root, fs::Permissions::from_mode(0o700)).map_err(invalid)?;
        }
        fs::create_dir(self.root.join("control")).map_err(invalid)?;
        write_script(
            &self.root.join("control/builder.py"),
            BUILDER_SCRIPT.as_bytes(),
        )?;
        write_script(
            &self.root.join("control/checker.py"),
            CHECKER_SCRIPT.as_bytes(),
        )?;
        let base = git_snapshot::export_commit(
            &self.git,
            &self.repository,
            &self.commit,
            &self.builder(),
        )?;
        let workspace_digest = git_snapshot::tree_digest(&self.builder(), &base)?;
        self.state
            .lock()
            .map_err(|_| invalid("fixture state poisoned"))?
            .base = Some(base);
        let scenario = match self.scenario {
            FixtureScenario::Pass | FixtureScenario::MalformedChecker => "pass",
            FixtureScenario::Fail => "fail",
            FixtureScenario::Missing => "missing",
        };
        let input = serde_json::to_vec(&json!({"scenario":scenario})).map_err(invalid)?;
        let request = self.request(&self.builder(), "builder.py", input, true)?;
        let binding = SessionScope {
            engine_id: EngineId::new("native-fixture").map_err(invalid)?,
            engine_version: "controlled-fixture-v1".into(),
            auth_profile: "controlled-fixture".into(),
            project_id: scope.project_id().clone(),
            workspace_id: self.builder().display().to_string(),
            role: policy::Role::Builder,
            policy_digest: self.policy_digest.clone(),
        };
        Ok(NativeExecutionSpec {
            request_digest: request_digest(&request).map_err(invalid)?,
            request,
            binding,
            workspace_digest,
            profile: "controlled-fixture".into(),
            model: None,
            metering: NativeMetering::UnmeteredFixture,
        })
    }
    fn request(
        &self,
        workspace: &Path,
        script: &str,
        stdin: Vec<u8>,
        writable: bool,
    ) -> Result<SpawnRequest, StoreError> {
        let executable = fs::canonicalize(&self.python).map_err(invalid)?;
        let workspace = fs::canonicalize(workspace).map_err(invalid)?;
        let script = fs::canonicalize(self.root.join("control").join(script)).map_err(invalid)?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(invalid)?
            .as_millis();
        let deadline = u64::try_from(now)
            .map_err(invalid)?
            .checked_add(10_000)
            .ok_or_else(|| invalid("clock overflow"))?;
        Ok(SpawnRequest {
            executable_digest: executable_digest(&executable).map_err(invalid)?,
            executable,
            args: vec![
                "-I".into(),
                "-S".into(),
                script
                    .to_str()
                    .ok_or_else(|| invalid("script path not UTF8"))?
                    .into(),
            ],
            stdin,
            cwd: workspace.clone(),
            workspace,
            workspace_writable: writable,
            read_only_paths: vec![script],
            writable_paths: vec![],
            environment: BTreeMap::new(),
            deadline_unix_ms: deadline,
            stdout_limit: 65_536,
            stderr_limit: 8192,
            termination_grace_ms: 150,
            isolation: IsolationProfile::ControlledFixture,
            cancellation: ProcessCancellation::default(),
        })
    }
}

impl NativeBuilderStage for NativeFixture {
    fn prepare_builder(
        &self,
        scope: &ExecutionScope,
        _: &AcceptanceContract,
    ) -> BoxFuture<'_, Result<NativeExecutionSpec, StoreError>> {
        let this = self.clone();
        let scope = scope.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || this.prepare_builder_sync(&scope))
                .await
                .map_err(invalid)?
        })
    }
    fn collect_builder(
        &self,
        scope: &ExecutionScope,
        contract: &AcceptanceContract,
        receipt: &ProcessReceipt,
    ) -> BoxFuture<'_, Result<NativeBuiltCandidate, StoreError>> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Completion {
            schema_version: u32,
            completed: bool,
        }
        let parsed = serde_json::from_slice::<Completion>(&receipt.stdout.bytes)
            .map_err(|_| invalid("native fixture did not produce complete structured output"));
        let usage = process_receipt::unmetered_usage(
            harness_application::native_journal::UNMETERED_FIXTURE_SOURCE,
            &receipt.operation_id,
            receipt,
        );
        let valid = receipt.exit_code == Some(0)
            && receipt.stderr.total_bytes == 0
            && !receipt.stdout.truncated;
        let this = self.clone();
        let scope = scope.clone();
        let contract = contract.clone();
        Box::pin(async move {
            let parsed = parsed?;
            if !valid || parsed.schema_version != 1 || !parsed.completed {
                return Err(invalid("native fixture process incomplete"));
            }
            let usage = usage?;
            tokio::task::spawn_blocking(move || {
                let base = this
                    .state
                    .lock()
                    .map_err(|_| invalid("fixture state poisoned"))?
                    .base
                    .clone()
                    .ok_or_else(|| invalid("base identity missing"))?;
                let snapshot = git_snapshot::freeze(
                    &this.builder(),
                    &this.root.join("candidate"),
                    &base,
                    &scope,
                    &contract,
                )?;
                let result = NativeBuiltCandidate {
                    candidate: snapshot.candidate.clone(),
                    manifest: snapshot.manifest.clone(),
                    usage,
                };
                this.state
                    .lock()
                    .map_err(|_| invalid("fixture state poisoned"))?
                    .snapshot = Some(snapshot);
                Ok(result)
            })
            .await
            .map_err(invalid)?
        })
    }
}

impl NativeCheckerStage for NativeFixture {
    fn prepare_checker(
        &self,
        candidate: &Candidate,
        contract: &AcceptanceContract,
        _: &VerificationProvenance,
    ) -> BoxFuture<'_, Result<NativeExecutionSpec, StoreError>> {
        let this = self.clone();
        let candidate = candidate.clone();
        let contract = contract.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                let snapshot = this.snapshot()?;
                snapshot.verify()?;
                if snapshot.candidate != candidate {
                    return Err(invalid("checker candidate mismatch"));
                }
                let mut request = this.request(
                    &snapshot.root,
                    "checker.py",
                    checker::request_bytes(&candidate, &contract)?,
                    false,
                )?;
                if this.scenario == FixtureScenario::MalformedChecker {
                    request.args = vec![
                        "-I".into(),
                        "-S".into(),
                        "-c".into(),
                        "print('DONE')".into(),
                    ];
                }
                let binding = SessionScope {
                    engine_id: EngineId::new("native-checker").map_err(invalid)?,
                    engine_version: "independent-file-checker-v1".into(),
                    auth_profile: "checker-no-credentials".into(),
                    project_id: candidate.scope().project_id().clone(),
                    workspace_id: snapshot.root.display().to_string(),
                    role: policy::Role::Evaluator,
                    policy_digest: this.policy_digest.clone(),
                };
                Ok(NativeExecutionSpec {
                    request_digest: request_digest(&request).map_err(invalid)?,
                    request,
                    binding,
                    workspace_digest: candidate.manifest_digest().clone(),
                    profile: "native-checker-controlled".into(),
                    model: None,
                    metering: NativeMetering::UnmeteredChecker,
                })
            })
            .await
            .map_err(invalid)?
        })
    }
    fn collect_checker(
        &self,
        candidate: &Candidate,
        contract: &AcceptanceContract,
        provenance: &VerificationProvenance,
        receipt: &ProcessReceipt,
    ) -> BoxFuture<'_, Result<NativeVerifiedCandidate, StoreError>> {
        // The bounded collector verifies immutable bytes again after the process.
        let snapshot = self.snapshot();
        let result = snapshot.and_then(|snapshot| {
            if &snapshot.candidate != candidate {
                return Err(invalid("checker candidate changed"));
            }
            checker::collect(&snapshot, contract, provenance, receipt)
        });
        Box::pin(async move { result })
    }
}

impl ProcessReceiptCodec for NativeFixture {
    fn encode_receipt(&self, receipt: &ProcessReceipt) -> Result<(Digest, Vec<u8>), StoreError> {
        process_receipt::encode_receipt(receipt)
    }
}

/// The fixed fixture policy, shared by both trusted composition roots.
pub fn policy() -> PolicyConfiguration {
    PolicyConfiguration {
        schema_version: 1,
        project_id: FIXTURE_PROJECT.into(),
        revision: 1,
        owner: "local-owner".into(),
        allowed_engines: vec![FIXTURE_ENGINE.into()],
        require_sandbox: false,
        run_token_limit: 1000,
        attempt_token_limit: 500,
    }
}

/// Prepare the complete fixture request before filesystem or database effects.
/// This is a concrete recipe, not a reusable engine configuration or authority.
pub fn run_command(run: &str, title: &str) -> Result<NativeRunCommand, StoreError> {
    let scope = ExecutionScope::new(
        ProjectId::new(FIXTURE_PROJECT).map_err(invalid)?,
        TaskId::new("native-fixture-task").map_err(invalid)?,
        1,
        RunId::new(run).map_err(invalid)?,
        StepExecutionId::new(format!("{run}:implementation")).map_err(invalid)?,
        AttemptId::new(format!("{run}:attempt-1")).map_err(invalid)?,
    )
    .map_err(invalid)?;
    Ok(NativeRunCommand {
        registration: RunRegistration {
            scope: scope.run_scope().clone(),
            title: title.into(),
            contract: contract()?,
        },
        scope,
        engine: EngineId::new(FIXTURE_ENGINE).map_err(invalid)?,
        boundary: ExecutionBoundary::UserProcess,
        builder_tokens: 100,
        verification_tokens: 10,
        verification_id: VerificationId::new(format!("{run}:verification-1")).map_err(invalid)?,
        verifier_execution_id: InvocationId::new(format!("{run}:checker-invocation"))
            .map_err(invalid)?,
        verifier_profile: "native-checker-controlled".into(),
    })
}

pub fn contract() -> Result<AcceptanceContract, StoreError> {
    parse_contract(&serde_json::to_vec(&json!({"schema_version":2,"id":"native-fixture-contract","version":1,"requirements":[{"criterion_id":"value","description":"Frozen value.txt must contain exactly 42 followed by newline","checker":{"verifier_id":"independent-file-checker","version":"1","digest":digest_bytes(CHECKER_SCRIPT.as_bytes())?.as_str()},"expected":{"kind":"boolean","value":true},"coverage":["value.txt"]}]})).map_err(invalid)?)
}
fn write_script(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .map_err(invalid)?;
    file.write_all(bytes).map_err(invalid)?;
    file.sync_all().map_err(invalid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_recipe_preserves_scope_contract_and_budget() {
        let command = run_command("fixture-a", "Fixture title").unwrap();
        assert_eq!(command.scope.run_id().as_str(), "fixture-a");
        assert_eq!(&command.registration.scope, command.scope.run_scope());
        assert_eq!(command.registration.title, "Fixture title");
        assert_eq!(
            command.registration.contract.digest(),
            contract().unwrap().digest()
        );
        assert_eq!(command.engine.as_str(), "native-fixture");
        assert_eq!(command.boundary, ExecutionBoundary::UserProcess);
        assert_eq!(
            (command.builder_tokens, command.verification_tokens),
            (100, 10)
        );
        assert_eq!(command.verification_id.as_str(), "fixture-a:verification-1");
        assert_eq!(
            command.verifier_execution_id.as_str(),
            "fixture-a:checker-invocation"
        );
        let configuration = policy();
        assert_eq!(
            configuration.project_id,
            command.scope.project_id().as_str()
        );
        assert_eq!(
            configuration.allowed_engines,
            vec![command.engine.to_string()]
        );
        assert!(!configuration.require_sandbox);
    }

    #[test]
    fn fixture_recipe_validates_derived_identifiers_without_io() {
        assert!(run_command("", "Fixture").is_err());
        assert!(run_command("bad\nrun", "Fixture").is_err());
        let too_long = "x".repeat(255);
        assert!(RunId::new(too_long.as_str()).is_ok());
        assert!(run_command(&too_long, "Fixture").is_err());
    }
}
