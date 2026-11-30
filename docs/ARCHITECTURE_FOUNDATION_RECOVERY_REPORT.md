# Rust Agent Harness — Architecture Foundation Recovery

**Date:** 28/11/2026 (Asia/Bangkok) · v0.2.1 candidate · Round 1 / Phase 4 **BLOCKED**

## 1. Input continuity and scope

- Exact archived input: `rust-agent-harness-architecture-continuation-candidate.zip`, SHA-256 `4be7ddd99ada983498476ce9a8aef86509b7dc279ea3e23a099de62c912d3a83`. All 8,845 manifest records checked by length and SHA-256. The previous interrupted turn did not provide a completed ZIP/patch; recovered its described fixes by reproducing defects on this verified archived baseline, not by claiming access to unavailable interim source.
- Source before `9ed45920904c50e11a03f7bb22e65b5ad7fc5c140b15fc9770116881b23cf5f7`. Source after `048f932ecb5f76be927d737880e0d9f744e37aeb42208cd7f70f61c7fe436195`. CI and independent Python oracle source-binding implementation agree on final hash. All 109 protected files (Rust sources/tests, Cargo manifests/lock/pin, migrations, rubric and native plan as listed in preservation receipt) unchanged. No new dependency, crate or migration.
- This is a targeted architecture/correctness repair, not a fresh exhaustive independent audit or authorized third-party approval. Runtime change is the trusted Python guardian embedded via Rust; compiled integration must be revalidated.

## 2. Findings and corrections

| ID | Principle / priority | Root cause and change | Test evidence / limit |
|---|---|---|---|
| AF-01 | Fail Fast, POLA / P1 | `crates/harness-adapters/src/native_process/guardian.py::main`: inherited SIGCHLD ignore allows kernel to discard worker status. Set SIGCHLD default before spawn. | `test_inherited_sigchld_ignore_preserves_worker_error`: input exits 7, old guardian returns 0, new returns 7. Injection reproduces the signal disposition; real subprocess. |
| AF-02 | SRP, SoC, POLA / P1 | Guardian previously scanned group live members but did not reap worker's orphaned descendants. Require Linux PR_SET_CHILD_SUBREAPER, reap with waitpid(-1,WNOHANG) only after Popen has reaped direct worker; require no outstanding children and no live group members before clean exit. | `test_guardian_reaps_orphan_after_worker_exit` failed on baseline, passes on new source; 11/11 tests. Subreaper refusal is injected via a failing wrapper, not an actual host-denial observation. Forced SIGKILL of guardian can still orphan descendants; process group is not a security boundary. |
| AF-03 | Fail Fast, evidence integrity / P1 | `scripts/ci.py::pinned_toolchain/toolchain_failure/run_gate` and `scripts/check_architecture_rubric.py::collect_gates`: old receipts could claim Rust gates passed with wrong version. Read exact release from source-bound rust-toolchain.toml; missing tools unavailable, wrong release fail before Rust-dependent commands. Scorer checks both versions and channel for any passed Rust-dependent gate. | Synthetic receipt with wrong release passed old validation, rejected now; tests for missing, incorrect, nightly release and Cargo mismatch. Version metadata is consistency evidence, not signed build provenance. |
| AF-04 | POLA, evidence integrity / P1 | `scripts/ci.py::run_gate` discarded TimeoutExpired.output. Keep captured bytes decoded with replacement, preserve timeout failure 124, record active gate before invocation; scorer rejects complete receipt with active gate. | Old mocked timeout loses partial line, new keeps line; test incomplete/active receipt. Does not prove termination of arbitrary command descendants or diagnose earlier CI interruptions. |
| AF-05 | CQS, POLA / P2 | `docs/ENGINEERING_PRINCIPLES.md` still described old Status/Inspect migration behavior after ADR 042/043. Align rule with existing read-only code and explicit migration, retain integration-test requirement. | Direct source/doc comparison; no new database behavior, no CQS pass claimed without Rust. |

ADR 047 documents decisions and rollback. The subreaper capability is required before guardian spawn; host refusal prevents worker execution. Rust capability probe and actual controller integration are not revalidated on this source. No attempt to bypass isolation or run live inference.

## 3. Verification (actual receipts)

Final command: `python -u scripts/ci.py --output-dir .audit/foundation-recovery/final-ci-diagnostic --with-supply-chain --with-native-fixtures --offline` under an outer 100-second diagnostic timeout, console file retained. The runner completed and wrote `complete=true`, `running_gate=null`, `all_requested_gates_passed=false`. 23 PASS, 12 unavailable, 0 failed in the completed run. All 35 per-gate log sizes and hashes validated. Source before/after equal. No supply-chain refresh or pass asserted.

- 313 unittest cases passed across the completed run (sum of actual `Ran ... tests` counts). Do not add duplicate standalone tests. Guardian 11, CI evidence 17, rubric 31, boundary 41, benchmark oracle 16; all PASS.
- Baseline foreground CI `.audit/foundation-recovery/baseline/results.json` incomplete. Post-edit foreground CI `.audit/foundation-recovery/final-ci/results.json` incomplete with active gate `native_guardian_component`. They are retained as interrupted, not pass or included in the final counts. Standalone guardian baseline 6/6; new guardian direct and subprocess-pipe 11/11. A monitored final invocation completes. The precise root cause of foreground interruptions is not established; no claim of fixing that environment issue.
- `probes/guardian-before.txt`, `timeout-before.txt`, `toolchain-before.txt` show intended regression failures. `timeout-test-name-error.txt` records a corrected test invocation typo; not evidence of the defect. `guardian-after.txt`, `ci-after.txt`, `rubric-after.txt`, `guardian-pipe.txt` hold observed component results. Old historical test receipts preserved.
- 12 unavailable gates: build, format, clippy, tests, contract, engines, third_party_notices, native_fixture_capability, native_oracle_negative, native_fault_matrix, native_controller_conformance, supply_chain. The runtime host does not have rustc or Cargo; no compiled tests, native binary fault matrix/controller, compiled benchmark or supply-chain pass. Live/restricted release gates were not requested. No remote CI, Git push, merge or deploy.

## 4. Architecture score and remaining blockers

Use unchanged rubric v1. Fresh source-bound assessment carries unchanged static findings with current source/byte checks and current CI logs; targeted review of changed code. 10 pass / 6 partial / 17 unverified, score null, range `4.1364–9.0455/10`, adjudication blocked. This is a possible score interval, not statistical confidence or final architecture score. No debt closed, no point promoted. AD-01 through AD-06 remain open; KISS/YAGNI/SRP ceilings remain 8/10 until debt closed. No hard cap confirmed active in this review scope; not proof no other violation exists.

Blockers: compiled_benchmark_not_passed, unverified_indicators, mandatory_gates_not_passed, score_threshold_not_met. Historical compiled synthetic regression still exceeds 3%; not remeasured. All prior 23 work-item statuses/criteria preserved. No Round 2 or production acceptance.

## 5. Next checkpoint (do not accumulate further uncompiled Rust changes)

1. Restore Rust/Cargo 1.100.0 and pinned tooling on an authorized build host. `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets --locked -- -D warnings`; `cargo test --workspace --locked`; `cargo build --release --workspace --locked`. Repair compile/regression errors on current source before more runtime refactor.
2. Linux: run `python scripts/ci.py --output-dir .audit/next-verified-native --with-native-fixtures --with-supply-chain`. Rerun independent IR probes, 32 native fault cases, native oracle and five named controller cases. Check guardian subreaper behavior via actual Rust launch; assess capability probe consistency on denial. Diagnose interruptions without deleting failed receipts.
3. Run fixed paired benchmark on verified comparator/candidate. Retain all samples, enforce each critical metric <=3%. Profile before optimization. No live or full production claim from synthetic fixture.
4. Complete AD-01–AD-06 by behavior/invariant evidence, then independent authorized review and repository protection. Score per principle >=8.5, overall >=9.0, all mandatory gates and no hard caps/violations/unverified. Never change the rubric to meet these thresholds.

Rollback uses the exact input ZIP or reverse source patch, never migration rewriting. All historical data remains in the packaged candidate; archive restores regular bytes, with original symlink/hardlink relationships retained as metadata rather than automatically recreated.
