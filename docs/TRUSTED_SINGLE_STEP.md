# Trusted single-step planning registry — ADR 056

> **Cập nhật ADR 057 — 30/11/2026.** Current implementation remains unchanged. [Architecture handover](ARCHITECTURE_HANDOVER.md) specifies the proposed binding/admission design and negative test matrix; [Project handover](PROJECT_HANDOVER.md) sets the compiler-first critical path. Do not apply approval to actual operational tasks; no legacy unlock or live dispatch.

**Candidate source only.** The new commands require compilation and integration testing. They do not run a model or authorize a process. No production use yet.

## Current behavior

- `planning-context` and `check-plan` are still read-only, local preflight. Multi-step proposals may be checked but cannot be approved in this slice.
- `approve-plan` loads the *current* policy and frozen contract from an existing registered task/run, not from AI JSON. It validates the exact proposal and operator routes, checks the local owner, and stores routes and a consecutive immutable revision under one `BEGIN IMMEDIATE` transaction. Exact replay of the latest approval returns the existing identity; different bytes at the same revision conflict. Policy rotation or a newer task version invalidates use of the old approval. SQL also rejects approval if execution has started on any run of that task version.
- `inspect-plan-step` reopens an existing current-schema DB read-only. It checks the latest approval, policy, route and proposal hashes and renders only descriptive context. It emits neither credentials nor native session IDs. `execution_authorized=false`; `dependencies_satisfied=null` is not a permission.
- Migration 0009 retains migrations 0001–0008 unchanged and adds `policy_role_routes` and `approved_plans`. Approval **locks legacy dispatch for the task version**; new attempts and starting runs are blocked until plan-aware admission is implemented. The approval is not reversible by deleting registry rows. Do not approve a real pending production task merely to try the feature.
- The run ID selects an existing ready registered task/version; there is not yet a plan-to-attempt or per-step execution binding. No separate CLI task intake has been implemented; the existing trusted `RunRegistrationStore` can seed a disposable test task, as the new Rust integration tests do.

## On an authorized compiler host

```bash
cargo test -p harness-adapters --test plan_registry --locked
cargo test -p harness-adapters --test plan_input --locked
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
python3 scripts/ci.py --output-dir .audit/host-trusted-plan --with-native --with-supply-chain
```

Commands below are for a disposable **registered, ready** run, on a copy of the DB. Supply actual operator routes and a one-step plan whose policy and contract digests match the registered run. The one step must cover every required criterion; no dependencies. Existing `examples/plan-proposal.json` is multi-step preflight only.

```bash
harness migrate --database state-copy.sqlite3
harness approve-plan single-step-plan.json --database state-copy.sqlite3 --run registered-run --routes operator-routes.json
harness inspect-plan-step --database state-copy.sqlite3 --run registered-run --step S01
```

The inspection must report `execution_authorized=false` and `dispatch_blocker=plan_aware_admission_not_implemented`. A second identical approval of the current head should report `replayed=true`; a different document at the same revision must fail. Do not manually edit SQL or disable triggers to unlock execution.

## H03 registry read-side candidate

The loader first selects the latest approved revision for the registered task/version, then resolves exactly the route tuple (project, policy digest, routes digest). It validates the stored relational contract digest and approval owner, exact raw plan/route bytes and typed plan semantics in the same transaction. No fallback to an older approval when the latest head is invalid. The result is private descriptive data, not a grant. The existing inspection DTO and `execution_authorized=false` remain unchanged.

New negative regression fixtures change valid JSON bytes without changing their stored hash (deliberately removing immutability triggers **only in disposable test databases**); inspection must reject. A newer logical step must supersede the earlier step. Existing legacy guard and approval tests still apply. Compiler/CI and independent review are required for this candidate.

A logical proposal ID (e.g. S01) is not the registered durable StepExecutionId (e.g. plan-run:implementation); the future binding must explicitly relate those identities and verify both against the registered run in a writer transaction. Do not rely on string equality, caller-provided JSON or an inspection response as authority.

## Next vertical slice (not implemented)

1. Compile this candidate and fix all accumulated Rust regressions. Verify V8→V9 migration with Rust and actual controller/native binary.
2. Add immutable plan-to-run/step binding to the existing authority path. Verify exact approved selection (role/engine/model/profile), current policy, task revision, workspace scope, budget reservation, ownership revision/fence and no unresolved native operation in the same transaction as reservation; recheck at claim. Introduce no parallel permit system.
3. Use the existing run acceptance contract for the single step. Only once actual candidate/verification/evidence agree can it be delivered. Test stale approval, wrong route, duplicate admission, lost ACK, crash before/after claim, rejection and cancellation. Do not weaken legacy guard until the new path is proven.
4. Integrate restricted live Codex on an authorized host; then bounded repair and patch delivery. Multi-step dependency acceptance needs a separate scoped design and evidence, not inferred from attempt exit or whole-run state.
