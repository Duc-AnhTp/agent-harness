//! Independent stage contracts; neither stage owns dispatch or acceptance authority.
use crate::execution::{BoxFuture, SessionScope};
use crate::native_journal::{NativeMetering, NativeUsageReceipt};
use crate::native_process::{ProcessReceipt, SpawnRequest};
use crate::persistence::StoreError;
use crate::verification::VerificationCommit;
use harness_domain::{
    AcceptanceContract, Candidate, Digest, ExecutionScope, VerificationProvenance,
};

pub struct NativeExecutionSpec {
    pub request: SpawnRequest,
    pub request_digest: Digest,
    pub binding: SessionScope,
    pub workspace_digest: Digest,
    pub profile: String,
    pub model: Option<String>,
    pub metering: NativeMetering,
}
pub struct NativeBuiltCandidate {
    pub candidate: Candidate,
    pub manifest: Vec<u8>,
    pub usage: NativeUsageReceipt,
}
pub struct NativeVerifiedCandidate {
    pub commit: VerificationCommit,
    pub effect_digest: Digest,
    pub usage: NativeUsageReceipt,
}

pub trait NativeBuilderStage: Send + Sync {
    fn prepare_builder(
        &self,
        scope: &ExecutionScope,
        contract: &AcceptanceContract,
    ) -> BoxFuture<'_, Result<NativeExecutionSpec, StoreError>>;
    fn collect_builder(
        &self,
        scope: &ExecutionScope,
        contract: &AcceptanceContract,
        receipt: &ProcessReceipt,
    ) -> BoxFuture<'_, Result<NativeBuiltCandidate, StoreError>>;
}

pub trait NativeCheckerStage: Send + Sync {
    fn prepare_checker(
        &self,
        candidate: &Candidate,
        contract: &AcceptanceContract,
        provenance: &VerificationProvenance,
    ) -> BoxFuture<'_, Result<NativeExecutionSpec, StoreError>>;
    fn collect_checker(
        &self,
        candidate: &Candidate,
        contract: &AcceptanceContract,
        provenance: &VerificationProvenance,
        receipt: &ProcessReceipt,
    ) -> BoxFuture<'_, Result<NativeVerifiedCandidate, StoreError>>;
}

pub trait ProcessReceiptCodec: Send + Sync {
    /// Redacted canonical receipt encoding; no raw output, argv, env or prompt.
    fn encode_receipt(&self, receipt: &ProcessReceipt) -> Result<(Digest, Vec<u8>), StoreError>;
}
