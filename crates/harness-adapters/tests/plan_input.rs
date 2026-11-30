use harness_adapters::plan_input::{check_plan, planning_context, MAX_PLANNING_INPUT_BYTES};
use harness_adapters::records::{digest_bytes, parse_contract};
use serde_json::{json, Value};

const PLAN: &[u8] = include_bytes!("../../../examples/plan-proposal.json");
const POLICY: &[u8] = include_bytes!("../../../examples/planning-policy.json");
const CONTRACT: &[u8] = include_bytes!("../../../examples/contract.json");
const ROUTES: &[u8] = include_bytes!("../../../examples/role-routes.json");

fn plan() -> Value {
    serde_json::from_slice(PLAN).unwrap()
}
fn routes() -> Value {
    serde_json::from_slice(ROUTES).unwrap()
}
fn rejected(proposal: Value) {
    assert!(check_plan(
        &serde_json::to_vec(&proposal).unwrap(),
        POLICY,
        CONTRACT,
        ROUTES,
        None
    )
    .is_err());
}

#[test]
fn validates_example_and_exports_non_authorizing_handoff() {
    let result = check_plan(PLAN, POLICY, CONTRACT, ROUTES, Some("S02")).unwrap();
    assert_eq!(result["valid"], true);
    assert_eq!(result["accepted"], false);
    assert_eq!(result["execution_authorized"], false);
    assert_eq!(result["live_capability_verified"], false);
    let handoff = &result["handoff"];
    assert_eq!(handoff["step_id"], "S02");
    assert_eq!(handoff["depends_on"], json!(["S01"]));
    assert!(handoff["dependencies_satisfied"].is_null());
    assert_eq!(handoff["execution_authorized"], false);
    assert_eq!(handoff["builder"]["engine"], "codex");
    assert_eq!(handoff["plan_digest"], digest_bytes(PLAN).unwrap().as_str());
    assert_eq!(
        handoff["routes_digest"],
        digest_bytes(ROUTES).unwrap().as_str()
    );
    assert_eq!(
        handoff["contract_digest"],
        parse_contract(CONTRACT).unwrap().digest().as_str()
    );
    assert!(handoff.get("native_session_id").is_none());
    assert!(handoff["builder"].get("auth_profile").is_none());
}

#[test]
fn no_step_requested_or_unknown_step() {
    assert!(check_plan(PLAN, POLICY, CONTRACT, ROUTES, None).unwrap()["handoff"].is_null());
    assert!(check_plan(PLAN, POLICY, CONTRACT, ROUTES, Some("missing")).is_err());
}

#[test]
fn rejects_stale_identity_or_zero_revision() {
    for field in ["policy_digest", "contract_digest", "routes_digest"] {
        let mut proposal = plan();
        proposal[field] = json!("0".repeat(64));
        rejected(proposal);
    }
    for field in ["task_version", "plan_revision", "schema_version"] {
        let mut proposal = plan();
        proposal[field] = json!(0);
        rejected(proposal);
    }
    let mut proposal = plan();
    proposal["project_id"] = json!("another-project");
    rejected(proposal);
}

#[test]
fn exact_route_bytes_are_bound_even_if_semantics_match() {
    let mut changed = ROUTES.to_vec();
    changed.push(b' ');
    assert!(check_plan(PLAN, POLICY, CONTRACT, &changed, None).is_err());
}

#[test]
fn policy_allowlist_is_checked_for_every_role_after_rebinding_routes() {
    for role in ["planner", "builder", "evaluator"] {
        let mut route = routes();
        route[role]["engine"] = json!("not-permitted");
        let route_bytes = serde_json::to_vec(&route).unwrap();
        let mut proposal = plan();
        proposal["routes_digest"] = json!(digest_bytes(&route_bytes).unwrap().as_str());
        assert!(check_plan(
            &serde_json::to_vec(&proposal).unwrap(),
            POLICY,
            CONTRACT,
            &route_bytes,
            None
        )
        .is_err());
    }
}

#[test]
fn route_scope_and_profile_are_checked_after_rebinding() {
    for (field, value) in [("project_id", json!("other")), ("schema_version", json!(2))] {
        let mut route = routes();
        route[field] = value;
        let route_bytes = serde_json::to_vec(&route).unwrap();
        let mut proposal = plan();
        proposal["routes_digest"] = json!(digest_bytes(&route_bytes).unwrap().as_str());
        assert!(check_plan(
            &serde_json::to_vec(&proposal).unwrap(),
            POLICY,
            CONTRACT,
            &route_bytes,
            None
        )
        .is_err());
    }
    let mut route = routes();
    route["builder"]["auth_profile"] = json!("");
    let route_bytes = serde_json::to_vec(&route).unwrap();
    let mut proposal = plan();
    proposal["routes_digest"] = json!(digest_bytes(&route_bytes).unwrap().as_str());
    assert!(check_plan(
        &serde_json::to_vec(&proposal).unwrap(),
        POLICY,
        CONTRACT,
        &route_bytes,
        None
    )
    .is_err());
}

#[test]
fn planner_cannot_supply_routes_or_acceptance_or_session_authority() {
    for field in [
        "routes",
        "accepted",
        "native_session_id",
        "max_repair_attempts",
        "allowed_paths",
        "credentials",
    ] {
        let mut proposal = plan();
        proposal[field] = json!(true);
        rejected(proposal);
    }
    let mut proposal = plan();
    proposal["steps"][0]["expected"] = json!(0);
    rejected(proposal);
    let mut route = routes();
    route["builder"]["native_session_id"] = json!("other-session");
    let route_bytes = serde_json::to_vec(&route).unwrap();
    let mut proposal = plan();
    proposal["routes_digest"] = json!(digest_bytes(&route_bytes).unwrap().as_str());
    assert!(check_plan(
        &serde_json::to_vec(&proposal).unwrap(),
        POLICY,
        CONTRACT,
        &route_bytes,
        None
    )
    .is_err());
}

#[test]
fn rejects_missing_self_forward_and_duplicate_dependencies() {
    for dependencies in [json!(["unknown"]), json!(["S02"]), json!(["S01", "S01"])] {
        let mut proposal = plan();
        proposal["steps"][1]["depends_on"] = dependencies;
        rejected(proposal);
    }
    let mut proposal = plan();
    proposal["steps"][0]["depends_on"] = json!(["S02"]);
    rejected(proposal);
}

#[test]
fn rejects_duplicate_step_id_and_out_of_bounds_step_count() {
    let mut proposal = plan();
    proposal["steps"][1]["id"] = json!("S01");
    rejected(proposal);
    let mut proposal = plan();
    proposal["steps"] = json!([]);
    rejected(proposal);
    let mut proposal = plan();
    proposal["steps"] = json!(vec![proposal["steps"][0].clone(); 65]);
    rejected(proposal);
}

#[test]
fn rejects_nonportable_paths_and_case_duplicate_paths() {
    for path in [
        "../src",
        "/src",
        "src/../secret",
        "src\\file",
        "C:/src",
        ".git/config",
        "src//file",
        "src/",
        "NUL.txt",
        "src/COM1",
        "src/file.",
    ] {
        let mut proposal = plan();
        proposal["steps"][0]["proposed_paths"] = json!([path]);
        rejected(proposal);
    }
    let mut proposal = plan();
    proposal["steps"][0]["proposed_paths"] = json!(["src/Auth", "src/auth"]);
    rejected(proposal);
}

#[test]
fn criteria_must_be_known_unique_and_cover_whole_contract() {
    for criteria in [json!(["other"]), json!([]), json!(["unit", "unit"])] {
        let mut proposal = plan();
        proposal["steps"][0]["criteria"] = criteria;
        rejected(proposal);
    }
    let mut contract: Value = serde_json::from_slice(CONTRACT).unwrap();
    let mut requirement = contract["requirements"][0].clone();
    requirement["criterion_id"] = json!("integration");
    contract["requirements"]
        .as_array_mut()
        .unwrap()
        .push(requirement);
    let contract_bytes = serde_json::to_vec(&contract).unwrap();
    let mut proposal = plan();
    proposal["contract_digest"] = json!(parse_contract(&contract_bytes).unwrap().digest().as_str());
    assert!(check_plan(
        &serde_json::to_vec(&proposal).unwrap(),
        POLICY,
        &contract_bytes,
        ROUTES,
        None
    )
    .is_err());
    proposal["steps"][1]["criteria"] = json!(["integration"]);
    assert!(check_plan(
        &serde_json::to_vec(&proposal).unwrap(),
        POLICY,
        &contract_bytes,
        ROUTES,
        None
    )
    .is_ok());
}

#[test]
fn rejects_duplicate_json_keys_and_over_limit_input() {
    let duplicate =
        String::from_utf8(PLAN.to_vec())
            .unwrap()
            .replacen("{", "{\"schema_version\":1,", 1);
    assert!(check_plan(duplicate.as_bytes(), POLICY, CONTRACT, ROUTES, None).is_err());
    let mut oversized = PLAN.to_vec();
    oversized.resize(MAX_PLANNING_INPUT_BYTES + 1, b' ');
    assert!(check_plan(&oversized, POLICY, CONTRACT, ROUTES, None).is_err());
}

#[test]
fn planning_context_supplies_reusable_digests_but_no_authority() {
    let context = planning_context(POLICY, CONTRACT, ROUTES).unwrap();
    let proposal = plan();
    for field in [
        "project_id",
        "policy_digest",
        "contract_digest",
        "routes_digest",
    ] {
        assert_eq!(context[field], proposal[field]);
    }
    assert_eq!(context["criteria"][0]["id"], "unit");
    assert_eq!(context["execution_authorized"], false);
    assert_eq!(context["plan_validated"], false);
    let mut route = routes();
    route["evaluator"]["engine"] = json!("denied");
    assert!(planning_context(POLICY, CONTRACT, &serde_json::to_vec(&route).unwrap()).is_err());
}
