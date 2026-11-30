//! State capability wiring. Each command delegates to its existing transaction feature.
use super::*;

impl RunReader for SqliteStore {
    fn load_run(&self, run: &RunId) -> BoxFuture<'_, Result<RunView, StoreError>> {
        self.load_run_tx(run)
    }
}

impl RunDetailReader for SqliteStore {
    fn load_contract(&self, run: &RunId) -> BoxFuture<'_, Result<AcceptanceContract, StoreError>> {
        self.load_contract_tx(run)
    }
    fn load_attempt_lease(
        &self,
        scope: &ExecutionScope,
    ) -> BoxFuture<'_, Result<AttemptLease, StoreError>> {
        self.load_attempt_lease_tx(scope)
    }
    fn inspect_dispatch(
        &self,
        lease: &AttemptLease,
    ) -> BoxFuture<'_, Result<DispatchStatus, StoreError>> {
        self.inspect_dispatch_tx(lease)
    }
    fn load_verification_lease(
        &self,
        run: &RunId,
        id: &VerificationId,
    ) -> BoxFuture<'_, Result<VerificationLease, StoreError>> {
        self.load_verification_lease_tx(run, id)
    }
    fn inspect_verification_dispatch(
        &self,
        lease: &VerificationLease,
    ) -> BoxFuture<'_, Result<DispatchStatus, StoreError>> {
        self.inspect_verification_dispatch_tx(lease)
    }
}

impl RunRegistrationStore for SqliteStore {
    fn create_run(
        &self,
        principal: &AuthenticatedPrincipal,
        registration: RunRegistration,
    ) -> BoxFuture<'_, Result<RunView, StoreError>> {
        self.create_run_tx(principal, registration)
    }
}

impl BuilderStore for SqliteStore {
    fn claim_dispatch(
        &self,
        lease: &AttemptLease,
        binding: &SessionScope,
    ) -> BoxFuture<'_, Result<ExecutionBoundary, StoreError>> {
        self.claim_dispatch_tx(lease, binding)
    }
    fn record_failure(
        &self,
        lease: AttemptLease,
        failure: Failure,
        observed_tokens: Option<u64>,
    ) -> BoxFuture<'_, Result<RunView, StoreError>> {
        self.record_failure_tx(lease, failure, observed_tokens)
    }
}

impl BuilderLifecycleStore for SqliteStore {
    fn begin_attempt(
        &self,
        grant: AuthorizedAttempt,
        expected_revision: u64,
        expected_fence: u64,
    ) -> BoxFuture<'_, Result<AttemptLease, StoreError>> {
        self.begin_attempt_tx(grant, expected_revision, expected_fence)
    }
    fn freeze_candidate(
        &self,
        lease: AttemptLease,
        candidate: Candidate,
        manifest: Vec<u8>,
        observed_builder_tokens: Option<u64>,
    ) -> BoxFuture<'_, Result<RunView, StoreError>> {
        self.freeze_candidate_tx(lease, candidate, manifest, observed_builder_tokens)
    }
}

impl VerificationStore for SqliteStore {
    fn claim_verification_dispatch(
        &self,
        principal: &AuthenticatedPrincipal,
        lease: &VerificationLease,
        candidate: &Candidate,
        contract: &AcceptanceContract,
    ) -> BoxFuture<'_, Result<(), StoreError>> {
        self.claim_verification_dispatch_tx(principal, lease, candidate, contract)
    }
    fn interrupt_verification(
        &self,
        lease: VerificationLease,
        failure: Failure,
        observed_tokens: Option<u64>,
    ) -> BoxFuture<'_, Result<RunView, StoreError>> {
        self.interrupt_verification_tx(lease, failure, observed_tokens)
    }
}

impl VerificationLifecycleStore for SqliteStore {
    fn begin_verification(
        &self,
        principal: &AuthenticatedPrincipal,
        run: &RunId,
        expected_revision: u64,
        request: VerificationRequest,
        start: VerificationStart<'_>,
    ) -> BoxFuture<'_, Result<VerificationLease, StoreError>> {
        self.begin_verification_tx(principal, run, expected_revision, request, start)
    }
    fn abandon_unclaimed_verification(
        &self,
        principal: &AuthenticatedPrincipal,
        lease: VerificationLease,
        reason: String,
    ) -> BoxFuture<'_, Result<RunView, StoreError>> {
        self.abandon_unclaimed_verification_tx(principal, lease, reason)
    }
    fn commit_verification(
        &self,
        lease: VerificationLease,
        commit: VerificationCommit,
        observed_tokens: Option<u64>,
    ) -> BoxFuture<'_, Result<RunView, StoreError>> {
        self.commit_verification_tx(lease, commit, observed_tokens)
    }
}

impl RetryStore for SqliteStore {
    fn acknowledge_retry(
        &self,
        principal: &AuthenticatedPrincipal,
        run: &RunId,
        expected_revision: u64,
        reason: String,
    ) -> BoxFuture<'_, Result<RunView, StoreError>> {
        self.acknowledge_retry_tx(principal, run, expected_revision, reason)
    }
}
