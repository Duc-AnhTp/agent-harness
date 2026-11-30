# Rust Agent Harness — Foundation Refactor Next

**v0.2.1 candidate · Round 1 / Phase 4 BLOCKED**

## 1. Baseline and scope

- Exact input `rust-agent-harness-foundation-recovery-candidate.zip`, SHA-256 `f75cf4ae0596ca241debc52c25f4037e949e39bf0999c4423d8770d96a5fef27`; verified all 8,957 regular file entries by size and SHA-256. Source before `048f932ecb5f76be927d737880e0d9f744e37aeb42208cd7f70f61c7fe436195`, source after `6de2fe0e500153574b698e51fee0b26efae2e7404f17361a84f0018bb29e9c21`.
- Five crates, all 109 protected Rust/Cargo/migration/rubric/plan files unchanged. Embedded guardian unchanged. No new dependency, migration, feature or scoring threshold. This turn refactors CI tooling and corrects actual process/status bugs; it is not a compiled Rust or full-codebase independent audit.
- Rust/Cargo absent (`rustc`, `cargo`, `rustup` not found; no cached binaries found); distribution manifest unavailable in this environment. No substitute compiler/pin change. The previous compiled regression failure remains not remeasured.

## 2. Findings and implementation

| ID | Evidence and root cause | Actual change | Principles |
|---|---|---|---|
| FN-01 | `scripts/ci.py::run_gate`: direct-child subprocess timeout left ordinary descendant running; probe returned 124 then descendant wrote `late`. | `run_command`: POSIX new process session/group, kill only still-owned unreaped group on timeout/interruption, reap direct child, close output pipe without another unbounded communicate. Preserve 124 and partial output; report unconfirmed cleanup. | SRP, SoC, Fail Fast, POLA |
| FN-02 | In isolated Python parent with SIGCHLD ignored, worker exit 7 was observed as CI exit 0. | Normalize SIGCHLD in CLI; fail closed for library calls with non-default SIGCHLD before spawn; normal worker exit 7 stays 7. | Fail Fast, POLA, ownership |
| FN-03 | Gate planning embedded in main receipt/execution path and duplicated Linux guardian selection. | `plan_gates(args, output, root, environment, platform_name)` separates plan from execution, returns concrete commands/binary/env without writing output or mutating input env; reuse one Linux guardian append. No new module/framework. | KISS, SoC, SRP |
| FN-04 | Toolchain pin parsed after creating receipt directory. | Validate pin before output creation; invalid pin exits 2 with no receipt dir. | Fail Fast, POLA |
| FN-05 | Group ownership introduces interruption responsibility. | CLI SIGTERM handler unwinds active owned gate; failure to kill group retains partial timeout evidence and tries direct-child cleanup. | SRP, correctness |

ADR 048 and engineering principles document the trade-offs. POSIX process group cleanup is for ordinary descendants of trusted CI commands. Not a sandbox, not containment of detached groups, not a guarantee after SIGKILL/host death or during startup races. Windows keeps direct-child semantics. POSIX runtime tested on Linux only; macOS/Windows gate-plan variants simulated. No proof of the cause of historical foreground CI interruptions. The initial short timeout probe was inconclusive (interpreter startup before ready output); it is preserved separately. The corrected baseline probe used `/usr/bin/python3` and demonstrated late effect. No test uses an unrelated PID as a kill target.

## 3. Actual verification

Command: `/usr/bin/python3 -u scripts/ci.py --output-dir .audit/foundation-refactor-next/final-ci-reviewed --with-supply-chain --with-native-fixtures --offline`.

- Final receipt `.audit/foundation-refactor-next/final-ci-reviewed/results.json`: complete true, running gate null, 23 passed, 12 unavailable, 0 failed, exit 1 because all requested gates did not pass. All 35 per-gate log hashes and lengths verified. CI and independent oracle source fingerprints agree; before/after equal.
- 321 Python/SQLite unittest cases in final successful gates, including 25 CI evidence tests (+8 from input), 11 guardian tests, 41 architecture boundary, 31 rubric, 16 benchmark oracle tests. No duplicate standalone tests counted. Earlier complete run before SIGCHLD guard (320 tests) retained, not used to certify final source. The comparison `probes/plan-equivalence.json` checks 192 simulated configurations (three platform labels, eight modes, offline toggle, target dir toggle, Codex option toggle), exact ordered names/argv/binary/env equivalence against input plan; it is not 192 actual CI runs. `probes/timeout-descendant-before-retry.json` and `timeout-descendant-after.json` show baseline/new 124 with respectively late effect true/false; `ci-sigchld-before.json` shows old false 0 and final regression asserts fail-closed before spawn plus correct 7 with default signal.
- 12 unavailable: build, format, clippy, tests, contract, engines, third_party_notices, native_fixture_capability, native_oracle_negative, native_fault_matrix, native_controller_conformance, supply_chain. No compiled or remote CI, no live/restricted conformance, no native benchmark. No claim of production readiness. All old receipts and migration bytes retained.

## 4. Architecture rubric

Unchanged 33 indicators, 11 principles, 5 hard caps. Fresh source-bound assessment and computed score in `.audit/foundation-refactor-next/architecture-review.json` and `architecture-score.json`. Effective 10 pass, 6 partial, 17 unverified. Interval [4.1364, 9.0455], score null, adjudication blocked. This is a possible scoring interval, not statistical confidence or a certified score. Existing debts AD-01–06 remain open. No promotion without compiled/behavioral evidence. This is author cross-review, not authorized independent sign-off. Current mandatory blockers: compiled_benchmark_not_passed, unverified_indicators, mandatory_gates_not_passed, score_threshold_not_met.

## 5. Stop condition and next work

Do not add more uncompiled Rust changes. Restore pinned Rust/Cargo 1.100.0 on an authorized build host, run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, `cargo build --release --workspace --locked`. Run full native fixture/controller/fault gates, then fixed comparator benchmark (each critical regression <=3%) and resolve AD-01–06 based on verified behavior. Complete independent review and protected merge. No Round2 or production release. Rollback via exact input ZIP or source patch; preserve current and historical evidence. No Git remote changes performed.
