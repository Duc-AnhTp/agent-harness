use harness_application::authorization::{
    AuthenticatedPrincipal, AuthorizationError, Authorizer, ExecutionBoundary, PolicyRepository,
    ProjectPolicy,
};
use harness_application::execution::BoxFuture;
use harness_application::persistence::StoreError;
use harness_domain::{
    AttemptId, Digest, EngineId, ExecutionScope, PrincipalId, ProjectId, RunId, StepExecutionId,
    TaskId,
};
use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Context, Poll, Waker};

struct PolicyStub {
    result: Result<ProjectPolicy, StoreError>,
    reads: AtomicUsize,
}
impl PolicyStub {
    fn with(policy: ProjectPolicy) -> Self {
        Self {
            result: Ok(policy),
            reads: AtomicUsize::new(0),
        }
    }
}
impl PolicyRepository for PolicyStub {
    fn current_policy(&self, _: &ProjectId) -> BoxFuture<'_, Result<ProjectPolicy, StoreError>> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        Box::pin(std::future::ready(self.result.clone()))
    }
}

// This test repository always returns a ready future. Never use this helper for
// real execution: a pending future needs a runtime that drives I/O and wakeups.
fn ready<F: Future>(future: F) -> F::Output {
    let mut future = Box::pin(future);
    match future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("test stub unexpectedly needs an executor"),
    }
}
fn policy() -> ProjectPolicy {
    ProjectPolicy {
        project_id: ProjectId::new("project").unwrap(),
        revision: 7,
        digest: Digest::new("7".repeat(64)).unwrap(),
        owner: PrincipalId::new("owner").unwrap(),
        allowed_engines: vec![EngineId::new("allowed-engine").unwrap()],
        require_sandbox: false,
        run_token_limit: 10_000,
        attempt_token_limit: 2_000,
    }
}
fn owner() -> AuthenticatedPrincipal {
    AuthenticatedPrincipal::local_owner(PrincipalId::new("owner").unwrap())
}
fn scope() -> ExecutionScope {
    ExecutionScope::new(
        ProjectId::new("project").unwrap(),
        TaskId::new("task").unwrap(),
        1,
        RunId::new("run").unwrap(),
        StepExecutionId::new("step").unwrap(),
        AttemptId::new("attempt").unwrap(),
    )
    .unwrap()
}
fn engine() -> EngineId {
    EngineId::new("allowed-engine").unwrap()
}

#[test]
fn grant_is_bound_to_repository_policy_identity_and_exact_execution_scope() {
    let repository = PolicyStub::with(policy());
    let authorizer = Authorizer::new(&repository);
    let grant = ready(authorizer.authorize_attempt(
        &owner(),
        scope(),
        engine(),
        1_000,
        ExecutionBoundary::Synthetic,
    ))
    .unwrap();
    assert_eq!(repository.reads.load(Ordering::Relaxed), 1);
    assert_eq!(grant.scope(), &scope());
    assert_eq!(grant.policy(), &policy());
    assert_eq!(grant.principal(), owner().id());
    assert_eq!(grant.engine(), &engine());
    assert_eq!(grant.reserved_tokens(), 1_000);
    assert_eq!(grant.boundary(), ExecutionBoundary::Synthetic);
}

#[test]
fn an_authenticated_identity_cannot_act_as_another_project_owner() {
    let repository = PolicyStub::with(policy());
    let outsider = AuthenticatedPrincipal::local_owner(PrincipalId::new("outsider").unwrap());
    let result = ready(Authorizer::new(&repository).authorize_attempt(
        &outsider,
        scope(),
        engine(),
        1_000,
        ExecutionBoundary::Synthetic,
    ));
    assert!(matches!(result, Err(AuthorizationError::Denied(_))));
}

#[test]
fn a_misrouted_policy_record_does_not_authorize_a_different_project() {
    let mut wrong = policy();
    wrong.project_id = ProjectId::new("other-project").unwrap();
    let repository = PolicyStub::with(wrong);
    let result = ready(Authorizer::new(&repository).authorize_attempt(
        &owner(),
        scope(),
        engine(),
        1_000,
        ExecutionBoundary::Synthetic,
    ));
    assert!(matches!(result, Err(AuthorizationError::Denied(_))));
}

#[test]
fn requested_engine_must_be_in_authoritative_allowlist() {
    let repository = PolicyStub::with(policy());
    let result = ready(Authorizer::new(&repository).authorize_attempt(
        &owner(),
        scope(),
        EngineId::new("unlisted-engine").unwrap(),
        1_000,
        ExecutionBoundary::Synthetic,
    ));
    assert!(matches!(result, Err(AuthorizationError::Denied(_))));
}

#[test]
fn required_sandbox_cannot_be_satisfied_by_native_or_synthetic_execution() {
    let mut strict = policy();
    strict.require_sandbox = true;
    let repository = PolicyStub::with(strict);
    for boundary in [ExecutionBoundary::Synthetic, ExecutionBoundary::UserProcess] {
        let result = ready(Authorizer::new(&repository).authorize_attempt(
            &owner(),
            scope(),
            engine(),
            1_000,
            boundary,
        ));
        assert!(matches!(result, Err(AuthorizationError::Denied(_))));
    }
    // A trusted backend can attest the enforced boundary. This enum value is
    // not an assertion accepted from a client and does not implement a sandbox.
    assert!(ready(Authorizer::new(&repository).authorize_attempt(
        &owner(),
        scope(),
        engine(),
        1_000,
        ExecutionBoundary::VerifiedSandbox
    ))
    .is_ok());
}

#[test]
fn zero_or_oversized_reservation_is_rejected_before_dispatch() {
    let repository = PolicyStub::with(policy());
    for tokens in [0, 2_001, u64::MAX] {
        assert!(matches!(
            ready(Authorizer::new(&repository).authorize_attempt(
                &owner(),
                scope(),
                engine(),
                tokens,
                ExecutionBoundary::Synthetic
            )),
            Err(AuthorizationError::Denied(_))
        ));
    }
    let mut limited = policy();
    limited.run_token_limit = 100;
    let run_limited_repository = PolicyStub::with(limited);
    assert!(matches!(
        ready(Authorizer::new(&run_limited_repository).authorize_attempt(
            &owner(),
            scope(),
            engine(),
            101,
            ExecutionBoundary::Synthetic
        )),
        Err(AuthorizationError::Denied(_))
    ));
}

#[test]
fn policy_absence_or_storage_failure_does_not_fall_back_to_permissive_defaults() {
    for error in [
        StoreError::NotFound,
        StoreError::Unavailable("offline".into()),
    ] {
        let repository = PolicyStub {
            result: Err(error),
            reads: AtomicUsize::new(0),
        };
        assert!(matches!(
            ready(Authorizer::new(&repository).authorize_attempt(
                &owner(),
                scope(),
                engine(),
                1_000,
                ExecutionBoundary::Synthetic
            )),
            Err(AuthorizationError::Store(_))
        ));
    }
}
