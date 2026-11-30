use std::process::Command;

fn harness(args: &[&str], directory: &std::path::Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_harness"))
        .args(args)
        .current_dir(directory)
        .output()
        .expect("run harness binary")
}
#[test]
fn synthetic_acceptance_and_budget_survive_a_second_cli_process() {
    let dir = tempfile::tempdir().unwrap();
    let output = harness(&["demo", "--scenario", "pass"], dir.path());
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["accepted"], true);
    assert_eq!(result["synthetic"], true);
    assert_eq!(result["persistence"], "sqlite_wal");
    assert_eq!(result["charged_tokens"], 120);
    assert!(result["monetary_cost"].is_null());
    let second = harness(
        &[
            "status",
            "--database",
            "harness-demo.sqlite3",
            "--run",
            result["run_id"].as_str().unwrap(),
        ],
        dir.path(),
    );
    assert!(second.status.success());
    let restored: serde_json::Value = serde_json::from_slice(&second.stdout).unwrap();
    for field in [
        "run_id",
        "status",
        "revision",
        "events",
        "evidence",
        "decisions",
        "charged_tokens",
    ] {
        assert_eq!(result[field], restored[field], "{field}");
    }
}
#[test]
fn failed_missing_stale_and_unknown_are_distinct_non_successes() {
    for (scenario, expected, status, budget) in [
        ("fail", 2, "needs_repair", 120),
        ("missing", 3, "blocked", 120),
        ("stale", 3, "blocked", 120),
        ("unknown", 3, "outcome_unknown", 500),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let output = harness(&["demo", "--scenario", scenario], dir.path());
        assert_eq!(
            output.status.code(),
            Some(expected),
            "{scenario}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(result["accepted"], false);
        assert_eq!(result["status"], status);
        assert_eq!(result["charged_tokens"], budget);
    }
}
#[test]
fn catalog_never_enables_unprobed_runtime_engines() {
    let dir = tempfile::tempdir().unwrap();
    let output = harness(&["engines"], dir.path());
    assert!(output.status.success());
    let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let engines = result["engines"].as_array().unwrap();
    assert_eq!(engines.len(), 3);
    for engine in engines {
        assert_eq!(engine["execution_enabled"], false);
        assert_eq!(engine["local_capabilities"], "unprobed");
        assert_eq!(engine["implementation"], "offline_protocol_only");
    }
}
#[test]
fn client_command_cannot_inject_policy_principal_or_acceptance() {
    for key in [
        "policy",
        "principal",
        "role",
        "allowed_actions",
        "accepted",
        "sandbox_verified",
    ] {
        let mut value = serde_json::json!({"schema_version":2,"project_id":"p","task_id":"t","task_version":1,"requested_engine":null});
        value[key] = serde_json::json!(true);
        assert!(
            serde_json::from_value::<harness_protocol::StartRunRequest>(value).is_err(),
            "{key}"
        );
    }
}

#[test]
fn denied_demo_has_no_success_or_registered_run_response() {
    let dir = tempfile::tempdir().unwrap();
    let output = harness(&["demo", "--scenario", "denied"], dir.path());
    assert_eq!(output.status.code(), Some(3));
    assert!(
        output.stdout.is_empty(),
        "a denied request must not return a RunView"
    );
    let error: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    assert!(error["error"]
        .as_str()
        .unwrap()
        .contains("AuthorizationDenied"));
    assert!(error.get("run_id").is_none());
}

#[test]
fn status_and_inspect_validate_id_before_database_io() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("missing.db");
    for command in [vec!["status"], vec!["native", "inspect"]] {
        let mut args = command;
        args.extend(["--database", "missing.db", "--run", " invalid "]);
        let output = harness(&args, dir.path());
        assert_eq!(output.status.code(), Some(3));
        assert!(String::from_utf8_lossy(&output.stderr).contains("identifier must be"));
        assert!(!path.exists());
    }
    for command in [vec!["status"], vec!["native", "inspect"]] {
        let mut args = command;
        args.extend(["--database", "missing.db", "--run", "valid"]);
        assert_eq!(harness(&args, dir.path()).status.code(), Some(3));
        assert!(!path.exists());
    }
    assert_eq!(
        harness(&["migrate", "--database", "missing.db"], dir.path())
            .status
            .code(),
        Some(3)
    );
    assert!(!path.exists());
}

#[test]
fn query_does_not_mutate_existing_business_state_or_database_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let output = harness(&["demo", "--scenario", "pass"], dir.path());
    assert!(output.status.success());
    let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let run = result["run_id"].as_str().unwrap();
    let path = dir.path().join("harness-demo.sqlite3");
    let bytes = std::fs::read(&path).unwrap();
    for command in [vec!["status"], vec!["native", "inspect"]] {
        let mut args = command;
        args.extend(["--database", "harness-demo.sqlite3", "--run", run]);
        assert!(harness(&args, dir.path()).status.success());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }
}

#[test]
fn fixture_rejects_invalid_derived_id_before_creating_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let run = "x".repeat(240);
    let output = harness(
        &["native", "fixture", "--root", "never-create", "--run", &run],
        dir.path(),
    );
    assert_eq!(output.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&output.stderr).contains("identifier must be"));
    assert!(!dir.path().join("never-create").exists());
}

#[test]
fn check_plan_reads_local_inputs_without_creating_state_or_authority() {
    let dir = tempfile::tempdir().unwrap();
    let inputs = [
        (
            "plan.json",
            include_bytes!("../../../examples/plan-proposal.json").as_slice(),
        ),
        (
            "policy.json",
            include_bytes!("../../../examples/planning-policy.json").as_slice(),
        ),
        (
            "contract.json",
            include_bytes!("../../../examples/contract.json").as_slice(),
        ),
        (
            "routes.json",
            include_bytes!("../../../examples/role-routes.json").as_slice(),
        ),
    ];
    for (name, bytes) in inputs {
        std::fs::write(dir.path().join(name), bytes).unwrap();
    }
    let context = harness(
        &[
            "planning-context",
            "--policy",
            "policy.json",
            "--contract",
            "contract.json",
            "--routes",
            "routes.json",
        ],
        dir.path(),
    );
    assert!(context.status.success());
    let context: serde_json::Value = serde_json::from_slice(&context.stdout).unwrap();
    assert_eq!(context["plan_validated"], false);
    assert_eq!(context["execution_authorized"], false);
    let args = [
        "check-plan",
        "plan.json",
        "--policy",
        "policy.json",
        "--contract",
        "contract.json",
        "--routes",
        "routes.json",
        "--step",
        "S02",
    ];
    let output = harness(&args, dir.path());
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["execution_authorized"], false);
    assert_eq!(report["handoff"]["step_id"], "S02");
    assert_eq!(report["routes_digest"], context["routes_digest"]);
    assert_eq!(report["policy_digest"], context["policy_digest"]);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), inputs.len());
    for (name, bytes) in inputs {
        assert_eq!(std::fs::read(dir.path().join(name)).unwrap(), bytes);
    }
    std::fs::write(dir.path().join("plan.json"), b"{}").unwrap();
    let output = harness(&args, dir.path());
    assert_eq!(output.status.code(), Some(3));
    assert!(output.stdout.is_empty());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), inputs.len());
}
