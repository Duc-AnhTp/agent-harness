# Rust Agent Harness — Runtime Integration Candidate (ADR 053)

**Verdict:** candidate only. Production, Architecture Foundation, live engine and all 16 release criteria remain unaccepted. This round executes real Linux/Python/Git/SQLite component integration. It does not execute a newly compiled Rust binary.

## Input and host

- Input: `rust-agent-harness-release-closure-candidate.zip`, SHA-256 `6febea57087b4531e5bd76ada9c61af6d869db43f44c88f9a5f064e774a29ea4`; all 9,400 input manifest records verified.
- Rust/Cargo/rustup, Bubblewrap and Codex are not installed; the official Rust distribution hostname cannot be resolved. The connected GitHub search returned no matching accessible Rust Agent Harness repository. No external publication, deployment, credentials, remote CI or authorized independent reviewer was used. See `.audit/runtime-integration/environment.json`.
- No Rust source files, crate manifests, Cargo.lock, dependencies, eight migrations, native plan, rubric, or thresholds changed. The actual runtime change is the Python guardian embedded via `include_str!` in the Rust adapter; the Rust binary still must be rebuilt.

## Runtime defects and fixes

1. TERM delivered at guardian handler installation was ignored by the old pre-spawn check. The worker wrote an effect and the guardian returned 0. Latch termination before admission; new probe returns 125 and produces no effect.
2. A worker trapping TERM and exiting 0 caused the old guardian to return 0. After the new cancellation latch, the guardian terminates with SIGTERM (-15 in Python subprocess observations), after owned cleanup.
3. An inherited blocked TERM mask reached the old worker. Unblock TERM and CHLD before spawn, after handler installation. Pending TERM prevents launch; new probe confirms TERM is not blocked.
4. Direct TERM to the guardian now reaches its group and respects the original deadline/grace; a TERM-resistant worker does not produce its scheduled late effect. Preserve an actual worker signal termination by restoring its disposition and unblocking that signal before self-delivery.

Baseline and fixed observations: `.audit/runtime-integration/baseline-signal-probes.json`, `fixed-signal-probes.json`; replay probe `signal_probe.py`. The first three defects were reproduced before any change. Regression tests also cover pending TERM, direct TERM escalation, inherited non-TERM signal masks and preservation of existing clean descendant reaping. The cancellation flag protects the observed admission/execution phase. A cancellation racing with `Popen` can still allow a spawn or prior effect; the guardian cannot undo effects. Internal TERM for normal post-exit cleanup is deliberately not classified as cancellation by the guardian. The Rust supervisor remains responsible for authoritative stop cause, including external cancellation during cleanup. No escaped descendant or forced host-death containment guarantee.

## Real component integration

`test_embedded_fixture_pipeline_on_pinned_git_commit`: create a disposable Git repository and commit two known files; dirty the checkout; export the known pinned blobs via `git show`. Extract the exact Builder and Checker source strings from the Rust adapters and verify the Checker's digest against the independent oracle's pinned digest. Run each in a separate guardian with explicit stdin, argv and cwd. Test harness creates the candidate copy and expected manifest; the independent snapshot verifier checks actual bytes and exact effect count. Four scenarios exercise accepted value, incorrect value, missing value and malformed `DONE` checker output. Mutating accepted bytes after the check invalidates that manifest. The original dirty checkout and HEAD are unchanged. This is not execution of the Rust Git collector, actual application acceptance/repair, policy isolation, live model or provider usage.

`test_controller_death_preserves_durable_claim_and_blocks_retry`: prepare actual v8 SQLite tables/triggers with the existing SQL fixture, commit a claim before a real guardian/worker starts, abruptly exit the test controller while writing a running observation (committed and uncommitted). The worker effect count remains one and no delayed effect occurs; committed observation survives, uncommitted observation rolls back. The held reservation, original claim, revision and missing exit/effect/usage proof survive reopening; real schema guards reject failure, release/unknown settlement and revision advance. `integrity_check` and `foreign_key_check` pass. This tests a real crash boundary across SQLite and the embedded guardian, not the Rust controller, adapter transaction implementation or reconciliation command. It does not prove exactly-once execution. The test helper is a scoped reuse of the existing migration fixture, not production code.

## Reproduce

```sh
python3 scripts/test_native_guardian.py
python3 scripts/test_native_lifecycle_guards.py
python3 scripts/ci.py --output-dir .audit/host-runtime-integration-first --with-native --with-supply-chain
```

On a host with the pinned toolchain, follow `docs/RELEASE_CLOSURE_RUNBOOK.md` for build, native fault matrix, controller, backups, comparator and independent approval. Do not use an existing binary or historical native receipts to satisfy current-source gates. Live Codex remains fail-closed: restricted isolation, authenticated transport, network egress, terminal accounting, actual workflow acceptance, repair and delivery are still unfinished/unverified. No broad feature expansion before a compiled baseline.

## Final verification

Source fingerprint `cf598c8c61cefeead4bedb95c427c8678b39394d14430da00e8afcf1b65ab008` before and after the completed CI. Receipt `.audit/runtime-integration/final-ci-retry/results.json`: 37 requested, 23 passed, 14 unavailable, 0 failed; 362/362 Python/SQLite/component tests including 19 guardian/integration tests. Two interrupted foreground receipts (`baseline-ci`, `final-ci`) remain incomplete at correctness_v2 and are retained, not counted. Every gate log hash/length was verified. All 110 protected Rust/manifest/migration/plan/rubric files are byte-identical to input.

Rubric v1: 10 PASS, 6 PARTIAL, 17 UNVERIFIED, interval [4.1364, 9.0455], score null, BLOCKED. AD-01–06 remain open. Review is author-scoped, not authorized independent review. Release criteria 0/16 fully accepted, 6 partial, 10 blocked. No new measured benchmark, Rust fault matrix, controller conformance, restricted isolation, live inference or production approval. See current acceptance JSON and score receipt.
