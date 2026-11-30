use std::fmt;

/// Cause and effect certainty are separate: an infrastructure error can occur
/// before dispatch, or after a remote operation completed but its ACK was lost.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FailureCause {
    Product,
    Authentication,
    Quota,
    Infrastructure,
    Protocol,
    Policy,
    Timeout,
    Cancelled,
    Conflict,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EffectCertainty {
    NoEffect,
    Confirmed,
    Partial,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecoveryAction {
    Repair,
    RetryAfterBackoff,
    WaitForCredentials,
    WaitForQuota,
    Blocked,
    Cancelled,
    Reconcile,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Failure {
    cause: FailureCause,
    certainty: EffectCertainty,
    message: String,
}

impl Failure {
    pub fn new(
        cause: FailureCause,
        certainty: EffectCertainty,
        message: impl Into<String>,
    ) -> Self {
        Self {
            cause,
            certainty,
            message: message.into(),
        }
    }
    pub fn cause(&self) -> FailureCause {
        self.cause
    }
    pub fn certainty(&self) -> EffectCertainty {
        self.certainty
    }
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Recommendation only. The application must also enforce retry limits,
    /// deadlines, remaining budget, authorization and operation idempotency.
    pub fn recovery_action(&self) -> RecoveryAction {
        use EffectCertainty::{NoEffect, Partial, Unknown};
        use FailureCause::*;
        if matches!(self.certainty, Partial | Unknown) {
            return RecoveryAction::Reconcile;
        }
        match self.cause {
            Product => RecoveryAction::Repair,
            Authentication => RecoveryAction::WaitForCredentials,
            Quota => RecoveryAction::WaitForQuota,
            Infrastructure | Timeout if self.certainty == NoEffect => {
                RecoveryAction::RetryAfterBackoff
            }
            Cancelled => RecoveryAction::Cancelled,
            Infrastructure | Timeout | Protocol | Policy | Conflict => RecoveryAction::Blocked,
        }
    }
}
impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}/{:?}: {}", self.cause, self.certainty, self.message)
    }
}
impl std::error::Error for Failure {}
