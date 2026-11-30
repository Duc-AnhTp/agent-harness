//! Durable-claim-bound, runtime-neutral native process contracts.
//!
//! A successful exit is an observation, never an acceptance decision. The
//! controlled-fixture profile deliberately provides no security isolation.

mod identity;

pub use identity::{identity_text, parse_process_identity, ProcessIdentity};

use crate::execution::{BoxFuture, Termination};
use crate::native_journal::NativeDispatchPermit;
use harness_domain::Digest;
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IsolationProfile {
    Restricted,
    ControlledFixture,
}

#[derive(Clone, Default)]
pub struct ProcessCancellation(Arc<AtomicBool>);
impl ProcessCancellation {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

/// Constructed by a trusted coordinator, not deserialized from a worker or
/// client. Every authority-bearing field is included in canonical_binding.
/// Debug is intentionally absent: argv, stdin and env may contain private data.
pub struct SpawnRequest {
    pub executable: PathBuf,
    pub executable_digest: Digest,
    pub args: Vec<String>,
    pub stdin: Vec<u8>,
    pub cwd: PathBuf,
    pub workspace: PathBuf,
    pub workspace_writable: bool,
    pub read_only_paths: Vec<PathBuf>,
    pub writable_paths: Vec<PathBuf>,
    pub environment: BTreeMap<String, String>,
    pub deadline_unix_ms: u64,
    pub stdout_limit: usize,
    pub stderr_limit: usize,
    pub termination_grace_ms: u64,
    pub isolation: IsolationProfile,
    pub cancellation: ProcessCancellation,
}

impl SpawnRequest {
    /// Versioned, length-delimited representation. Path text is UTF-8 and is
    /// checked again against the filesystem by the OS adapter before spawn.
    /// Cancellation is excluded: it can only remove permission to continue.
    pub fn canonical_binding(&self) -> Result<Vec<u8>, ProcessError> {
        let mut bytes = b"harness-native-process-v1\0".to_vec();
        let mut field = |value: &[u8]| {
            bytes.extend_from_slice(&(value.len() as u64).to_be_bytes());
            bytes.extend_from_slice(value);
        };
        field(path_text(&self.executable)?.as_bytes());
        field(self.executable_digest.as_str().as_bytes());
        field(&(self.args.len() as u64).to_be_bytes());
        for arg in &self.args {
            field(arg.as_bytes());
        }
        field(&self.stdin);
        field(path_text(&self.cwd)?.as_bytes());
        field(path_text(&self.workspace)?.as_bytes());
        field(&[u8::from(self.workspace_writable)]);
        for paths in [&self.read_only_paths, &self.writable_paths] {
            field(&(paths.len() as u64).to_be_bytes());
            for item in paths {
                field(path_text(item)?.as_bytes());
            }
        }
        field(&(self.environment.len() as u64).to_be_bytes());
        for (key, value) in &self.environment {
            field(key.as_bytes());
            field(value.as_bytes());
        }
        for number in [
            self.deadline_unix_ms,
            self.stdout_limit as u64,
            self.stderr_limit as u64,
            self.termination_grace_ms,
        ] {
            field(&number.to_be_bytes());
        }
        field(&[match self.isolation {
            IsolationProfile::Restricted => 1,
            IsolationProfile::ControlledFixture => 2,
        }]);
        Ok(bytes)
    }
}

fn path_text(value: &Path) -> Result<&str, ProcessError> {
    value
        .to_str()
        .ok_or_else(|| ProcessError::no_effect(ProcessErrorKind::InvalidRequest, "non_utf8_path"))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProcessObservation {
    Running,
    Exited,
    Absent,
    IdentityChanged,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProcessTreeObservation {
    Running,
    Stopped,
    IdentityChanged,
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CapabilityReport {
    pub profile: IsolationProfile,
    pub available: bool,
    pub os: String,
    pub backend: String,
    pub detail_code: String,
    pub protects_control_state: bool,
    pub contains_descendants: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProcessStopCause {
    Exited,
    Cancelled,
    TimedOut,
    OutputLimit,
    IoFailure,
    ObservationLost,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TeardownScope {
    /// Controlled, cooperative fixtures only. A process may escape a Unix
    /// group; this observation must never attest untrusted-code containment.
    OwnedProcessGroup,
    IsolatedPidNamespace,
}

/// Raw output is untrusted and can contain secrets. Persist only the digest,
/// byte counts and strictly decoded observations by default.
pub struct ProcessOutput {
    pub bytes: Vec<u8>,
    pub total_bytes: u64,
    pub truncated: bool,
    pub sha256: Digest,
}

pub struct ProcessReceipt {
    pub operation_id: String,
    pub request_digest: Digest,
    pub identity: ProcessIdentity,
    pub profile: IsolationProfile,
    pub exit_code: Option<i32>,
    pub termination: Termination,
    pub teardown_scope: TeardownScope,
    pub stop_cause: ProcessStopCause,
    pub stdout: ProcessOutput,
    pub stderr: ProcessOutput,
    pub stdin_delivered: bool,
    pub elapsed_ms: u64,
    /// Peak leader RSS only, never presented as aggregate process-tree RSS.
    pub leader_peak_rss_bytes: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProcessErrorKind {
    InvalidRequest,
    CapabilityUnavailable,
    ClaimMismatch,
    Cancelled,
    DeadlineElapsed,
    AdmissionBusy,
    SpawnFailed,
    ObservationFailed,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProcessError {
    pub kind: ProcessErrorKind,
    /// Stable diagnostic code; never contains argv, env, stdin or OS stderr.
    pub code: &'static str,
    pub effect_may_have_occurred: bool,
}
impl ProcessError {
    pub fn no_effect(kind: ProcessErrorKind, code: &'static str) -> Self {
        Self {
            kind,
            code,
            effect_may_have_occurred: false,
        }
    }
    pub fn unknown(code: &'static str) -> Self {
        Self {
            kind: ProcessErrorKind::ObservationFailed,
            code,
            effect_may_have_occurred: true,
        }
    }
}
impl fmt::Display for ProcessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "native process {:?}: {}", self.kind, self.code)
    }
}
impl std::error::Error for ProcessError {}

pub trait ProcessSupervisor: Send + Sync {
    fn capability(&self, profile: IsolationProfile) -> BoxFuture<'_, CapabilityReport>;
    fn start(
        &self,
        request: SpawnRequest,
        permit: NativeDispatchPermit,
    ) -> BoxFuture<'_, Result<Box<dyn SupervisedProcess>, ProcessError>>;
}

/// Read-only process inspection cannot start or signal a process.
pub trait ProcessInventory: Send + Sync {
    /// Read-only recovery inventory; an absent/reused PID is not effect proof.
    fn inspect(&self, identity: &ProcessIdentity) -> ProcessObservation;
    /// Recovery-only inventory. Stopped is scoped to the declared profile;
    /// a controlled fixture group is not an adversarial containment boundary.
    fn inspect_tree(
        &self,
        _identity: &ProcessIdentity,
        _profile: IsolationProfile,
    ) -> ProcessTreeObservation {
        ProcessTreeObservation::Unknown
    }
}

pub trait SupervisedProcess: Send {
    fn identity(&self) -> &ProcessIdentity;
    fn operation_id(&self) -> &str;
    fn cancel(&self);
    /// The adapter continues draining output while the child runs and during
    /// termination. Dropping this session requests cleanup, not completion.
    fn finish(self: Box<Self>) -> BoxFuture<'static, Result<ProcessReceipt, ProcessError>>;
}
