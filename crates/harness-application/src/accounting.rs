//! Runtime-independent, durable usage accounting. Provider observations are
//! distinct from billing receipts and never grant permission to execute.
use crate::execution::BoxFuture;
use crate::persistence::{AttemptLease, StoreError};
use harness_domain::{EngineId, ProjectId};

/// Billing identity is independent of an invocation/role. A new policy does
/// not reset provider session counters or establish a fresh counter epoch.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct AccountingScope {
    pub engine_id: EngineId,
    pub auth_profile: String,
    pub project_id: ProjectId,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UsageMode {
    TurnDelta,
    SessionCumulative,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UsageSample {
    /// Stable transport record identity; replay must retain this identity.
    pub event_key: String,
    pub session_id: String,
    /// A reset must be reconciled explicitly before assigning a new epoch.
    pub epoch: u64,
    pub mode: UsageMode,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UsageDelta {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub duplicate: bool,
}

/// Application-owned ledger port. Implementations atomically persist the
/// sample identity, counter baseline, observed budget and journal entry before
/// acknowledging a sample. A lost response must be replayed with the same
/// identity and payload; it must not reset counters or transfer session owner.
///
/// Missing counters remain unknown. Recording all samples received so far
/// does not establish terminal completeness or provider billing finality.
pub trait AccountingStore: Send + Sync {
    /// A fresh epoch requires a confirmed new session. A resumed session must
    /// retain its existing baseline and current owner; this is not a grant to
    /// continue a session under a different attempt.
    fn bind_usage_session(
        &self,
        lease: &AttemptLease,
        scope: AccountingScope,
        session_id: String,
        epoch: u64,
        mode: UsageMode,
        fresh: bool,
    ) -> BoxFuture<'_, Result<(), StoreError>>;

    fn record_usage(
        &self,
        lease: &AttemptLease,
        scope: AccountingScope,
        sample: UsageSample,
    ) -> BoxFuture<'_, Result<UsageDelta, StoreError>>;
}
