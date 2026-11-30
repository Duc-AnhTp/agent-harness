//! Trusted local maintenance commands. These do not grant execution authority.
use crate::authorization::AuthenticatedPrincipal;
use crate::execution::BoxFuture;
use crate::persistence::{AttemptLease, RunView, StoreError};
use harness_domain::{AttemptId, RunId, VerificationId};

#[derive(Clone, Debug)]
pub enum SyntheticUsageTarget {
    Builder(AttemptId),
    Verification(VerificationId),
}

/// Manual attestation for the synthetic runtime only. Not native provider usage
/// or a process-termination attestation. Historical execution stays immutable.
#[derive(Clone, Debug)]
pub struct SyntheticUsageAttestation {
    pub target: SyntheticUsageTarget,
    pub final_tokens: u64,
    pub reason: String,
}

/// Synthetic-only settlement. Native execution cannot depend on this port.
pub trait MaintenanceStore: Send + Sync {
    /// Reconcile usage after a synthetic execution is known terminal. Never
    /// resolves a claimed unknown execution, changes an acceptance decision,
    /// or transfers native accounting authority.
    fn settle_synthetic_terminal_usage(
        &self,
        principal: &AuthenticatedPrincipal,
        run: &RunId,
        expected_revision: u64,
        attestation: SyntheticUsageAttestation,
    ) -> BoxFuture<'_, Result<RunView, StoreError>>;
}

pub trait BuilderAbandonmentStore: Send + Sync {
    /// Safe only when no durable builder claim exists. Retry remains explicit.
    fn abandon_unclaimed_builder(
        &self,
        principal: &AuthenticatedPrincipal,
        lease: AttemptLease,
        reason: String,
    ) -> BoxFuture<'_, Result<RunView, StoreError>>;
}
