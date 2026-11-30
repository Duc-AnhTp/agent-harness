//! Native lifecycle support. Linux has a process-group fixture profile and a
//! separately probed bubblewrap profile. Unsupported hosts fail before spawn.

#[cfg(target_os = "linux")]
mod io;
#[cfg(target_os = "linux")]
mod linux;
mod sandbox;

use harness_application::authorization::ExecutionBoundary;
use harness_application::execution::BoxFuture;
use harness_application::native_journal::NativeDispatchPermit;
use harness_application::native_process::{
    CapabilityReport, IsolationProfile, ProcessError, ProcessErrorKind, ProcessIdentity,
    ProcessInventory, ProcessObservation, ProcessSupervisor, ProcessTreeObservation, SpawnRequest,
    SupervisedProcess,
};
use harness_domain::Digest;
use sha2::{Digest as _, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::Semaphore;

#[derive(Clone)]
pub struct NativeProcessSupervisor {
    fixtures: BTreeMap<PathBuf, Digest>,
    admission: Arc<Semaphore>,
}

impl Default for NativeProcessSupervisor {
    fn default() -> Self {
        Self::new()
    }
}

impl NativeProcessSupervisor {
    pub fn new() -> Self {
        Self {
            fixtures: BTreeMap::new(),
            admission: Arc::new(Semaphore::new(16)),
        }
    }

    /// Explicit trusted composition-root opt-in for controlled fixture code.
    /// This must not be called for a user-selected engine or builder artifact.
    pub fn allow_controlled_fixture(mut self, executable: &Path) -> Result<Self, ProcessError> {
        let canonical = canonical(executable)?;
        self.fixtures
            .insert(canonical.clone(), executable_digest(&canonical)?);
        Ok(self)
    }

    fn validate(
        &self,
        request: &SpawnRequest,
        permit: &NativeDispatchPermit,
    ) -> Result<(), ProcessError> {
        if &request_digest(request)? != permit.request_digest() {
            return Err(invalid(
                ProcessErrorKind::ClaimMismatch,
                "request_claim_digest_mismatch",
            ));
        }
        let expected = match request.isolation {
            IsolationProfile::Restricted => ExecutionBoundary::VerifiedSandbox,
            IsolationProfile::ControlledFixture => ExecutionBoundary::UserProcess,
        };
        if permit.boundary() != expected {
            return Err(invalid(
                ProcessErrorKind::ClaimMismatch,
                "claim_boundary_mismatch",
            ));
        }
        if request.cancellation.is_cancelled() {
            return Err(invalid(
                ProcessErrorKind::Cancelled,
                "cancelled_before_spawn",
            ));
        }
        let current_time = unix_ms()?;
        if request.deadline_unix_ms <= current_time {
            return Err(invalid(
                ProcessErrorKind::DeadlineElapsed,
                "deadline_before_spawn",
            ));
        }
        if request.stdin.len() > 1_048_576
            || request.deadline_unix_ms.saturating_sub(current_time) > 86_400_000
            || request.args.len() > 512
            || request.args.iter().map(String::len).sum::<usize>() > 1_048_576
            || request.stdout_limit == 0
            || request.stderr_limit == 0
            || request.stdout_limit > 16_777_216
            || request.stderr_limit > 16_777_216
            || request.termination_grace_ms == 0
            || request.termination_grace_ms > 5_000
            || request.args.iter().any(|value| value.contains('\0'))
        {
            return Err(invalid(
                ProcessErrorKind::InvalidRequest,
                "invalid_process_limits",
            ));
        }
        if canonical(&request.executable)? != request.executable
            || canonical(&request.workspace)? != request.workspace
            || canonical(&request.cwd)? != request.cwd
            || !request.cwd.starts_with(&request.workspace)
            || !request.cwd.is_dir()
            || !request.workspace.is_dir()
            || !request.executable.is_file()
            || executable_digest(&request.executable)? != request.executable_digest
        {
            return Err(invalid(
                ProcessErrorKind::InvalidRequest,
                "process_path_or_digest_invalid",
            ));
        }
        if request.isolation == IsolationProfile::ControlledFixture
            && self.fixtures.get(&request.executable) != Some(&request.executable_digest)
        {
            return Err(invalid(
                ProcessErrorKind::CapabilityUnavailable,
                "fixture_executable_not_allowlisted",
            ));
        }
        sandbox::validate_mounts(request)?;
        sandbox::validate_environment(&request.environment)?;
        Ok(())
    }
}

impl ProcessSupervisor for NativeProcessSupervisor {
    fn capability(&self, profile: IsolationProfile) -> BoxFuture<'_, CapabilityReport> {
        Box::pin(async move {
            tokio::task::spawn_blocking(move || sandbox::capability(profile))
                .await
                .unwrap_or_else(|_| sandbox::unavailable(profile, "capability_worker_failed"))
        })
    }

    fn start(
        &self,
        request: SpawnRequest,
        permit: NativeDispatchPermit,
    ) -> BoxFuture<'_, Result<Box<dyn SupervisedProcess>, ProcessError>> {
        let supervisor = self.clone();
        Box::pin(async move {
            let slot = supervisor
                .admission
                .clone()
                .try_acquire_owned()
                .map_err(|_| {
                    invalid(
                        ProcessErrorKind::AdmissionBusy,
                        "native_process_capacity_exhausted",
                    )
                })?;
            tokio::task::spawn_blocking(move || {
                supervisor.validate(&request, &permit)?;
                if !sandbox::capability(request.isolation).available {
                    return Err(invalid(
                        ProcessErrorKind::CapabilityUnavailable,
                        "native_profile_unavailable",
                    ));
                }
                // Probe/check work can take time. Recheck deadline/cancel/hash
                // immediately before the OS side effect.
                supervisor.validate(&request, &permit)?;
                #[cfg(target_os = "linux")]
                {
                    linux::start(request, permit, slot)
                }
                #[cfg(not(target_os = "linux"))]
                {
                    drop(slot);
                    Err(invalid(
                        ProcessErrorKind::CapabilityUnavailable,
                        "os_supervisor_not_verified",
                    ))
                }
            })
            .await
            .map_err(|_| ProcessError::unknown("supervisor_worker_lost"))?
        })
    }
}

impl ProcessInventory for NativeProcessSupervisor {
    fn inspect(&self, identity: &ProcessIdentity) -> ProcessObservation {
        #[cfg(target_os = "linux")]
        {
            linux::inspect(identity)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = identity;
            ProcessObservation::Unknown
        }
    }
    fn inspect_tree(
        &self,
        identity: &ProcessIdentity,
        profile: IsolationProfile,
    ) -> ProcessTreeObservation {
        #[cfg(target_os = "linux")]
        {
            linux::inspect_tree(identity, profile)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (identity, profile);
            ProcessTreeObservation::Unknown
        }
    }
}

pub fn executable_digest(path: &Path) -> Result<Digest, ProcessError> {
    use std::io::Read;
    let mut file = fs::File::open(path)
        .map_err(|_| invalid(ProcessErrorKind::InvalidRequest, "executable_unreadable"))?;
    let mut hash = Sha256::new();
    let mut buffer = [0_u8; 65_536];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|_| invalid(ProcessErrorKind::InvalidRequest, "executable_hash_failed"))?;
        if read == 0 {
            break;
        }
        hash.update(&buffer[..read]);
    }
    digest_from_hash(hash)
}

pub fn request_digest(request: &SpawnRequest) -> Result<Digest, ProcessError> {
    let mut hash = Sha256::new();
    hash.update(request.canonical_binding()?);
    digest_from_hash(hash)
}

pub(crate) fn digest_from_hash(hash: Sha256) -> Result<Digest, ProcessError> {
    Digest::new(format!("{:x}", hash.finalize()))
        .map_err(|_| ProcessError::unknown("sha256_encoding_failed"))
}

pub(crate) fn canonical(path: &Path) -> Result<PathBuf, ProcessError> {
    if !path.is_absolute() {
        return Err(invalid(
            ProcessErrorKind::InvalidRequest,
            "absolute_path_required",
        ));
    }
    fs::canonicalize(path)
        .map_err(|_| invalid(ProcessErrorKind::InvalidRequest, "path_resolution_failed"))
}

pub(crate) fn unix_ms() -> Result<u64, ProcessError> {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| invalid(ProcessErrorKind::InvalidRequest, "clock_before_epoch"))?;
    u64::try_from(duration.as_millis())
        .map_err(|_| invalid(ProcessErrorKind::InvalidRequest, "clock_out_of_range"))
}

pub(crate) fn invalid(kind: ProcessErrorKind, code: &'static str) -> ProcessError {
    ProcessError::no_effect(kind, code)
}
