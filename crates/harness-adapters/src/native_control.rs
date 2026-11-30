//! Local controller singleton and authenticated, read-only command boundary.
//! The bearer secret is never sent over the socket or included in diagnostics.
//! This is not a worker sandbox or a full background execution scheduler.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::Path;
use std::time::Duration;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum LocalCommand {
    Capabilities {},
    Status {
        run_id: String,
    },
    Inventory {
        run_id: String,
    },
    /// Only a fixed controller-owned fixture recipe. The composition root must
    /// explicitly enable this command; default serving remains read-only.
    RunFixture {
        run_id: String,
        scenario: LocalFixtureScenario,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalFixtureScenario {
    Pass,
    Fail,
    Missing,
    MalformedChecker,
}
impl LocalCommand {
    fn validate(&self) -> Result<(), ControlError> {
        match self {
            Self::Capabilities {} => Ok(()),
            Self::Status { run_id }
            | Self::Inventory { run_id }
            | Self::RunFixture { run_id, .. } => harness_domain::RunId::new(run_id.clone())
                .map(|_| ())
                .map_err(|_| ControlError::InvalidCommand),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ControlError {
    UnsupportedPlatform,
    CapabilityUnavailable,
    AlreadyRunning,
    UnsafePath,
    Permissions,
    InvalidCommand,
    Authentication,
    FrameLimit,
    Timeout,
    Io,
}
impl fmt::Display for ControlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "local controller: {self:?}")
    }
}
impl std::error::Error for ControlError {}

#[derive(Clone, Debug, Serialize)]
pub struct ControlCapability {
    pub available: bool,
    pub backend: &'static str,
    pub code: &'static str,
}

#[cfg(not(target_os = "linux"))]
pub fn capability() -> ControlCapability {
    ControlCapability {
        available: false,
        backend: "unimplemented",
        code: "os_controller_not_verified",
    }
}

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{
    canonical_database_path, capability, prepare_database_file, request, AuthenticatedLocalSession,
    ControllerGuard,
};

#[cfg(not(target_os = "linux"))]
pub fn canonical_database_path(_: &Path) -> Result<std::path::PathBuf, ControlError> {
    Err(ControlError::UnsupportedPlatform)
}
#[cfg(not(target_os = "linux"))]
pub fn prepare_database_file(_: &Path) -> Result<(), ControlError> {
    Err(ControlError::UnsupportedPlatform)
}

#[cfg(not(target_os = "linux"))]
pub struct ControllerGuard;
#[cfg(not(target_os = "linux"))]
impl ControllerGuard {
    pub fn acquire(_: &Path) -> Result<Self, ControlError> {
        Err(ControlError::UnsupportedPlatform)
    }
    pub fn accept(&self, _: Duration) -> Result<Option<AuthenticatedLocalSession>, ControlError> {
        Err(ControlError::UnsupportedPlatform)
    }
    pub fn endpoint(&self) -> &Path {
        Path::new("")
    }
}
#[cfg(not(target_os = "linux"))]
pub struct AuthenticatedLocalSession;
#[cfg(not(target_os = "linux"))]
impl AuthenticatedLocalSession {
    pub fn command(&self) -> Option<&LocalCommand> {
        None
    }
    pub fn respond(self, _: &str) -> Result<(), ControlError> {
        Err(ControlError::UnsupportedPlatform)
    }
}
#[cfg(not(target_os = "linux"))]
pub fn request(_: &Path, command: &LocalCommand, _: Duration) -> Result<String, ControlError> {
    command.validate()?;
    Err(ControlError::UnsupportedPlatform)
}

// Keep the same public imports on every target, with unsupported targets
// returning errors before opening a socket or modifying a control directory.
#[cfg(target_os = "linux")]
const _: fn(&Path, &LocalCommand, Duration) -> Result<String, ControlError> = request;
