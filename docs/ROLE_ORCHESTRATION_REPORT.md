# Rust Agent Harness — Role-Based Orchestration First Slice (ADR 055)

## Scope and result

Operator approved the six proposed changes following the Planner–Executor–Evaluator discussion. This is the first *read-only source candidate*, not a working multi-model agent. Input: `rust-agent-harness-functional-mvp-integration-candidate.zip`, SHA-256 `ea4bc0813738c2a95f65a087b8c0f31ec4ea0b12ef62b1b62c93ab50d3f76a95`; all 9,563 input records verified.

- Added `harness-application/src/planning.rs`: concrete static role routes, structured sequential plan validation, checked-step lookup. Reject project/digest mismatches, zero revisions, disallowed engines, invalid labels, duplicate/forward/cyclic dependencies, malformed lexical path proposals and incomplete contract criterion coverage.
- Added `harness-adapters/src/plan_input.rs`: strict typed JSON decoding, canonical existing policy/contract encoders, exact routes/plan SHA-256, separate operator routes from model proposal, provider-neutral handoff report. No session transfer or auth profile labels in output. A valid local plan is neither effective policy, authority nor acceptance.
- Reused `EngineSelection::validate` in existing `ExecutionRequest::validate` without expanding authority. Added `planning-context` and `check-plan` in the CLI; bounded reads from trusted local regular files. No database or model call, no durable task mutation. Existing live adapter remains disabled.
- Added three example JSON files and [operator workflow](ROLE_ORCHESTRATION.md), plus 13 adapter Rust tests and one CLI integration test. These test source files are present but have **not been executed**.

## Actual verification

Complete CI on source `031c45c9a82fa902baedb4211afd7c3e398813c72fd237d7fbf36829fbb2e6d7`: 23/37 gates passed, 14 unavailable, zero failed. 362 Python/SQLite unittest cases passed. The 14 newly added Rust tests are not included. CI receipt `.audit/role-orchestration/current-ci/results.json`; all 37 log lengths and hashes independently checked. Source before/after matched. Independent Python calculation of the example input digests matched the plan, with role IDs and dependency order consistent; this is not a Rust parser or runtime test. All eight migrations, Cargo manifests/lock, toolchain pin, CI guard scripts and rubric preserved. No remote CI or independent authorized approval.

Rust/Cargo/rustup 1.100.0, bwrap and Codex unavailable; official distribution hostname resolution failed. No old binary or substitute compiler used. No benchmark measurement or native fault rerun. Local read-only paths assume operator-controlled files; lexical checks are not containment, and concurrent adversarial filesystem changes are not supported. Engine allowlist is project-wide, not per-role runtime authority. Task and plan revisions in the proposal have not been persisted. Hashes alone are not provenance. The commands do not prove reviewer independence, satisfied dependencies, current policy registration or successful live execution.

## Next acceptance steps

1. Compile this exact candidate using pinned Rust, run fmt, Clippy, all tests including the 14 new cases and the four ADR 054 tests; fix failures before further feature expansion.
2. Run 32 native faults, controller, backup/restore, restricted isolation and comparator benchmark. Keep all existing acceptance thresholds and unresolved debt AD-01–06.
3. Implement trusted effective role resolution and durable plan revision storage; reserve budget for each role before dispatch; use existing claims and state machine. Bind candidate and evidence to handoff after actual execution. Complete one restricted live coding engine first.
4. Implement independent evaluator + deterministic verifier + bounded repair and patch delivery. Only then add Gemini interaction support and measure cost/success tradeoffs. No live engine bypass, auto retry on unknown effect, push or deploy.

Release checklist remains 0/16 fully accepted, 6 partial, 10 blocked. This candidate has no production approval.
