//! Runtime-neutral execution contracts. Engine completion is never acceptance.
//!
//! An authenticated application service constructs these internal requests after
//! resolving policy and reserving budget. They are not client-writable DTOs.

use crate::authorization::ExecutionBoundary;
use crate::persistence::{AttemptLease, BuilderStore, StoreError};
use harness_domain::policy::Role;
use harness_domain::{Digest, EngineId, ExecutionScope, Failure, FailureCause, ProjectId};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Instant;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A cancellation request is separate from an acknowledged termination.
pub trait CancellationSignal: Send + Sync {
    fn request_cancel(&self);
    fn is_cancelled(&self) -> bool;
    fn cancelled(&self) -> BoxFuture<'_, ()>;
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Capability {
    EventStream,
    ExplicitResume,
    Cancellation,
    StructuredOutput,
    Usage,
    Quota,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Support {
    Supported,
    Unsupported,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CapabilitySource {
    Documentation,
    OfflineFixture,
    LiveProbe,
}

#[derive(Clone, Debug)]
pub struct CapabilitySnapshot {
    pub engine_id: EngineId,
    pub engine_version: Option<String>,
    pub source: CapabilitySource,
    pub capabilities: BTreeMap<Capability, Support>,
}

impl CapabilitySnapshot {
    /// Documentation/fixtures are not evidence that an installed CLI supports
    /// the required behavior. This structural predicate is not authorization:
    /// the owning service must authenticate the probe and check scope/expiry.
    pub fn require_live(&self, required: &[Capability]) -> Result<(), Failure> {
        if self.source != CapabilitySource::LiveProbe
            || self
                .engine_version
                .as_deref()
                .is_none_or(|version| !valid_label(version))
        {
            return Err(preflight_failure("live capability probe is required"));
        }
        if required.iter().any(|capability| {
            self.capabilities.get(capability).copied() != Some(Support::Supported)
        }) {
            return Err(preflight_failure("a required capability is not verified"));
        }
        Ok(())
    }
}

pub trait EngineProbe: Send + Sync {
    fn probe(&self) -> BoxFuture<'_, Result<CapabilitySnapshot, Failure>>;
}

/// Identity of the trusted execution environment, not a filesystem path from a
/// prompt. The workspace manager must resolve workspace_id before launching.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionScope {
    pub engine_id: EngineId,
    pub engine_version: String,
    pub auth_profile: String,
    pub project_id: ProjectId,
    pub workspace_id: String,
    pub role: Role,
    pub policy_digest: Digest,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeSession {
    pub id: String,
    pub scope: SessionScope,
}

impl NativeSession {
    /// Explicit sessions may cross attempts, but never execution boundaries.
    /// A separate durable lease prevents concurrent use of the same session.
    pub fn validate_resume(&self, expected: &SessionScope) -> Result<(), Failure> {
        if !valid_label(&self.id) || &self.scope != expected {
            return Err(preflight_failure("native session scope does not match"));
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct EngineSelection {
    pub engine_id: EngineId,
    pub model: Option<String>,
    pub reasoning_effort: Option<String>,
    pub auth_profile: String,
}

impl EngineSelection {
    /// Syntactic validation only. Selection is never execution authority.
    pub fn validate(&self) -> Result<(), Failure> {
        if !valid_label(&self.auth_profile)
            || self
                .model
                .as_deref()
                .is_some_and(|value| !valid_label(value))
            || self
                .reasoning_effort
                .as_deref()
                .is_some_and(|value| !valid_label(value))
        {
            return Err(preflight_failure(
                "execution configuration contains an invalid identity",
            ));
        }
        Ok(())
    }
}

pub struct ExecutionRequest {
    pub scope: ExecutionScope,
    pub selection: EngineSelection,
    pub session_scope: SessionScope,
    pub resume: Option<NativeSession>,
    pub prompt: String,
    pub deadline: Instant,
    pub cancellation: Arc<dyn CancellationSignal>,
}

impl ExecutionRequest {
    pub fn validate(&self) -> Result<(), Failure> {
        self.selection.validate()?;
        if !valid_label(&self.session_scope.engine_version)
            || !valid_label(&self.session_scope.auth_profile)
            || !valid_label(&self.session_scope.workspace_id)
        {
            return Err(preflight_failure(
                "execution configuration contains an invalid identity",
            ));
        }
        if self.selection.engine_id != self.session_scope.engine_id
            || self.selection.auth_profile != self.session_scope.auth_profile
            || self.scope.project_id() != &self.session_scope.project_id
        {
            return Err(preflight_failure("execution and session scope disagree"));
        }
        if let Some(session) = &self.resume {
            session.validate_resume(&self.session_scope)?;
        }
        if self.cancellation.is_cancelled() {
            return Err(Failure::new(
                FailureCause::Cancelled,
                harness_domain::EffectCertainty::NoEffect,
                "execution was cancelled before dispatch",
            ));
        }
        if self.deadline <= Instant::now() {
            return Err(Failure::new(
                FailureCause::Timeout,
                harness_domain::EffectCertainty::NoEffect,
                "execution deadline elapsed before dispatch",
            ));
        }
        Ok(())
    }
}

// Preserve the existing execution-event import path for callers. The ledger
// contract and its shared types are owned by the accounting application port.
pub use crate::accounting::{UsageMode, UsageSample};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CompletionStatus {
    Completed,
    Denied,
    QuotaLimited,
    Failed,
    ProtocolError,
    TimedOut,
    Cancelled,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Termination {
    Confirmed,
    Unknown,
}

#[derive(Clone, Debug)]
pub struct ExecutionOutcome {
    pub status: CompletionStatus,
    pub exit_code: Option<i32>,
    /// OS adapters must confirm the whole owned process tree, not just a parent.
    pub termination: Termination,
    pub failure: Option<Failure>,
}

#[derive(Clone, Debug)]
pub enum ExecutionEvent {
    Started {
        native_session_id: String,
    },
    TextDelta(String),
    Usage(UsageSample),
    PermissionDenied,
    QuotaLimited,
    /// Bounded diagnostic code only; raw vendor data belongs in a redacted store.
    Diagnostic {
        code: String,
    },
    Terminal(ExecutionOutcome),
}

/// An in-process, move-only permit. Only a successful durable claim can mint
/// it. A missing response must be reconciled, not used to issue another claim.
pub struct DispatchPermit {
    request: ExecutionRequest,
    boundary: ExecutionBoundary,
}
impl DispatchPermit {
    pub async fn claim(
        store: &(impl BuilderStore + ?Sized),
        lease: &AttemptLease,
        request: ExecutionRequest,
    ) -> Result<Self, StoreError> {
        request
            .validate()
            .map_err(|e| StoreError::Invalid(e.to_string()))?;
        if &request.scope != lease.scope() {
            return Err(StoreError::Conflict);
        }
        let boundary = store.claim_dispatch(lease, &request.session_scope).await?;
        Ok(Self { request, boundary })
    }
    pub fn boundary(&self) -> ExecutionBoundary {
        self.boundary
    }
    /// Only an execution adapter consumes the permit. It must check deadline,
    /// cancellation and the effective isolation immediately before dispatch.
    pub fn into_request(self) -> ExecutionRequest {
        self.request
    }
}

pub trait EngineRunner: Send + Sync {
    fn start(
        &self,
        permit: DispatchPermit,
    ) -> BoxFuture<'_, Result<Box<dyn ExecutionSession>, Failure>>;
}

/// A bounded stream whose terminal event follows confirmed stop or explicitly
/// reports Unknown. Dropping a future is not a cancellation acknowledgement.
pub trait ExecutionSession: Send {
    fn next_event(&mut self) -> BoxFuture<'_, Result<Option<ExecutionEvent>, Failure>>;
    fn request_cancel(&self);
    /// Drains output while waiting so a full queue cannot deadlock shutdown.
    fn finish(self: Box<Self>) -> BoxFuture<'static, Result<ExecutionOutcome, Failure>>;
}

fn preflight_failure(message: &'static str) -> Failure {
    Failure::new(
        FailureCause::Policy,
        harness_domain::EffectCertainty::NoEffect,
        message,
    )
}

fn valid_label(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 255
        && value.trim() == value
        && !value.chars().any(char::is_control)
}
