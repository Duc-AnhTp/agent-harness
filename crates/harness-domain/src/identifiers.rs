use std::fmt;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IdentifierError;

impl fmt::Display for IdentifierError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("identifier must be nonempty, at most 255 bytes, trimmed and contain no control characters")
    }
}
impl std::error::Error for IdentifierError {}

macro_rules! identifier {
    ($name:ident) => {
        #[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub struct $name(String);
        impl $name {
            pub fn new(value: impl Into<String>) -> Result<Self, IdentifierError> {
                let value = value.into();
                if value.is_empty()
                    || value.len() > 255
                    || value.trim() != value
                    || value.chars().any(char::is_control)
                {
                    return Err(IdentifierError);
                }
                Ok(Self(value))
            }
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}

identifier!(ProjectId);
identifier!(TaskId);
identifier!(RunId);
identifier!(StepExecutionId);
identifier!(AttemptId);
identifier!(CandidateId);
identifier!(ContractId);
identifier!(CriterionId);
identifier!(VerifierId);
identifier!(VerificationId);
identifier!(EngineId);
identifier!(InvocationId);
identifier!(EvidenceId);
identifier!(DecisionId);
identifier!(PrincipalId);
identifier!(PolicyId);
identifier!(ReservationId);
identifier!(OperationId);

/// A canonical SHA-256 value. Construction checks its representation only;
/// adapters must compute the digest from actual, frozen bytes.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Digest(String);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DigestError;
impl fmt::Display for DigestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("digest must be exactly 64 lowercase hexadecimal SHA-256 characters")
    }
}
impl std::error::Error for DigestError {}

impl Digest {
    pub fn new(value: impl Into<String>) -> Result<Self, DigestError> {
        let value = value.into();
        if value.len() != 64
            || !value
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        {
            return Err(DigestError);
        }
        Ok(Self(value))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl fmt::Display for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

pub type Fingerprint = Digest;
