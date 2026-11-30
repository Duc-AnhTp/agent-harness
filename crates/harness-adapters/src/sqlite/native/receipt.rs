//! Redacted native observation payloads and exit receipt validation. No database IO.
use super::{
    digest_bytes, invalid, json, label, text, Digest, NativeObservationKind, NativeOperationView,
    StoreError, Value,
};

pub(super) fn observation_payload(
    k: &NativeObservationKind,
) -> Result<(&'static str, Value), StoreError> {
    Ok(match k {
        NativeObservationKind::Running { process_identity } => {
            identity(process_identity)?;
            ("running", json!({"process_identity":process_identity}))
        }
        NativeObservationKind::Exited {
            process_identity,
            exit_code,
            teardown_confirmed,
            receipt_digest,
            receipt_bytes,
        } => {
            identity(process_identity)?;
            (
                "exited",
                json!({"process_identity":process_identity,"exit_code":exit_code,"teardown_confirmed":teardown_confirmed,"receipt_digest":receipt_digest.as_str(),"receipt_bytes":receipt_bytes.len()}),
            )
        }
        NativeObservationKind::Effect {
            effect_digest,
            collector,
        } => {
            label(collector, 255)?;
            (
                "effect",
                json!({"effect_digest":effect_digest.as_str(),"collector":collector}),
            )
        }
        NativeObservationKind::Usage(u) => {
            label(&u.source, 255)?;
            label(&u.session_id, 255)?;
            (
                "usage",
                json!({"source":u.source,"session_id":u.session_id,"receipt_digest":u.receipt_digest.as_str(),"input_tokens":u.input_tokens,"output_tokens":u.output_tokens,"terminal":u.terminal}),
            )
        }
        NativeObservationKind::Unknown { reason } => {
            label(reason, 2048)?;
            ("unknown", json!({"reason":reason}))
        }
        NativeObservationKind::ReconciledStopped {
            process_identity,
            receipt_digest,
        } => {
            identity(process_identity)?;
            (
                "reconciled_stopped",
                json!({"process_identity":process_identity,"receipt_digest":receipt_digest.as_str()}),
            )
        }
    })
}
fn identity(v: &str) -> Result<(), StoreError> {
    label(v, 2048)?;
    if !v.contains(':') || v.split(':').filter(|s| !s.is_empty()).count() < 3 {
        return Err(invalid(
            "process identity needs OS start marker and containment identity",
        ));
    }
    Ok(())
}
/// Strict allowlist keeps raw transcripts, argv, environment and credentials
/// out of the durable process artifact. Its hash preimage remains available to
/// independent verification after the original controller process disappears.
pub(super) fn validate_exit_receipt(
    n: &NativeOperationView,
    identity: &str,
    exit_code: Option<i32>,
    teardown: bool,
    digest: &Digest,
    bytes: &[u8],
) -> Result<(), StoreError> {
    if bytes.is_empty() || bytes.len() > 65_536 || digest_bytes(bytes)? != *digest {
        return Err(invalid(
            "native exit receipt bytes are missing oversized or differ from digest",
        ));
    }
    let row: Value = serde_json::from_slice(bytes)
        .map_err(|_| invalid("native exit receipt must be JSON metadata"))?;
    let object = row
        .as_object()
        .ok_or_else(|| invalid("native exit receipt must be an object"))?;
    const KEYS: [&str; 18] = [
        "schema_version",
        "operation",
        "request_digest",
        "process_identity",
        "profile",
        "exit_code",
        "termination",
        "teardown_scope",
        "stop_cause",
        "stdout_sha256",
        "stdout_bytes",
        "stdout_truncated",
        "stderr_sha256",
        "stderr_bytes",
        "stderr_truncated",
        "stdin_delivered",
        "elapsed_ms",
        "leader_peak_rss_bytes",
    ];
    if object.len() != KEYS.len()
        || object.keys().any(|key| !KEYS.contains(&key.as_str()))
        || serde_json::to_vec(&row).map_err(invalid)? != bytes
    {
        return Err(invalid(
            "native exit receipt must use canonical redacted fields",
        ));
    }
    let (profile, scope) = match n.profile.as_str() {
        "controlled-fixture" | "native-checker-controlled" => {
            ("ControlledFixture", "OwnedProcessGroup")
        }
        "restricted-sandbox" | "native-checker-isolated" => ("Restricted", "IsolatedPidNamespace"),
        _ => return Err(invalid("unknown native process profile")),
    };
    if row["schema_version"].as_u64() != Some(1)
        || text(&row, "operation")? != n.operation_id
        || text(&row, "request_digest")? != n.request_digest.as_str()
        || text(&row, "process_identity")? != identity
        || text(&row, "profile")? != profile
        || text(&row, "teardown_scope")? != scope
        || text(&row, "termination")? != if teardown { "Confirmed" } else { "Unknown" }
        || row["exit_code"] != json!(exit_code)
    {
        return Err(invalid(
            "native exit receipt binding differs from durable operation",
        ));
    }
    if ![
        "Exited",
        "Cancelled",
        "TimedOut",
        "OutputLimit",
        "IoFailure",
        "ObservationLost",
    ]
    .contains(&text(&row, "stop_cause")?)
    {
        return Err(invalid("invalid native process stop cause"));
    }
    for name in ["stdout_sha256", "stderr_sha256"] {
        Digest::new(text(&row, name)?).map_err(invalid)?;
    }
    for name in [
        "stdout_bytes",
        "stderr_bytes",
        "elapsed_ms",
        "leader_peak_rss_bytes",
    ] {
        if row[name].as_u64().is_none() {
            return Err(invalid("invalid native process counter"));
        }
    }
    for name in ["stdout_truncated", "stderr_truncated", "stdin_delivered"] {
        if !row[name].is_boolean() {
            return Err(invalid("invalid native process flag"));
        }
    }
    Ok(())
}
