//! Pure deterministic rules for frozen requirements, scoped execution and gates.
//!
//! Domain types distinguish a claim from ingested evidence. Trusted adapters
//! still authenticate invocations, hash actual bytes and enforce OS isolation;
//! Rust visibility is not a process or credential security boundary.

#![forbid(unsafe_code)]

mod acceptance;
mod evidence;
mod failure;
mod identifiers;
mod ownership;
pub mod policy;
mod scope;
mod task;

pub use acceptance::{
    AcceptanceContract, AcceptanceDecision, Candidate, CheckerSpec, ContractError, Coverage,
    ExpectedResult, GateFailure, GateReport, ObservedResult, Requirement,
};
pub use evidence::{
    ArtifactReceipt, EvidenceError, RawEvidence, TrustedInvocation, VerificationProvenance,
    VerifiedEvidence,
};
pub use failure::{EffectCertainty, Failure, FailureCause, RecoveryAction};
pub use identifiers::{
    AttemptId, CandidateId, ContractId, CriterionId, DecisionId, Digest, DigestError, EngineId,
    EvidenceId, Fingerprint, IdentifierError, InvocationId, OperationId, PolicyId, PrincipalId,
    ProjectId, ReservationId, RunId, StepExecutionId, TaskId, VerificationId, VerifierId,
};
pub use ownership::{DurableOwnershipVersion, VerificationOwner};
pub use scope::{DomainError, ExecutionScope, RunScope};
pub use task::{
    Attempt, AttemptStatus, ExecutionOwner, RunStatus, StepExecution, StepStatus, Task, TaskStatus,
    WorkflowRun,
};
