//! Canonical redacted process metadata, shared by builder and checker.
use crate::records::{digest_bytes, invalid};
use harness_application::native_journal::NativeUsageReceipt;
use harness_application::native_process::ProcessReceipt;
use harness_application::persistence::StoreError;
use harness_domain::Digest;
use serde_json::json;

pub fn process_receipt_value(receipt: &ProcessReceipt) -> serde_json::Value {
    json!({"schema_version":1,"operation":receipt.operation_id,"request_digest":receipt.request_digest.as_str(),
        "process_identity":harness_application::native_process::identity_text(&receipt.identity),"profile":format!("{:?}",receipt.profile),
        "exit_code":receipt.exit_code,"termination":format!("{:?}",receipt.termination),"teardown_scope":format!("{:?}",receipt.teardown_scope),"stop_cause":format!("{:?}",receipt.stop_cause),
        "stdout_sha256":receipt.stdout.sha256.as_str(),"stdout_bytes":receipt.stdout.total_bytes,"stdout_truncated":receipt.stdout.truncated,
        "stderr_sha256":receipt.stderr.sha256.as_str(),"stderr_bytes":receipt.stderr.total_bytes,"stderr_truncated":receipt.stderr.truncated,
        "stdin_delivered":receipt.stdin_delivered,"elapsed_ms":receipt.elapsed_ms,"leader_peak_rss_bytes":receipt.leader_peak_rss_bytes})
}
/// Serialize once and hash the exact bytes that will be persisted.
pub(crate) fn encode_receipt(receipt: &ProcessReceipt) -> Result<(Digest, Vec<u8>), StoreError> {
    let bytes = serde_json::to_vec(&process_receipt_value(receipt)).map_err(invalid)?;
    let digest = digest_bytes(&bytes)?;
    Ok((digest, bytes))
}

pub fn receipt_digest(receipt: &ProcessReceipt) -> Result<Digest, StoreError> {
    encode_receipt(receipt).map(|(digest, _)| digest)
}
pub fn unmetered_usage(
    source: &str,
    session: &str,
    receipt: &ProcessReceipt,
) -> Result<NativeUsageReceipt, StoreError> {
    Ok(NativeUsageReceipt {
        source: source.into(),
        session_id: session.into(),
        receipt_digest: receipt_digest(receipt)?,
        input_tokens: Some(0),
        output_tokens: Some(0),
        terminal: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use harness_application::execution::Termination;
    use harness_application::native_process::{
        IsolationProfile, ProcessIdentity, ProcessOutput, ProcessStopCause, TeardownScope,
    };

    #[test]
    fn encoded_receipt_matches_v1_preimage_and_usage_digest() {
        fn output(bytes: &[u8]) -> ProcessOutput {
            ProcessOutput {
                bytes: bytes.to_vec(),
                total_bytes: bytes.len() as u64,
                truncated: false,
                sha256: digest_bytes(bytes).unwrap(),
            }
        }
        let receipt = ProcessReceipt {
            operation_id: "op-1".into(),
            request_digest: digest_bytes(b"request").unwrap(),
            identity: ProcessIdentity {
                pid: 42,
                process_group_id: 42,
                start_ticks: 1,
                boot_id: "00000000-0000-0000-0000-000000000001".into(),
                pid_namespace: 1,
            },
            profile: IsolationProfile::ControlledFixture,
            exit_code: Some(0),
            termination: Termination::Confirmed,
            teardown_scope: TeardownScope::OwnedProcessGroup,
            stop_cause: ProcessStopCause::Exited,
            stdout: output(b"private-stream"),
            stderr: output(b""),
            stdin_delivered: true,
            elapsed_ms: 1,
            leader_peak_rss_bytes: 2,
        };
        let (digest, bytes) = encode_receipt(&receipt).unwrap();
        assert_eq!(bytes.as_slice(), &br#"{"elapsed_ms":1,"exit_code":0,"leader_peak_rss_bytes":2,"operation":"op-1","process_identity":"linux:00000000-0000-0000-0000-000000000001:namespace:1:pid:42:start:1:group:42","profile":"ControlledFixture","request_digest":"1f58b9145b24d108d7ac38887338b3ea3229833b9c1e418250343f907bfd1047","schema_version":1,"stderr_bytes":0,"stderr_sha256":"e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855","stderr_truncated":false,"stdin_delivered":true,"stdout_bytes":14,"stdout_sha256":"c0e82b97da2b69ba060fc4d0a4a9024d281353f87408ab6f32f189a2f39f343a","stdout_truncated":false,"stop_cause":"Exited","teardown_scope":"OwnedProcessGroup","termination":"Confirmed"}"#[..]);
        assert_eq!(
            digest.as_str(),
            "93fc90b334ad2c12de086573bc76d313b727fc0dd9af9e0b40ed79cf8367d02f"
        );
        assert_eq!(
            unmetered_usage("fixture", "session", &receipt)
                .unwrap()
                .receipt_digest,
            digest
        );
    }
}
