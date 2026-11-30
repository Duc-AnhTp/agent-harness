//! A policy-owned checker and trusted collector. Builder output is never a QA
//! observation. The checker reads frozen bytes without importing project code.
use crate::git_snapshot::FrozenSnapshot;
pub use crate::process_receipt::{process_receipt_value, receipt_digest, unmetered_usage};
use crate::records::{digest_bytes, invalid, native_verification_digest};
use harness_application::execution::Termination;
use harness_application::native_journal::UNMETERED_CHECKER_SOURCE;
use harness_application::native_process::{
    IsolationProfile, ProcessReceipt, ProcessStopCause, TeardownScope,
};
use harness_application::native_run::NativeVerifiedCandidate;
use harness_application::persistence::StoreError;
use harness_application::verification::{CollectedEvidence, VerificationCommit};
use harness_domain::*;
use serde::Deserialize;
use serde_json::json;

pub const CHECKER_SCRIPT: &str = r#"import hashlib,json,pathlib,sys
cfg=json.load(sys.stdin)
root=pathlib.Path.cwd().resolve()
target=root/'value.txt'
actual=None
try:
    if not target.is_symlink() and target.is_file() and target.stat().st_size<=2097152:
        actual=hashlib.sha256(target.read_bytes()).hexdigest()
except OSError:
    pass
ok=actual==cfg['expected_sha256']
record={'schema_version':1,'candidate_digest':cfg['candidate_digest'],'contract_digest':cfg['contract_digest'],'criterion_id':'value','coverage':['value.txt'],'observed':ok,'actual_sha256':actual}
print(json.dumps(record,separators=(',',':')))
sys.exit(0 if ok else 1)
"#;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckerObservation {
    schema_version: u32,
    candidate_digest: String,
    contract_digest: String,
    criterion_id: String,
    coverage: Vec<String>,
    observed: bool,
    actual_sha256: Option<String>,
}

pub fn request_bytes(
    candidate: &Candidate,
    contract: &AcceptanceContract,
) -> Result<Vec<u8>, StoreError> {
    serde_json::to_vec(&json!({"candidate_digest":candidate.manifest_digest().as_str(),"contract_digest":contract.digest().as_str(),"expected_sha256":digest_bytes(b"42\n")?.as_str()})).map_err(invalid)
}

pub fn collect(
    snapshot: &FrozenSnapshot,
    contract: &AcceptanceContract,
    provenance: &VerificationProvenance,
    receipt: &ProcessReceipt,
) -> Result<NativeVerifiedCandidate, StoreError> {
    snapshot.verify()?;
    validate_checker_receipt(provenance, receipt)?;
    let row: CheckerObservation = serde_json::from_slice(&receipt.stdout.bytes)
        .map_err(|_| invalid("malformed independent checker observation"))?;
    let candidate = &snapshot.candidate;
    let requirements: Vec<_> = contract.requirements().collect();
    if requirements.len() != 1 {
        return Err(invalid(
            "file oracle requires exactly its registered criterion",
        ));
    }
    let requirement = requirements[0];
    let observed_coverage = Coverage::new(row.coverage.iter().cloned()).map_err(invalid)?;
    let expected = digest_bytes(b"42\n")?;
    let actual = snapshot
        .identity
        .files
        .iter()
        .find(|entry| entry.path == "value.txt")
        .map(|entry| entry.sha256.as_str());
    if row.schema_version != 1
        || row.candidate_digest != candidate.manifest_digest().as_str()
        || row.contract_digest != contract.digest().as_str()
        || row.criterion_id != requirement.criterion_id().as_str()
        || row.coverage != ["value.txt"]
        || requirement.coverage() != &observed_coverage
        || !candidate.matches_contract(contract)
        || requirement.checker().digest() != &digest_bytes(CHECKER_SCRIPT.as_bytes())?
        || row.actual_sha256.as_deref() != actual
        || row.observed != (actual == Some(expected.as_str()))
        || receipt.exit_code != Some(if row.observed { 0 } else { 1 })
    {
        return Err(invalid(
            "checker receipt does not bind actual candidate and trusted oracle",
        ));
    }
    let result = ObservedResult::Boolean(row.observed);
    let bytes = serde_json::to_vec(&json!({
        "schema_version":1,"collector":"independent-file-checker-v1","verification":provenance.verification_id.as_str(),
        "candidate":candidate.id().as_str(),"candidate_digest":candidate.manifest_digest().as_str(),"contract_digest":contract.digest().as_str(),
        "criterion_id":row.criterion_id,"observed":row.observed,"actual_sha256":row.actual_sha256,
        "process":process_receipt_value(receipt),"oracle_sha256":requirement.checker().digest().as_str()
    })).map_err(invalid)?;
    let artifact = digest_bytes(&bytes)?;
    let invocation = TrustedInvocation::completed(
        InvocationId::new(format!("{}:value", provenance.verifier_execution_id))
            .map_err(invalid)?,
        candidate.clone(),
        requirement.criterion_id().clone(),
        requirement.checker().clone(),
        result.clone(),
        observed_coverage.clone(),
        artifact.clone(),
    )
    .with_verification(provenance.clone());
    let raw = RawEvidence {
        id: EvidenceId::new(format!("{}:value", provenance.verification_id)).map_err(invalid)?,
        scope: candidate.scope().clone(),
        invocation_id: invocation.id().clone(),
        candidate_id: candidate.id().clone(),
        candidate_digest: candidate.manifest_digest().clone(),
        contract_id: contract.id().clone(),
        contract_version: contract.version(),
        contract_digest: contract.digest().clone(),
        criterion_id: requirement.criterion_id().clone(),
        checker: requirement.checker().clone(),
        observed: result,
        coverage: observed_coverage,
        artifact_digest: artifact.clone(),
    };
    let evidence = CollectedEvidence::ingest(
        raw,
        invocation,
        ArtifactReceipt::new(artifact, bytes.len() as u64),
        bytes,
        candidate,
        contract,
    )
    .map_err(invalid)?;
    let commit = VerificationCommit::evaluate(
        DecisionId::new(format!("{}:decision", provenance.verification_id)).map_err(invalid)?,
        provenance.clone(),
        contract.clone(),
        candidate.clone(),
        vec![evidence],
    );
    let effect_digest = native_verification_digest(&commit)?;
    let usage = unmetered_usage(UNMETERED_CHECKER_SOURCE, &receipt.operation_id, receipt)?;
    Ok(NativeVerifiedCandidate {
        commit,
        effect_digest,
        usage,
    })
}

fn validate_checker_receipt(
    provenance: &VerificationProvenance,
    receipt: &ProcessReceipt,
) -> Result<(), StoreError> {
    let expected_scope = match receipt.profile {
        IsolationProfile::ControlledFixture => TeardownScope::OwnedProcessGroup,
        IsolationProfile::Restricted => TeardownScope::IsolatedPidNamespace,
    };
    if receipt.operation_id != format!("{}:native-checker", provenance.verification_id)
        || receipt.termination != Termination::Confirmed
        || receipt.teardown_scope != expected_scope
        || receipt.stop_cause != ProcessStopCause::Exited
        || !receipt.stdin_delivered
        || receipt.stdout.truncated
        || receipt.stderr.truncated
        || receipt.stdout.total_bytes > 65_536
        || receipt.stderr.total_bytes != 0
        || !matches!(receipt.exit_code, Some(0 | 1))
        || receipt.identity.pid <= 1
        || receipt.identity.process_group_id != receipt.identity.pid
        || receipt.identity.start_ticks == 0
        || receipt.identity.pid_namespace == 0
        || receipt.identity.boot_id.len() != 36
    {
        return Err(invalid(
            "checker process receipt is incomplete or belongs to another execution",
        ));
    }
    for output in [&receipt.stdout, &receipt.stderr] {
        if output.total_bytes != output.bytes.len() as u64
            || digest_bytes(&output.bytes)? != output.sha256
        {
            return Err(invalid(
                "checker stream bytes do not match supervisor receipt",
            ));
        }
    }
    Ok(())
}
