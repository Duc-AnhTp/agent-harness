//! Authentication belongs to the transport/composition root. Policy is loaded
//! from a trusted repository, never supplied with a client execution request.
use crate::execution::BoxFuture;
use crate::persistence::StoreError;
use harness_domain::{Digest, EngineId, ExecutionScope, PrincipalId, ProjectId};
use std::fmt;

#[derive(Clone, Debug)]
pub struct AuthenticatedPrincipal {
    id: PrincipalId,
}
impl AuthenticatedPrincipal {
    /// Trusted local-owner composition root only. A future HTTP/MCP adapter must
    /// obtain this from verified credentials, not a JSON `principal` field.
    pub fn local_owner(id: PrincipalId) -> Self {
        Self { id }
    }
    pub fn id(&self) -> &PrincipalId {
        &self.id
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectPolicy {
    pub project_id: ProjectId,
    pub revision: u64,
    pub digest: Digest,
    pub owner: PrincipalId,
    pub allowed_engines: Vec<EngineId>,
    pub require_sandbox: bool,
    pub run_token_limit: u64,
    pub attempt_token_limit: u64,
}
pub trait PolicyRepository: Send + Sync {
    fn current_policy(
        &self,
        project: &ProjectId,
    ) -> BoxFuture<'_, Result<ProjectPolicy, StoreError>>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExecutionBoundary {
    Synthetic,
    UserProcess,
    VerifiedSandbox,
}

#[derive(Debug)]
pub enum AuthorizationError {
    Store(StoreError),
    Denied(&'static str),
}
impl fmt::Display for AuthorizationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(e) => write!(f, "policy store: {e}"),
            Self::Denied(m) => write!(f, "authorization denied: {m}"),
        }
    }
}
impl std::error::Error for AuthorizationError {}

/// Not serializable, no public constructor. The grant is consumed by move; unique attempt identity
/// additionally prevents replay across transactions or separately issued grants. This is an in-process type barrier,
/// not protection against arbitrary code already running in the control plane.
#[derive(Debug)]
pub struct AuthorizedAttempt {
    scope: ExecutionScope,
    principal: PrincipalId,
    policy: ProjectPolicy,
    engine: EngineId,
    reserved_tokens: u64,
    boundary: ExecutionBoundary,
}
impl AuthorizedAttempt {
    pub fn scope(&self) -> &ExecutionScope {
        &self.scope
    }
    pub fn principal(&self) -> &PrincipalId {
        &self.principal
    }
    pub fn policy(&self) -> &ProjectPolicy {
        &self.policy
    }
    pub fn engine(&self) -> &EngineId {
        &self.engine
    }
    pub fn reserved_tokens(&self) -> u64 {
        self.reserved_tokens
    }
    pub fn boundary(&self) -> ExecutionBoundary {
        self.boundary
    }
}

pub struct Authorizer<'a> {
    policies: &'a dyn PolicyRepository,
}
impl<'a> Authorizer<'a> {
    pub fn new(policies: &'a dyn PolicyRepository) -> Self {
        Self { policies }
    }
    pub async fn authorize_attempt(
        &self,
        principal: &AuthenticatedPrincipal,
        scope: ExecutionScope,
        engine: EngineId,
        requested_tokens: u64,
        boundary: ExecutionBoundary,
    ) -> Result<AuthorizedAttempt, AuthorizationError> {
        let policy = self
            .policies
            .current_policy(scope.project_id())
            .await
            .map_err(AuthorizationError::Store)?;
        if policy.project_id != *scope.project_id() || policy.owner != *principal.id() {
            return Err(AuthorizationError::Denied("principal or project mismatch"));
        }
        if !policy.allowed_engines.contains(&engine) {
            return Err(AuthorizationError::Denied("engine not permitted"));
        }
        if policy.require_sandbox && boundary != ExecutionBoundary::VerifiedSandbox {
            return Err(AuthorizationError::Denied(
                "required isolation has not been verified",
            ));
        }
        if requested_tokens == 0
            || requested_tokens > policy.attempt_token_limit
            || requested_tokens > policy.run_token_limit
        {
            return Err(AuthorizationError::Denied(
                "reservation exceeds trusted policy",
            ));
        }
        Ok(AuthorizedAttempt {
            scope,
            principal: principal.id().clone(),
            policy,
            engine,
            reserved_tokens: requested_tokens,
            boundary,
        })
    }
}
