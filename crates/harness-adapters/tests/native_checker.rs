use harness_adapters::{checker, git_snapshot, native_fixture, records::digest_bytes, synthetic};
use harness_application::execution::Termination;
use harness_application::native_process::{
    IsolationProfile, ProcessIdentity, ProcessOutput, ProcessReceipt, ProcessStopCause,
    TeardownScope,
};
use harness_domain::*;
use serde_json::json;

fn provenance() -> VerificationProvenance {
    VerificationProvenance {
        verification_id: VerificationId::new("qa-1").unwrap(),
        verifier_execution_id: InvocationId::new("checker-execution-1").unwrap(),
    }
}
fn snapshot(
    temp: &tempfile::TempDir,
    contract: &AcceptanceContract,
) -> git_snapshot::FrozenSnapshot {
    let workspace = temp.path().join("workspace");
    std::fs::create_dir(&workspace).unwrap();
    std::fs::write(workspace.join("value.txt"), b"42\n").unwrap();
    let base = git_snapshot::BaseIdentity {
        commit: "a".repeat(40),
        tree: "b".repeat(40),
    };
    git_snapshot::freeze(
        &workspace,
        &temp.path().join("candidate"),
        &base,
        &synthetic::scope("checker-run", "builder-attempt").unwrap(),
        contract,
    )
    .unwrap()
}
fn output(bytes: Vec<u8>) -> ProcessOutput {
    ProcessOutput {
        sha256: digest_bytes(&bytes).unwrap(),
        total_bytes: bytes.len() as u64,
        bytes,
        truncated: false,
    }
}
fn receipt(
    snapshot: &git_snapshot::FrozenSnapshot,
    contract: &AcceptanceContract,
) -> ProcessReceipt {
    let bytes = serde_json::to_vec(&json!({
        "schema_version":1,"candidate_digest":snapshot.candidate.manifest_digest().as_str(),
        "contract_digest":contract.digest().as_str(), "criterion_id":"value",
        "coverage":["value.txt"], "observed":true, "actual_sha256":digest_bytes(b"42\n").unwrap().as_str(),
    })).unwrap();
    ProcessReceipt {
        operation_id: "qa-1:native-checker".into(),
        request_digest: digest_bytes(b"claimed-checker-request").unwrap(),
        identity: ProcessIdentity {
            pid: 100,
            process_group_id: 100,
            start_ticks: 1,
            boot_id: "00000000-0000-0000-0000-000000000001".into(),
            pid_namespace: 1,
        },
        profile: IsolationProfile::ControlledFixture,
        exit_code: Some(0),
        termination: Termination::Confirmed,
        teardown_scope: TeardownScope::OwnedProcessGroup,
        stop_cause: ProcessStopCause::Exited,
        stdout: output(bytes),
        stderr: output(vec![]),
        stdin_delivered: true,
        elapsed_ms: 1,
        leader_peak_rss_bytes: 1,
    }
}

#[test]
fn independent_file_observation_uses_only_actual_pinned_coverage() {
    let temp = tempfile::tempdir().unwrap();
    let contract = native_fixture::contract().unwrap();
    let snapshot = snapshot(&temp, &contract);
    let result = checker::collect(
        &snapshot,
        &contract,
        &provenance(),
        &receipt(&snapshot, &contract),
    )
    .unwrap();
    let collected = &result.commit.collected()[0];
    assert_eq!(
        collected
            .evidence()
            .coverage()
            .targets()
            .collect::<Vec<_>>(),
        ["value.txt"]
    );
    assert_eq!(collected.invocation().verification(), Some(&provenance()));
    assert!(result.usage.terminal);
}

#[test]
fn contract_cannot_inflate_file_oracle_coverage_with_unobserved_targets() {
    let original = native_fixture::contract().unwrap();
    let original_requirement = original.requirements().next().unwrap();
    let requirement = Requirement::new(
        original_requirement.criterion_id().clone(),
        original_requirement.description(),
        original_requirement.checker().clone(),
        original_requirement.expected().clone(),
        Coverage::new(["value.txt".into(), "unobserved:security-tests".into()]).unwrap(),
    )
    .unwrap();
    let contract = AcceptanceContract::new(
        original.id().clone(),
        2,
        digest_bytes(b"contract-with-extra-coverage").unwrap(),
        [requirement],
    )
    .unwrap();
    let temp = tempfile::tempdir().unwrap();
    let snapshot = snapshot(&temp, &contract);
    let receipt = receipt(&snapshot, &contract);
    assert!(checker::collect(&snapshot, &contract, &provenance(), &receipt).is_err());
}

#[test]
fn collector_rejects_other_qa_receipts_unknown_teardown_and_pipe_tampering() {
    let temp = tempfile::tempdir().unwrap();
    let contract = native_fixture::contract().unwrap();
    let snapshot = snapshot(&temp, &contract);
    for case in 0..13 {
        let mut receipt = receipt(&snapshot, &contract);
        match case {
            0 => receipt.operation_id = "builder-attempt:native-builder".into(),
            1 => receipt.termination = Termination::Unknown,
            2 => receipt.stdin_delivered = false,
            3 => receipt.stop_cause = ProcessStopCause::TimedOut,
            4 => receipt.stdout.sha256 = digest_bytes(b"different-content").unwrap(),
            5 => receipt.stdout.total_bytes += 1,
            6 => receipt.stderr.bytes = b"hidden-diagnostic".to_vec(),
            7 => receipt.stderr.truncated = true,
            8 => receipt.profile = IsolationProfile::Restricted,
            9 => receipt.identity.start_ticks = 0,
            10 => receipt.stdout.truncated = true,
            11 => receipt.exit_code = Some(2),
            12 => receipt.identity.pid_namespace = 0,
            _ => unreachable!(),
        }
        assert!(
            checker::collect(&snapshot, &contract, &provenance(), &receipt).is_err(),
            "case {case}"
        );
    }
}

#[test]
fn changing_profile_requires_matching_stronger_teardown_observation() {
    let temp = tempfile::tempdir().unwrap();
    let contract = native_fixture::contract().unwrap();
    let snapshot = snapshot(&temp, &contract);
    let mut receipt = receipt(&snapshot, &contract);
    receipt.profile = IsolationProfile::Restricted;
    assert!(checker::collect(&snapshot, &contract, &provenance(), &receipt).is_err());
    receipt.teardown_scope = TeardownScope::IsolatedPidNamespace;
    checker::collect(&snapshot, &contract, &provenance(), &receipt).unwrap();
}
