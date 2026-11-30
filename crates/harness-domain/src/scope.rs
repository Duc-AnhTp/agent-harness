use crate::{AttemptId, ProjectId, RunId, StepExecutionId, TaskId};
use std::fmt;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DomainError {
    ZeroVersion,
    EmptyValue(&'static str),
    InvalidTransition {
        aggregate: &'static str,
        action: &'static str,
    },
    ScopeMismatch,
    ReusedAttempt,
    ReusedVerification,
    MissingAttempt,
    StaleExecutionEpoch,
    ExecutionEpochExhausted,
}
impl fmt::Display for DomainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroVersion => f.write_str("version must be at least one"),
            Self::EmptyValue(field) => write!(f, "{field} must be nonempty and trimmed"),
            Self::InvalidTransition { aggregate, action } => {
                write!(f, "{aggregate} cannot {action} in its current state")
            }
            Self::ScopeMismatch => f.write_str("aggregate scope does not match its parent"),
            Self::ReusedAttempt => f.write_str("attempt identity has already been used"),
            Self::ReusedVerification => f.write_str("verification identity has already been used"),
            Self::MissingAttempt => f.write_str("run or step has no matching current attempt"),
            Self::StaleExecutionEpoch => f.write_str("execution ownership epoch is stale"),
            Self::ExecutionEpochExhausted => f.write_str("execution ownership epoch is exhausted"),
        }
    }
}
impl std::error::Error for DomainError {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RunScope {
    project_id: ProjectId,
    task_id: TaskId,
    task_version: u64,
    run_id: RunId,
}
impl RunScope {
    pub fn new(
        project_id: ProjectId,
        task_id: TaskId,
        task_version: u64,
        run_id: RunId,
    ) -> Result<Self, DomainError> {
        if task_version == 0 {
            return Err(DomainError::ZeroVersion);
        }
        Ok(Self {
            project_id,
            task_id,
            task_version,
            run_id,
        })
    }
    pub fn project_id(&self) -> &ProjectId {
        &self.project_id
    }
    pub fn task_id(&self) -> &TaskId {
        &self.task_id
    }
    pub fn task_version(&self) -> u64 {
        self.task_version
    }
    pub fn run_id(&self) -> &RunId {
        &self.run_id
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutionScope {
    run: RunScope,
    step_id: StepExecutionId,
    attempt_id: AttemptId,
}
impl ExecutionScope {
    pub fn new(
        project_id: ProjectId,
        task_id: TaskId,
        task_version: u64,
        run_id: RunId,
        step_id: StepExecutionId,
        attempt_id: AttemptId,
    ) -> Result<Self, DomainError> {
        Ok(Self {
            run: RunScope::new(project_id, task_id, task_version, run_id)?,
            step_id,
            attempt_id,
        })
    }
    pub fn for_run(run: RunScope, step_id: StepExecutionId, attempt_id: AttemptId) -> Self {
        Self {
            run,
            step_id,
            attempt_id,
        }
    }
    pub fn run_scope(&self) -> &RunScope {
        &self.run
    }
    pub fn project_id(&self) -> &ProjectId {
        self.run.project_id()
    }
    pub fn task_id(&self) -> &TaskId {
        self.run.task_id()
    }
    pub fn task_version(&self) -> u64 {
        self.run.task_version()
    }
    pub fn run_id(&self) -> &RunId {
        self.run.run_id()
    }
    pub fn step_id(&self) -> &StepExecutionId {
        &self.step_id
    }
    pub fn attempt_id(&self) -> &AttemptId {
        &self.attempt_id
    }
}

pub(crate) fn nonempty(value: &str, field: &'static str) -> Result<(), DomainError> {
    if value.is_empty() || value.trim() != value || value.chars().any(char::is_control) {
        Err(DomainError::EmptyValue(field))
    } else {
        Ok(())
    }
}
