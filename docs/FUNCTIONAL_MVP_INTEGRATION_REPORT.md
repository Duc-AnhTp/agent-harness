# Rust Agent Harness — Functional MVP integration checkpoint (ADR 054)

**Verdict: BLOCKED / uncompiled targeted repair candidate.** No live engine, native Rust integration, architecture or production acceptance is claimed. This slice addresses a real failure mechanism in the read-only probe path shared by Git export and Codex version/help inspection; no live credentials or remote mutations were performed.

## Input and environment

- Exact Runtime Integration input SHA-256 `aa02bc54cad3ea32b614a7908ec15f8f6a7ea3c20599c1e196b5c9a95bdf5fcf`; 9,491 regular-file manifest records verified.
- Rust/Cargo/rustup, Bubblewrap and Codex remain absent. Official Rust distribution manifest/DNS access failed; no substitute compiler or old binary was used. Prior connected repository search found no matching project. This round did not publish the archive, push, merge, deploy or execute remote CI.
- The source change is confined to `crates/harness-adapters/src/bounded_command.rs` and its inline tests; no new crate, dependency, migration, port, rubric, native work item or engine permission. ADR 054 documents the narrow exception to the architecture freeze: a concrete failure, with compiled validation still mandatory.

## Failure mechanism and proposed repair

The old `capture` waited for the leader using `try_wait` and then joined blocking reader threads without a deadline. If a descendant inherited an output pipe, a completed leader could leave the probe hung and allow a late effect. The read-only Git and Codex probe callers share this helper.

The test-owned Linux OS experiment `.audit/functional-mvp/probe_pipe_deadline.py` reproduces the mechanism, not execution of the old Rust implementation. With a 750 ms budget, the leader exited after 31.83 ms; waiting for inherited pipes delayed completion to 2022.14 ms and a late marker was created. In the comparison, waitid with WNOWAIT retained the leader identity, group termination was attempted at the deadline, completion was 750.89 ms and the late marker was absent. Both finite descendant paths were reaped by the experiment's subreaper. An initial exploratory run with 250 ms startup budget timed out before leader wait completed and is not counted. No timing comparison is a product benchmark.

The candidate replaces unconditional joins with one-slot reader result channels and uses the same absolute deadline for output and leader completion. Linux read ends are made nonblocking with existing rustix APIs. The normal path reaps only after both streams are collected. The failure path checks waitable ownership with waitid/WNOWAIT before attempting group termination, then bounded leader reaping; an unconfirmed cleanup is an error. Ordinary output is retained byte-for-byte; excess output fails rather than growing indefinitely. No new policy authority is granted. Linux same-group cleanup is not a sandbox or a guarantee of escaped-descendant containment or grandchild reaping. Non-Linux blocking readers can remain until their writers close; the caller no longer joins them, but process-tree cleanup and thread reclamation there remain unverified. Exclusive child ownership/no external reaper is required; no hard real-time bound is asserted for spawn, scheduling or OS stalls.

## Added Rust regression cases (not executed)

1. `probe_preserves_bytes_and_nonzero_exit` — exact stdout and nonzero status.
2. `probe_rejects_overflow_on_both_streams` — stdout and stderr caps.
3. `probe_deadline_includes_pipes_retained_after_leader_exit` — leader exits and descendant retains pipe; error and no late marker required.
4. `probe_deadline_also_bounds_leader_with_closed_pipes` — leader closes streams but keeps running; timeout and no late marker required.

Run on a compiler-equipped Linux host with the exact pinned toolchain:

```sh
cargo fmt --all -- --check
cargo test -p harness-adapters --lib bounded_command::tests --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
python3 scripts/ci.py --output-dir .audit/host-functional-mvp-first --with-native --with-supply-chain
```

If formatting/compilation/regression fails, repair on the same source and repeat all gates. Do not reduce the fault matrix, output/timeout checks, dependency pin or scoring thresholds. Complete the 32 real native faults, controller, backup/restore, restricted isolation, paired <=3% benchmark and independent review before closing architecture. Only then implement and verify authenticated live engine transport, restricted egress, terminal accounting, actual task acceptance, repair and delivery. See `docs/RELEASE_CLOSURE_RUNBOOK.md`. The live launch path is deliberately still disabled.

## Current verification

Full receipt `.audit/functional-mvp/final-ci-retry/results.json`: 23 passed / 14 unavailable / 0 failed, 362 component unit tests including the existing 19 guardian/integration cases. All gate log hashes/lengths verified; source before and after matches `0a8b297b7db36c4cdfea6fdc8220fb21301d68a53df6c7c2784f68ec19fbc6df`. First CI receipt interrupted at audit_runtime_v3 and retained as incomplete. The 4 new Rust tests are not included in the 362. No current Rust/native/fault/controller/benchmark/live execution evidence. Architecture score remains null (interval 4.1364–9.0455, 10 pass, 6 partial, 17 unverified); assessment is conservative author review, not authorized independent review. AD-01–06 remain open. Release criteria remain 0 fully accepted / 6 partial / 10 blocked. This is a provisional source repair, not a regression-verified executable or a Functional MVP release.
