//! Read-only process inventory and evidence-bound quarantine reconciliation.
//! This never spawns, signals, settles usage, freezes candidates or accepts runs.
use crate::authorization::AuthenticatedPrincipal;
use crate::native_journal::{
    NativeObservation, NativeObservationKind, NativeObservationWriter, NativeOperationReader,
    NativeOperationView, NativeState,
};
use crate::native_process::{
    parse_process_identity, IsolationProfile, ProcessInventory, ProcessTreeObservation,
};
use crate::persistence::StoreError;
use harness_domain::{Digest, RunId};

pub trait NativeInventoryHasher: Send + Sync {
    fn digest_inventory(&self, canonical_bytes: &[u8]) -> Result<Digest, StoreError>;
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeInventoryState {
    NotRequired,
    MissingIdentity,
    InvalidIdentity,
    Running,
    StoppedOwnedGroup,
    IdentityChanged,
    Unknown,
}
pub struct NativeInventoryReport {
    pub operation: NativeOperationView,
    pub inventory: NativeInventoryState,
}
/// Read-only use case. Status does not need an observation writer or hasher.
pub struct NativeInventoryReader<'a> {
    pub reader: &'a dyn NativeOperationReader,
    pub inventory: &'a dyn ProcessInventory,
}
impl NativeInventoryReader<'_> {
    pub async fn inspect(&self, operation_id: &str) -> Result<NativeInventoryReport, StoreError> {
        let op = self.reader.load_native(operation_id).await?;
        let inventory = if matches!(
            op.state,
            NativeState::Prepared | NativeState::Abandoned | NativeState::TerminalConfirmed
        ) {
            NativeInventoryState::NotRequired
        } else if let Some(text) = &op.process_identity {
            if let Some(identity) = parse_process_identity(text) {
                let profile = match op.profile.as_str() {
                    "controlled-fixture" | "native-checker-controlled" => {
                        Some(IsolationProfile::ControlledFixture)
                    }
                    "restricted-sandbox" | "native-checker-isolated" => {
                        Some(IsolationProfile::Restricted)
                    }
                    _ => None,
                };
                match profile.map(|p| self.inventory.inspect_tree(&identity, p)) {
                    Some(ProcessTreeObservation::Running) => NativeInventoryState::Running,
                    Some(ProcessTreeObservation::Stopped)
                        if profile == Some(IsolationProfile::ControlledFixture) =>
                    {
                        NativeInventoryState::StoppedOwnedGroup
                    }
                    Some(ProcessTreeObservation::IdentityChanged) => {
                        NativeInventoryState::IdentityChanged
                    }
                    _ => NativeInventoryState::Unknown,
                }
            } else {
                NativeInventoryState::InvalidIdentity
            }
        } else {
            NativeInventoryState::MissingIdentity
        };
        Ok(NativeInventoryReport {
            operation: op,
            inventory,
        })
    }
}

/// Reconciliation is an explicit command, not an implicit part of status.
pub struct NativeReconciler<'a> {
    pub inspection: NativeInventoryReader<'a>,
    pub observations: &'a dyn NativeObservationWriter,
    pub hasher: &'a dyn NativeInventoryHasher,
}
impl NativeReconciler<'_> {
    /// Explicit restart command: quarantine unresolved operations before inventory.
    /// Current owner checks remain in the persistence adapter for each mutation.
    pub async fn reconcile_run(
        &self,
        principal: &AuthenticatedPrincipal,
        run: &RunId,
    ) -> Result<(), StoreError> {
        for operation in self.inspection.reader.list_native(run).await? {
            // A committed exit/inventory receipt already proves this process
            // stopped. Missing effect or usage still blocks completion, but a
            // restart cannot invalidate that proof or append a new quarantine
            // that an idempotently replayed recovery receipt would not clear.
            if !operation.teardown_confirmed
                && matches!(
                    operation.state,
                    NativeState::Claimed
                        | NativeState::RunningObserved
                        | NativeState::ExitedObserved
                        | NativeState::EffectConfirmed
                )
            {
                self.observations
                    .observe_native(
                        principal,
                        &operation.operation_id,
                        NativeObservation {
                            observation_id: "restart-quarantine".into(),
                            kind: NativeObservationKind::Unknown {
                                reason: "controller_restart_requires_independent_process_effect_and_usage_reconciliation".into(),
                            },
                        },
                    )
                    .await?;
            }
            self.reconcile_stopped(principal, &operation.operation_id)
                .await?;
        }
        Ok(())
    }

    /// Only an already-quarantined controlled fixture can be resolved from a
    /// complete read-only group inventory. Restricted PID namespace recovery is
    /// unknown until the OS adapter retains independently durable namespace
    /// identity. Clearing quarantine preserves any missing effect/usage proofs.
    pub async fn reconcile_stopped(
        &self,
        principal: &AuthenticatedPrincipal,
        operation_id: &str,
    ) -> Result<NativeInventoryReport, StoreError> {
        let report = self.inspection.inspect(operation_id).await?;
        if report.inventory != NativeInventoryState::StoppedOwnedGroup
            || !report.operation.quarantined
            || report.operation.state != NativeState::OutcomeUnknown
        {
            return Ok(report);
        }
        let identity = report
            .operation
            .process_identity
            .as_ref()
            .ok_or_else(|| StoreError::Invalid("missing process identity".into()))?;
        let mut bytes = b"harness-recovery-owned-group-v1\0".to_vec();
        for value in [
            report.operation.operation_id.as_str(),
            report.operation.run_id.as_str(),
            report.operation.owner_id.as_str(),
            report.operation.request_digest.as_str(),
            report.operation.workspace_digest.as_str(),
            report.operation.policy_digest.as_str(),
            report.operation.profile.as_str(),
            identity,
            "stopped-owned-group",
        ] {
            bytes.extend_from_slice(&(value.len() as u64).to_be_bytes());
            bytes.extend_from_slice(value.as_bytes());
        }
        bytes.extend_from_slice(&report.operation.revision.to_be_bytes());
        bytes.extend_from_slice(&report.operation.fence.to_be_bytes());
        let receipt_digest = self.hasher.digest_inventory(&bytes)?;
        let operation = self
            .observations
            .observe_native(
                principal,
                operation_id,
                NativeObservation {
                    observation_id: format!("recovery-stopped:{}", receipt_digest.as_str()),
                    kind: NativeObservationKind::ReconciledStopped {
                        process_identity: identity.clone(),
                        receipt_digest,
                    },
                },
            )
            .await?;
        Ok(NativeInventoryReport {
            operation,
            inventory: report.inventory,
        })
    }
}
