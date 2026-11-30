//! Durable native execution journal. Reads never confer dispatch authority.
//! Implementations commit intent, one-time claim, observations and accounting
//! before acknowledgement. All evidence inputs come from trusted collectors,
//! never from a worker's asserted verdict or caller-supplied PID.
use crate::authorization::{AuthenticatedPrincipal, ExecutionBoundary};
use crate::execution::{BoxFuture, SessionScope};
use crate::persistence::{AttemptLease, StoreError, VerificationLease};
use harness_domain::{Digest, RunId};

pub const UNMETERED_FIXTURE_SOURCE: &str = "trusted-fixture-v1";
pub const UNMETERED_CHECKER_SOURCE: &str = "trusted-checker-v1";

#[derive(Clone, Debug)]
pub enum NativeOwner {
    Builder(AttemptLease),
    Verification(VerificationLease),
}
impl NativeOwner {
    pub fn run_id(&self) -> &RunId {
        match self {
            Self::Builder(v) => v.scope().run_id(),
            Self::Verification(v) => v.run_id(),
        }
    }
    pub fn owner_id(&self) -> &str {
        match self {
            Self::Builder(v) => v.scope().attempt_id().as_str(),
            Self::Verification(v) => v.id().as_str(),
        }
    }
    pub fn role(&self) -> &'static str {
        match self {
            Self::Builder(_) => "builder",
            Self::Verification(_) => "verification",
        }
    }
    pub fn revision(&self) -> u64 {
        match self {
            Self::Builder(v) => v.revision(),
            Self::Verification(v) => v.revision(),
        }
    }
    pub fn fence(&self) -> u64 {
        match self {
            Self::Builder(v) => v.fence(),
            Self::Verification(v) => v.fence(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeMetering {
    ProviderTokens,
    UnmeteredFixture,
    UnmeteredChecker,
}

#[derive(Clone, Debug)]
pub struct NativeIntent {
    pub operation_id: String,
    pub owner: NativeOwner,
    pub binding: SessionScope,
    /// SHA-256 of ProcessSupervisor's canonical SpawnRequest bytes.
    pub request_digest: Digest,
    pub workspace_digest: Digest,
    pub profile: String,
    /// Exact configured model; absent model prevents continuation grants.
    pub model: Option<String>,
    pub metering: NativeMetering,
}

/// Only the storage adapter issues this after a committed unique claim. It is
/// intentionally non-Clone/non-serializable. A lost acknowledgement is not a
/// reason to reconstruct it from an operation view.
#[derive(Debug)]
pub struct NativeDispatchPermit {
    operation_id: String,
    run_id: RunId,
    revision: u64,
    fence: u64,
    request_digest: Digest,
    boundary: ExecutionBoundary,
}
impl NativeDispatchPermit {
    pub async fn claim(
        journal: &dyn NativeDispatchJournal,
        principal: &AuthenticatedPrincipal,
        operation_id: &str,
    ) -> Result<Self, StoreError> {
        let record = journal.claim_native(principal, operation_id).await?;
        if record.operation_id != operation_id
            || record.fence == 0
            || record.boundary == ExecutionBoundary::Synthetic
        {
            return Err(StoreError::Invalid("invalid committed native claim".into()));
        }
        Ok(Self {
            operation_id: record.operation_id,
            run_id: record.run_id,
            revision: record.revision,
            fence: record.fence,
            request_digest: record.request_digest,
            boundary: record.boundary,
        })
    }
    pub fn operation_id(&self) -> &str {
        &self.operation_id
    }
    pub fn run_id(&self) -> &RunId {
        &self.run_id
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn fence(&self) -> u64 {
        self.fence
    }
    pub fn request_digest(&self) -> &Digest {
        &self.request_digest
    }
    pub fn boundary(&self) -> ExecutionBoundary {
        self.boundary
    }
}

/// Trusted storage response. Only `NativeDispatchPermit::claim` converts the
/// result of a fresh journal claim into the process capability; loading a
/// record never does so. The storage port itself belongs to the trusted root.
#[derive(Debug)]
pub struct NativeClaimRecord {
    pub operation_id: String,
    pub run_id: RunId,
    pub revision: u64,
    pub fence: u64,
    pub request_digest: Digest,
    pub boundary: ExecutionBoundary,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeState {
    /// Explicit no-claim abandonment; no process was authorized.
    Abandoned,
    Prepared,
    Claimed,
    RunningObserved,
    ExitedObserved,
    EffectConfirmed,
    OutcomeUnknown,
    TerminalConfirmed,
}
#[derive(Clone, Debug)]
pub struct NativeOperationView {
    pub operation_id: String,
    pub run_id: RunId,
    pub owner_id: String,
    pub role: String,
    pub revision: u64,
    pub fence: u64,
    pub state: NativeState,
    pub request_digest: Digest,
    pub workspace_digest: Digest,
    pub policy_digest: Digest,
    pub profile: String,
    pub process_identity: Option<String>,
    pub teardown_confirmed: bool,
    pub effect_digest: Option<Digest>,
    pub usage_complete: bool,
    pub observed_tokens: Option<u64>,
    pub quarantined: bool,
    pub observations: u64,
}

/// Observation identity makes retry after lost ACK idempotent only for exact
/// identical payloads. Native operation state remains separate from run state.
#[derive(Clone, Debug)]
pub struct NativeObservation {
    pub observation_id: String,
    pub kind: NativeObservationKind,
}
#[derive(Clone, Debug)]
pub enum NativeObservationKind {
    /// Opaque OS identity must include boot/start marker and containment ID;
    /// a bare PID is never sufficient for recovery decisions.
    Running {
        process_identity: String,
    },
    Exited {
        process_identity: String,
        exit_code: Option<i32>,
        teardown_confirmed: bool,
        receipt_digest: Digest,
        /// Bounded canonical redacted process metadata, never raw streams or credentials.
        receipt_bytes: Vec<u8>,
    },
    Effect {
        effect_digest: Digest,
        collector: String,
    },
    Usage(NativeUsageReceipt),
    Unknown {
        reason: String,
    },
    /// A trusted OS inventory/collector supplies independent recovery evidence.
    /// This does not mint another permit or permit automatic redispatch.
    ReconciledStopped {
        process_identity: String,
        receipt_digest: Digest,
    },
}
#[derive(Clone, Debug)]
pub struct NativeUsageReceipt {
    pub source: String,
    pub session_id: String,
    pub receipt_digest: Digest,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub terminal: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContinuationBinding {
    pub engine: String,
    pub model: String,
    pub auth_profile: String,
    pub session_id: String,
    pub workspace_digest: Digest,
    pub policy_digest: Digest,
    pub revision: u64,
    pub fence: u64,
}
#[derive(Clone, Debug)]
pub struct ContinuationGrantRequest {
    pub grant_id: String,
    pub operation_id: String,
    pub binding: ContinuationBinding,
    pub expires_at_unix_ms: u64,
}
/// Continuation validation is distinct from OS dispatch. Consuming this grant
/// never issues NativeDispatchPermit and never transfers accounting ownership.
#[derive(Debug)]
pub struct ClaimedContinuation {
    pub grant_id: String,
    pub operation_id: String,
    pub binding: ContinuationBinding,
}

pub trait NativeDispatchJournal: Send + Sync {
    fn prepare_native(
        &self,
        principal: &AuthenticatedPrincipal,
        intent: NativeIntent,
    ) -> BoxFuture<'_, Result<NativeOperationView, StoreError>>;
    fn claim_native(
        &self,
        principal: &AuthenticatedPrincipal,
        operation_id: &str,
    ) -> BoxFuture<'_, Result<NativeClaimRecord, StoreError>>;
}

pub trait NativeOperationReader: Send + Sync {
    fn load_native(
        &self,
        operation_id: &str,
    ) -> BoxFuture<'_, Result<NativeOperationView, StoreError>>;
    fn list_native(
        &self,
        run: &RunId,
    ) -> BoxFuture<'_, Result<Vec<NativeOperationView>, StoreError>>;
}

pub trait NativeObservationWriter: Send + Sync {
    fn observe_native(
        &self,
        principal: &AuthenticatedPrincipal,
        operation_id: &str,
        observation: NativeObservation,
    ) -> BoxFuture<'_, Result<NativeOperationView, StoreError>>;
}

pub trait ContinuationStore: Send + Sync {
    fn issue_continuation(
        &self,
        principal: &AuthenticatedPrincipal,
        request: ContinuationGrantRequest,
        now_unix_ms: u64,
    ) -> BoxFuture<'_, Result<(), StoreError>>;
    fn claim_continuation(
        &self,
        principal: &AuthenticatedPrincipal,
        grant_id: &str,
        expected: ContinuationBinding,
        now_unix_ms: u64,
    ) -> BoxFuture<'_, Result<ClaimedContinuation, StoreError>>;
}
