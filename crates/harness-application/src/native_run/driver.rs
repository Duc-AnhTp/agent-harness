//! Claim-before-spawn and receipt/effect/usage lifecycle. No workflow decision.
use super::{NativeCheckpoint, NativeCheckpoints, NativeExecutionSpec, ProcessReceiptCodec};
use crate::authorization::AuthenticatedPrincipal;
use crate::execution::Termination;
use crate::native_journal::{
    NativeDispatchJournal, NativeDispatchPermit, NativeIntent, NativeObservation,
    NativeObservationKind, NativeObservationWriter, NativeOwner, NativeState, NativeUsageReceipt,
};
use crate::native_process::{
    identity_text, CapabilityReport, IsolationProfile, ProcessReceipt, ProcessStopCause,
    ProcessSupervisor, TeardownScope,
};
use crate::persistence::StoreError;
use harness_domain::Digest;

/// Composed execution capabilities. No registration, retry or candidate decision.
pub struct NativeExecutionDriver<'a> {
    dispatch: &'a dyn NativeDispatchJournal,
    observations: &'a dyn NativeObservationWriter,
    supervisor: &'a dyn ProcessSupervisor,
    receipt_codec: &'a dyn ProcessReceiptCodec,
    checkpoints: &'a dyn NativeCheckpoints,
}
impl<'a> NativeExecutionDriver<'a> {
    pub fn new(
        dispatch: &'a dyn NativeDispatchJournal,
        observations: &'a dyn NativeObservationWriter,
        supervisor: &'a dyn ProcessSupervisor,
        receipt_codec: &'a dyn ProcessReceiptCodec,
        checkpoints: &'a dyn NativeCheckpoints,
    ) -> Self {
        Self {
            dispatch,
            observations,
            supervisor,
            receipt_codec,
            checkpoints,
        }
    }

    pub(super) async fn capability(&self, profile: IsolationProfile) -> CapabilityReport {
        self.supervisor.capability(profile).await
    }

    pub(super) fn checkpoint(&self, role: &str, checkpoint: NativeCheckpoint) {
        self.checkpoints.reached(role, checkpoint);
    }

    pub(super) async fn execute(
        &self,
        principal: &AuthenticatedPrincipal,
        id: &str,
        owner: NativeOwner,
        spec: NativeExecutionSpec,
    ) -> Result<ProcessReceipt, StoreError> {
        let role = owner.role();
        let request_digest = spec.request_digest.clone();
        let expected_profile = spec.request.isolation;
        self.dispatch
            .prepare_native(
                principal,
                NativeIntent {
                    operation_id: id.into(),
                    owner,
                    binding: spec.binding,
                    request_digest: spec.request_digest,
                    workspace_digest: spec.workspace_digest,
                    profile: spec.profile,
                    metering: spec.metering,
                    model: spec.model,
                },
            )
            .await?;
        self.checkpoints
            .reached(role, NativeCheckpoint::AfterIntent);
        let permit = NativeDispatchPermit::claim(self.dispatch, principal, id).await?;
        self.checkpoints.reached(role, NativeCheckpoint::AfterClaim);
        let process = match self.supervisor.start(spec.request, permit).await {
            Ok(process) => process,
            Err(_) => {
                self.quarantine(principal, id, "spawn_not_acknowledged")
                    .await?;
                return Err(StoreError::Unavailable("native_spawn_unconfirmed".into()));
            }
        };
        self.checkpoints.reached(role, NativeCheckpoint::AfterSpawn);
        let identity = identity_text(process.identity());
        if process.operation_id() != id {
            process.cancel();
            let _ = process.finish().await;
            self.quarantine(principal, id, "supervisor_session_binding_mismatch")
                .await?;
            return Err(StoreError::Conflict);
        }
        if let Err(error) = self
            .observations
            .observe_native(
                principal,
                id,
                observation(
                    "running",
                    NativeObservationKind::Running {
                        process_identity: identity.clone(),
                    },
                ),
            )
            .await
        {
            process.cancel();
            let _ = process.finish().await;
            return Err(error);
        }
        let receipt = match process.finish().await {
            Ok(receipt) => receipt,
            Err(_) => {
                self.quarantine(principal, id, "process_receipt_lost")
                    .await?;
                return Err(StoreError::Unavailable("native_receipt_unconfirmed".into()));
            }
        };
        if receipt.operation_id != id
            || receipt.request_digest != request_digest
            || receipt.profile != expected_profile
            || identity_text(&receipt.identity) != identity
        {
            self.quarantine(principal, id, "supervisor_receipt_binding_mismatch")
                .await?;
            return Err(StoreError::Conflict);
        }
        let (receipt_digest, receipt_bytes) = self.receipt_codec.encode_receipt(&receipt)?;
        self.observations
            .observe_native(
                principal,
                id,
                observation(
                    "exited",
                    NativeObservationKind::Exited {
                        process_identity: identity,
                        exit_code: receipt.exit_code,
                        teardown_confirmed: receipt.termination == Termination::Confirmed,
                        receipt_digest,
                        receipt_bytes,
                    },
                ),
            )
            .await?;
        self.checkpoints.reached(role, NativeCheckpoint::AfterExit);
        if receipt.termination != Termination::Confirmed
            || receipt.stop_cause != ProcessStopCause::Exited
            || receipt.stdout.truncated
            || receipt.stderr.truncated
            || !receipt.stdin_delivered
            || (receipt.profile == IsolationProfile::Restricted
                && receipt.teardown_scope != TeardownScope::IsolatedPidNamespace)
        {
            self.quarantine(principal, id, "native_process_not_cleanly_completed")
                .await?;
            return Err(StoreError::Unavailable("native_process_incomplete".into()));
        }
        Ok(receipt)
    }

    pub(super) async fn complete(
        &self,
        principal: &AuthenticatedPrincipal,
        id: &str,
        role: &str,
        effect: Digest,
        usage: NativeUsageReceipt,
    ) -> Result<u64, StoreError> {
        self.observations
            .observe_native(
                principal,
                id,
                observation(
                    "effect",
                    NativeObservationKind::Effect {
                        effect_digest: effect,
                        collector: "native-trusted-collector-v1".into(),
                    },
                ),
            )
            .await?;
        self.checkpoints
            .reached(role, NativeCheckpoint::AfterEffect);
        let result = self
            .observations
            .observe_native(
                principal,
                id,
                observation("terminal-usage", NativeObservationKind::Usage(usage)),
            )
            .await?;
        self.checkpoints.reached(role, NativeCheckpoint::AfterUsage);
        if result.state != NativeState::TerminalConfirmed {
            return Err(StoreError::Unavailable(
                "native_terminal_usage_incomplete".into(),
            ));
        }
        result
            .observed_tokens
            .ok_or_else(|| StoreError::Invalid("terminal usage absent".into()))
    }
    pub(super) async fn quarantine(
        &self,
        principal: &AuthenticatedPrincipal,
        id: &str,
        code: &str,
    ) -> Result<(), StoreError> {
        self.observations
            .observe_native(
                principal,
                id,
                observation(
                    "quarantine",
                    NativeObservationKind::Unknown {
                        reason: code.into(),
                    },
                ),
            )
            .await
            .map(|_| ())
    }
}

fn observation(id: &str, kind: NativeObservationKind) -> NativeObservation {
    NativeObservation {
        observation_id: id.into(),
        kind,
    }
}
