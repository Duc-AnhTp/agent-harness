# Refactor loop state — Rust Agent Harness

## Current batch candidate — H01/H03 (2026-12-01)

Input head `cbd90e2d3cf50baa9499003069e91350bb96a7d4`, prior CI `46495018753` failed format. Changes: connection formatting + non-lock retry regression, exact approval replay reuses `load_approved_head`, four registry regression cases (owner integrity, exact/conflicting concurrent approvals, legacy admission race). Reuse existing transaction and validation; no authority expansion, schema/CI/rubric change, new dependency or public abstraction. Local Rust compiler unavailable; authored tests are UNVERIFIED. Fresh remote CI and independent review required; no score promotion, no H04/H05 or production acceptance. Preserve previous checkpoints below; see `IMPLEMENTATION_STATUS.md` for evidence. Rollback: revert the batch commit, not database history.

**Current checkpoint: architecture foundation refactor candidate; Round 1 / Phase 4 remains BLOCKED.** See `docs/ARCHITECTURE_REFACTOR_REPORT.md` and `.audit/architecture-refactor/final-ci/results.json`. No new feature, Rust/native/benchmark acceptance, Round 2 or production transition.

**Historical checkpoint: Native E2E implementation candidate / Round1 remains open. Controlled Linux fixture now has durable ownership, real processes, snapshot/checker, journal/accounting and independent oracle. Full-system acceptance remains BLOCKED; no Round2 or production release.** Current evidence is summarized in `docs/NATIVE_E2E_IMPLEMENTATION_REPORT.md`; all sections below before the native implementation checkpoint are retained history of older source.

- Loop: 1; input S1.1 0.2.1 Candidate. Original archive SHA-256: `9200ed39efd28ff1516c95ca6b993db8df241ec4927533ae7f6ea964758ca95d`.
- Source manifest: 123/123 verified. Baseline retained in original zip; work is on a separate extraction.
- Roles are sequential review perspectives, not independent external reviewers. No third-party approval implied.
- Exit criteria: the user rubric (13 separate criteria, zero hard caps, all mechanical gates, <=3% performance regression on critical metrics). Scores are conservative assessment ceilings/provisional, not measurements. Missing evidence cannot remove a cap.

## Phase 0 — Baseline (executed)

`python scripts/ci.py --output-dir .audit/baseline/ci --with-supply-chain`: five passed, seven unavailable (cargo absent); 25 v1 SQL + 24 v2 SQL + 22 architecture tests passed. `rustc` and `cargo` missing; search of /usr,/opt,/home,/root found no toolchain; curl to static.rust-lang.org failed DNS. No GitHub repository/commit or remote CI run provided. No permission to publish repo inferred.

Actual baseline measurements: `.audit/baseline/benchmark_sql.json` from `python scripts/benchmark_sql_path.py --operations 80 --trials 5 --output .audit/baseline/benchmark_sql.json`. This is a partial persistence benchmark via actual query constants and SQLite WAL/FULL with synthetic fixtures, not an end-to-end Rust benchmark. One worker 360.375 ops/s, p50 2.434 ms, p95 4.204 ms, p99 7.467 ms. Four workers 200.748 ops/s, p50 2.704 ms, p95 8.701 ms, p99 337.023 ms. Python allocation peak 31842 bytes (separate traced run); process peak RSS 112345088 bytes. No Rust allocator data; no full-path performance baseline locked. `baseline/independent_probes.txt` contains independently rerun SQL probes.

Dependency edges (manifest): CLI -> protocol, adapters, application, domain; adapters -> application, domain; application -> domain; protocol and domain have no internal dependencies. No cycles detected by manifest guard. Critical paths: registration/authorization, reserve/claim/dispatch, decoder/terminal, freeze/verification, usage/settlement, crash/reopen/reconcile. Native process runtime, live engine, daemon and production observability absent.

## Phase 1 — Adversarial audit (baseline, before changes)

| Criterion | Target | Baseline provisional | Hard cap status / root cause and evidence |
|---|---:|---:|---|
| Architecture | 9.0 | 8.0 | No circular dependency detected; native/runtime edge not implemented, application run_once is synthetic, writes.rs mixes transaction responsibilities. Cannot certify 9.0. |
| SOLID | 9.0 | 7.5 | cap <=7.5: sqlite/writes.rs (~815 lines) registration, execution, verification, accounting/recovery in one file; StateStore fat interface. Need concrete feature decomposition, not wrapper proliferation. |
| Source organization | 8.5 | 8.0 | No junk module established; writes.rs size and broad surface, public trusted constructors. Dead-code checks unavailable. |
| Domain model | 8.5 | 7.5 | cap <=7.5 provisional: persistence.rs leases from_store publicly constructible (DB checks mitigate), no explicit reconciliation aggregate; execution authority cannot be represented fully. |
| Ownership/fencing | 8.5 | 7.0 | <=7.0 conservative ceiling until verification claim and runtime enforcement: persistence.rs VerificationLease Clone, run_executor.rs collect uses reloadable lease without claim. SQL stale writer and single-builder tests pass. |
| Persistence | 8.5 | 7.0 | durability of Rust commit/reopen not rerun; SQL probes: unknown owner/QA reservation cannot resolve; ledger can accept inconsistent total/delta directly. Torn/corrupt DB behavior and native recovery unverified. |
| Acceptance/verification | 8.5 | 7.0 | cap <=7.0: no real repository/checker end-to-end; baseline probe allows rejection with 0 evidence; migration v1/v2 triggers. |
| Authorization | 8.5 | 7.0 | cap <=7.0: run_executor.rs:48 create_run before authorization; writes.rs:8-119 create_run lacks principal; unauthorized demo leaves run. |
| Recovery | 8.5 | 4.5 | cap <=7.0: prior Rust crash tests not rerun; baseline SQL probe proves unknown outcome cannot resolve. Native process cleanup absent. |
| Engine protocol | 8.5 | 6.0 | offline only; codex.rs:16-43 error overwritten by turn.completed; native framing/backpressure not verified. Cap removal not established. |
| Native runtime | 8.5 | 2.0 | no process supervisor/OS sandbox/runtime leak test. <=7.0 conservative ceiling pending runtime evidence; not a claim of observed leak. |
| Production readiness | 8.5 | 2.5 | no operational daemon, readiness/metrics, live CI or native integration; <=7.5 ceiling, unverified gates. |
| Benchmark | 8.5 | 3.0 | cap <=7.0: full Rust path cannot run; only partial SQLite metrics; no Rust memory or load baseline. |

## Phase 2 — Surgical plan (before changes)

1. Keep original crate graph and public DTO; no new crates/dependencies. Scope: V-02 intake authority, V-03 decoder failure stickiness, V-04 rejection evidence. Do not attempt broad async/runtime refactoring without compiler.
2. Intake: authenticate/authorize before create; SQLite transaction rechecks owner before any contract/task/run mutation. Risk: denied CLI formerly returns Ready run; intentionally replace that with error envelope and test zero persisted business state.
3. Codex: prevent success after error; close active turn on error and reject contradictory completion. Risk: provider recoverable error semantics not proven; offline decoder stays disabled and conservative; test real fixture semantics when live capture exists.
4. Evidence: immutable migrations 0001/0002, add 0003 guard for new rejected decisions, requiring complete completed observations, mismatching failed evidence, coverage and correct verification scope. Historical records retained and not retroactively certified. Risk: Rust canonical serialization must align; positive and negative SQLite tests plus native Rust regression later.
5. Add repeatable SQLite fault/contended claim tests; do not treat them as native Rust tests. Measure identical SQL subpath pre/post, report variance; no optimization claims from noisy timings. Do not weaken existing tests or checks.
6. Mechanical gate cannot complete without pinned Rust. Stop as BLOCKED (environment exception), never declare completed or start an unbounded self-certification loop. Resume phase 4 and auditor recheck on a real toolchain; new code changes remain unverified Rust candidate.

## Pha 3 — Thay đổi đã thực hiện

- V-02: `StateStore::create_run` nhận `&AuthenticatedPrincipal`; transaction SQLite kiểm owner hiện hành trước mutation hợp đồng/task/run. `RunExecutor::run_once` authorize trước registration; lỗi bị từ chối trả error thay vì RunView giả Ready. Sửa các caller và thêm hai integration tests kiểm mọi bảng nghiệp vụ không đổi, cộng CLI negative test. `AuthenticatedPrincipal::local_owner` vẫn chỉ dành cho trusted composition root; chưa có transport authentication. Chưa xác nhận Rust compile.
- V-03: `engine_protocol/codex.rs` đóng turn và giữ Failed khi nhận error, chặn `turn.completed` sau terminal; thêm `codex_error_cannot_be_overwritten_by_success`. Semantics của error có thể phục hồi cần live fixtures trước khi bật adapter; đây là offline fail-closed fix, chưa chạy Rust.
- V-04: giữ nguyên SHA của `0001_foundation.sql` và `0002_correctness.sql`, nối `0003_rejection_guard.sql` vào migration list. New rejection phải có complete verified observations, ít nhất một mismatch thật, coverage đầy đủ, kiểu dữ liệu canonical hợp lệ, không duplicate JSON keys. Reject rỗng, skipped, checker error, thiếu criterion/coverage hoặc giả label failed đều bị chặn. Migration giữ lịch sử, không retro-certify v1/v2. Cần audit DB lịch sử trước khi cho chạy lại repair từ quyết định cũ.
- Thêm `scripts/test_audit_runtime.py`: 16 test, gồm 13 rejection/migration/negative cases và 3 crash/contended-dispatch cases. Dùng actual query constants, file DB thật, WAL/FULL. 3 lần abrupt exit trước commit rollback; 3 lần reopen sau commit giữ reservation/claim, duplicate claim bị từ chối; 2 concurrent claimers chỉ một commit. Không phải native supervisor tests hay Rust integration tests.
- Thêm `scripts/benchmark_sql_path.py` và `scripts/benchmark_cli_path.py`. CLI benchmark yêu cầu compiled binary, chạy demo(pass) và reopen status bằng process riêng, không bỏ qua Rust auth/store; vẫn synthetic stage, không phải live-engine benchmark. Chưa chạy được CLI benchmark vì không có binary.
- Bổ sung build gate và audit_runtime_v3 gate vào scripts/ci.py. Receipt ghi local commit và dirty-before-run. Không có dependency/crate mới. Không bật adapter live; giữ version 0.2.1 candidate, không tăng release version. Không sửa schema lịch sử, không xóa/hạ assertion cũ. Denied demo thay đổi có chủ đích: không còn run, test cũ kỳ vọng Ready được thay bằng assertion lỗi và zero mutation.
- Hai lỗi test mới được phát hiện trong lúc xây suite: view charged không có hàng khi chưa reserve (sửa test đọc COALESCE theo production `run_view`, vẫn yêu cầu rollback/0 charge); duplicate coverage đã bị v1 invocation guard chặn sớm (assert rollback observation/evidence và reject decision, không hạ tiêu chí). Sau sửa, 16/16 pass. Không coi lỗi fixture là lỗi production.

## Pha 4 — Kết quả cổng cơ học (executed, BLOCKED)

- Local source commit: `8661fed8c1513e5125b60a9bd99823f9b42a719c` (chỉ trong workspace audit; không push, không có GitHub run). `git_worktree_dirty_before_run=false` trong receipt cuối. Audit report/manifest/log được cập nhật sau lần chạy; source/test changes đã nằm trong commit đó. Gói zip không chứa .git.
- Command: `python scripts/ci.py --output-dir /mnt/data/refactor_loop/round1_final_ci --with-supply-chain` exit 1. Receipt và stdout/stderr trong `round-1/ci/`. 6/14 gate passed, 8 unavailable: build, format, clippy, Rust tests, contract CLI, engine catalog CLI, third-party notices metadata, cargo-deny. Architecture tests 22; SQL v1 25; SQL v2 24; SQL v3/crash/claim 16 => 87/87 executed tests. `git diff --check` passed. `python -m py_compile` on new Python scripts passed.
- Runtime race/leak/sanitizer: NOT RUN, no pinned toolchain/runtime and no configured dedicated detector in baseline. No assertion of absence of races/leaks. Native CI all OS NOT RUN. No live CLI conformance.
- Native CLI benchmark attempt: `python scripts/benchmark_cli_path.py --binary target/release/harness --output .audit/round-1/benchmark_cli.json` exit 2 (compiled release binary not found); see `round-1/benchmark_cli_unavailable.txt`.
- SQL benchmark: same 5 trials x 80 accepted-run transactions per configuration, same query constants, fresh DB and warmup; v3 migration outside timer. See baseline and round-1 JSON. Deltas relative to locked baseline; positive latency means slower. Peak Python memory measured separately, not Rust allocations.

| Metric | Workers | Baseline | Round 1 | Delta | Assessment |
|---|---:|---:|---:|---:|---|
| Throughput (ops/s) | 1 | 360.38 | 354.53 | -1.62% | Partial, within 3% |
| p50 (ms) | 1 | 2.434 | 2.408 | -1.05% | Partial |
| p95 (ms) | 1 | 4.204 | 4.142 | -1.49% | Partial |
| p99 (ms) | 1 | 7.467 | 8.699 | +16.49% | ZERO-REGRESSION NOT PASSED; noisy tail, not proven causal |
| Throughput (ops/s) | 4 | 200.75 | 274.80 | +36.89% | Partial; not a proven optimization |
| p50 (ms) | 4 | 2.704 | 2.561 | -5.28% | Partial |
| p95 (ms) | 4 | 8.701 | 7.888 | -9.35% | Partial |
| p99 (ms) | 4 | 337.023 | 236.921 | -29.70% | Still high contention and variance |
| Python traced peak (bytes) | 1 | 31842 | 31842 | 0% | Separate traced run |
| Process peak RSS (bytes) | all | 112345088 | 112869376 | +0.47% | Includes Python runtime, not Rust |

No full-path Rust benchmark or native memory baseline. Accepted SQL path only; v3 rejection-path performance not measured. Sample variance and machine load not controlled tightly enough to attribute changes to refactor. Do not claim zero regression or upgrade Benchmark score; repeat on pinned hardware with more samples and an actual Rust executable.

## Preliminary auditor recheck (not phase 5 approval)

The dual-hat roles are two sequential passes by the same assistant; independent reviewer/toolchain evidence is not available. New source changes are uncompiled. No criterion is raised based only on a patch or an unavailable test. SQL rejection safety and SQLite crash evidence improved, but full-path acceptance and runtime caps stay. Remaining issues from previous review are real blockers:

- `sqlite/writes.rs` is still ~820 lines and mixes multiple transactional responsibilities; split by actual registration/dispatch/verification/recovery boundaries after the build gate, not by wrapper proliferation.
- `StateStore` remains broad and `run_once` synthetic, not persisted step driver. No full native/edge adapter boundary verification. Public trusted local principal constructor/read/admin paths are not safe external API authentication.
- `VerificationLease` is reloadable; one-time verifier claim missing (`persistence.rs`, `run_executor.rs`). SQL claim race tests only cover Builder. No process containment/teardown/renew/expiry enforcement.
- `outcome_unknown` remains intentionally fail-closed and unresolvable without reconciliation transition; unknown budget cannot settle after terminal QA. Need immutable reconciliation observation/authority and separate accounting correction. Historical v2 rejected decisions are not recertified by v3.
- Accounting transfer lacks session continuation grant for workspace/version; terminal accounting ACK completeness not proven. SQL total/delta audit remains open.
- Codex offline error guard patched; live protocol limits, version and cancellation remain untested. Other engines not enabled.
- Delivery policy rotation FK mismatch remains M5 blocker; do not enable placeholder executor.
- No production daemon, health, telemetry, resource-leak/race check, real repository/engine/checker E2E or remote CI. No full benchmark.

## Bảng điểm vòng 1 theo rubric (provisional, no mechanical approval)

| Tiêu chí | Mục tiêu | Baseline | Vòng N-1 | Vòng 1 | Hard Cap / evidence còn lại |
|---|---:|---:|---:|---:|---|
| Kiến trúc tổng thể | 9.0 | 8.0 | 8.0 | 8.0 | Không phát hiện cycle; chưa đủ native/edge boundary evidence; manifest checker pass, application run_once synthetic |
| SOLID | 9.0 | 7.5 | 7.5 | 7.5 | Có, <=7.5: sqlite/writes.rs 820 lines, StateStore broad, split pending |
| Tổ chức mã nguồn | 8.5 | 8.0 | 8.0 | 8.0 | Chưa đủ chứng minh dead-code/public API; no confirmed junk-folder cap |
| Domain model | 8.5 | 7.5 | 7.5 | 7.5 | Giữ trần bảo thủ <=7.5: public trusted constructors, no reconciliation domain; DB checks mitigate |
| Ownership và fencing | 8.5 | 7.0 | 7.0 | 7.0 | Giữ <=7.0: verifier claim/OS ownership not enforced; builder SQL claim race pass |
| Persistence correctness | 8.5 | 7.0 | 7.0 | 7.0 | Giữ <=7.0: unknown/settlement unresolved; Rust durability/partial corruption tests absent; SQL crash gates pass |
| Acceptance và verification | 8.5 | 7.0 | 7.0 | 7.0 | Có <=7.0: no real end-to-end; v3 complete-mismatch SQL test passed, not native provenance |
| Authorization enforcement | 8.5 | 7.0 | 7.0 | 7.0 | Có/unverified removal <=7.0: intake patched, two Rust negative tests not run; external entry points absent |
| Recovery thực tế | 8.5 | 4.5 | 4.5 | 4.5 | Giữ <=7.0: actual SQL subprocess faults pass, native crash/reconcile still absent |
| Engine protocol | 8.5 | 6.0 | 6.0 | 6.0 | Giữ ceiling <=7.5 pending live framing and Rust test; terminal fix unverified |
| Native runtime | 8.5 | 2.0 | 2.0 | 2.0 | Giữ ceiling <=7.0 pending runtime/leak/race; no claim observed leak |
| Production readiness | 8.5 | 2.5 | 2.5 | 2.5 | Giữ ceiling <=7.5 pending safe runtime limits, metrics, CI and deployment evidence |
| Benchmark | 8.5 | 3.0 | 3.0 | 3.0 | Có <=7.0: full execution absent; partial p99 +16.49%, no accepted zero-regression |

No prior accepted loop; Vòng N-1 is the baseline. All grades are provisional conservative expert assessments; a retained ceiling due to missing verification is not a claim of observed race, leak or corrupt ACK.

## Quyết định điều khiển

**BLOCKED — Vòng 1/Pha 4. Chưa được chuyển Vòng 2, chưa hoàn tất.** The environment/tool exception in the user instructions is the stopping condition for this execution session. Hard exit criteria not met. 0/13 target scores reached. No accepted baseline for full Rust performance. Do not rerun blind refactors without toolchain.

Resume on Windows/Linux/macOS with pinned Rust and a local C compiler. Use the original zip for the native baseline before further refactor; build original and candidate separately on same machine/profile. Run `cargo build --release --workspace --locked`; `cargo fmt --all -- --check`; `python scripts/ci.py --output-dir .audit/round-1/native-ci --with-supply-chain`. If format fails, format then rerun all gates and record diff. Run `python scripts/benchmark_cli_path.py --binary <absolute-path-to-built-harness> --operations 80 --trials 5 --output .audit/round-1/benchmark_cli.json` on each binary. Extend with real M1 workloads and supported sanitizer/leak/race tooling (no assertion from Rust safety alone). Obtain actual matrix CI receipts by commit on the user's repository; no publish or external writes performed here. Fix any compile/test/benchmark regression before phase 5. Continue with explicit reconciliation, one-time verifier permit, terminal accounting, native process supervision, real checker and only then production/readiness/benchmark gates.


---

## Round 1 continuation — CURRENT checkpoint (supersedes previous decision)

**BLOCKED — Round 1 / Phase 4. Do not advance to round 2 or certify exit criteria.**

Input Round 1 archive SHA-256 `c8f77bda41d9e6102f74f3c6fb1d428a59a6a78cea406d45c5edb05d462d10f8` (164/164 input manifest entries verified); original S1.1 baseline SHA-256 `9200ed39efd28ff1516c95ca6b993db8df241ec4927533ae7f6ea964758ca95d` unchanged. Source inventory fingerprint `5974a40d432b91efea489878313c9b9819bfcf49c4b45278bddfaa5cb2d1f97a`. This extraction has no Git history; previous local commit is historical, not a claim about current source. No remote CI/repository/push. Builder/Auditor are separate review perspectives of one assistant, not external third-party signoff.

### Auditor/Architect plan and Builder changes within the blocked round

- R1-07: remove `sqlite/writes.rs` (820 lines), move 14 transaction methods without changing their bodies at initial split into feature modules, then apply focused changes. `registration.rs` 154 lines, `dispatch.rs` 266, `verification.rs` 348, `recovery.rs` 133, `accounting.rs` 112, `store.rs` 81 (port wiring). Keep five crates, no new dependency. Risk: Rust visibility/signature errors or behavior drift; existing regressions retained and new tests added; no compiler evidence. `StateStore` remains broad (17 methods), ISP not closed.
- R1-02: forward-only `0004_verification_dispatch.sql`; 0001–0003 byte-identical to input. Durable QA claim has unique ID, current policy/owner/revision/fence/scope/candidate/held-budget checks, immutable history and replay prevention. Require claim before observations/invocations/finalization. QA lease is not authority to execute. `VerificationPermit` is move-only, and receives bound candidate/contract; `VerificationStage::collect` takes permit rather than independently selected inputs. Immediate reserve+claim commits both before returning permit. Queued path retains reserve-only/claim. Abandonment allowed only before claim, under current owner authority, settles zero, records inconclusive and allows later retry subject to original attempt limit. Claim/abandon race serialized; policy rotation after claim blocks final decision under stale policy. Migration refuses unresolved legacy running/unknown QA; no fabricated historical claims. Risk: Rust port incompatibility and runtime lost-ACK behavior; tests run only against actual SQL. Unknown after claim still requires reconciliation. Do not force migration by editing old state.
- R1-06: `WorkflowRun` remembers previously frozen attempt IDs, disallowing reuse after repair even with new candidate ID. Added Rust regression for historical attempt and valid successor. Does not establish full active attempt/step binding; not compiled.
- R1-09: deny automatic usage-session owner transfer to a different attempt in SQL and Rust until verified continuation grant exists; same-owner reopen allowed. Deliberate fail-closed behavior, reduces functionality; terminal usage ACK and unknown accounting settlement still open.
- New Rust source tests (unexecuted) for unclaimed commit, incorrect principal/manifest, duplicate claim across reopen, pre-claim abandon and retry, combined transaction rollback, updated journal expectations. Keep prior tests; test fixtures require claims before observations under v4. No native engine enabled.
- SQL benchmark follow-up: separate durable claim initially reduced 1-worker throughput 15.75% vs original baseline; merge reserve+claim transaction, then one journal event containing both facts (claim and reservation remain individually persisted). Journal error rolls back both facts and revision. Preserve correctness guard; no claim of eliminating all regressions. Earlier and final receipts retained.

### Mechanical gate (actual rerun)

`python scripts/ci.py --output-dir .audit/round-1-resume/ci --with-supply-chain` => exit 1. 7/15 pass, 8 unavailable: build, format, clippy, Rust tests, contract, engine catalog, third-party notices, cargo-deny. All 110 executable tests pass: v1 25, v2 24, v3 16, architecture 22, v4 23. `python -m py_compile scripts/*.py` passed; 0001–0003 byte comparison passed. 23 v4 tests cover real SQLite contention, replay, stale revision, policy changes, migration, claim/abandon, commit/rollback, abrupt subprocess exits and usage owner transfer. Not Rust integration or native process safety proof. No cargo/rustc installed, toolchain search found none; Rust download blocked by DNS. No native CI, race/leak/sanitizer results. Receipt: `.audit/round-1-resume/ci/results.json`.

### Benchmark (actual partial SQL only)

Identical harness, workload and fixture for original S1.1, previous Round 1 and current candidate; actual queries and migrations, WAL/FULL file database. Five interleaved trials of 200 operations per configuration, 1000 pooled latency samples each. Throughput median across trials; separate single-worker Python allocation/RSS run. No Rust allocation/engine/authentication/runtime path measured. Both original baseline and previous candidate are retained and compared.

| Workers | Metric | Original baseline | Previous Round 1 | Current | Delta vs baseline | Delta vs previous | Gate |
|---:|---|---:|---:|---:|---:|---:|---|
| 1 | ops_sec (ops/s) | 358.768 | 358.715 | 345.047 | -3.82% | -3.81% | FAIL |
| 1 | p50_ms (ms) | 2.620 | 2.610 | 2.650 | +1.15% | +1.55% | within threshold |
| 1 | p95_ms (ms) | 4.717 | 4.152 | 4.361 | -7.54% | +5.06% | FAIL |
| 1 | p99_ms (ms) | 7.842 | 6.650 | 6.251 | -20.28% | -5.99% | within threshold |
| 4 | ops_sec (ops/s) | 294.942 | 290.416 | 289.351 | -1.90% | -0.37% | within threshold |
| 4 | p50_ms (ms) | 2.666 | 2.680 | 2.783 | +4.39% | +3.84% | FAIL |
| 4 | p95_ms (ms) | 4.448 | 4.728 | 4.649 | +4.53% | -1.68% | FAIL |
| 4 | p99_ms (ms) | 236.467 | 188.796 | 188.200 | -20.41% | -0.32% | within threshold |
| 1 | python_tracemalloc_peak_bytes | 64187 | 64175 | 64279 | +0.14% | +0.16% | within threshold |
| 1 | peak_rss_bytes | 106184704 | 106184704 | 106446848 | +0.25% | +0.25% | within threshold |

Zero-Regression still FAIL: 1-worker throughput exceeds -3% vs both, p95 exceeds +3% vs previous; 4-worker p50 exceeds +3% vs both, p95 exceeds +3% vs original baseline. Finite sample/noise limits causal inference. Full-path benchmark remains unexecuted, not substituted by SQLite-only result. Raw receipts and summaries under `.audit/round-1-resume/`.

### Adversarial recheck (not Phase 5 approval) and score control

Confirmed SQL improvements do not establish compiled behavior. Use last independent assessment as score ceiling until Rust/runtime evidence; no score inflation. Baseline column refers to initial audit provisional scores; previous column to independent score before this continuation.

| Criterion | Target | Baseline | Previous | Current provisional | Hard cap / remaining evidence |
|---|---:|---:|---:|---:|---|
| Architecture | 9.0 | 8.0 | 8.0 | 8.0 | One-way crate graph unchanged, no cycle observed; missing durable runtime/edge path |
| SOLID | 9.0 | 7.5 | 7.0 | 7.0 | Mixed writes module removed, but broad port and implementation conformance unverified; cap removal not established |
| Source organization | 8.5 | 8.0 | 8.0 | 8.0 | Feature modules improved; Rust lint/visibility/dead-code unknown |
| Domain model | 8.5 | 7.5 | 7.5 | 7.5 | Narrow historical freeze guard added; complete active owner binding and compile test pending |
| Ownership/fencing | 8.5 | 7.0 | 7.0 | 7.0 | QA claim SQL tests pass; native process ownership and Rust permit behavior unverified |
| Persistence | 8.5 | 7.0 | 7.0 | 7.0 | Atomic claim/abandon SQL verified; terminal unknown settlement, corruption/ACK recovery remain |
| Acceptance/verification | 8.5 | 7.0 | 6.5 | 6.5 | Cap <=7.0: no real repository/independent checker E2E |
| Authorization | 8.5 | 7.0 | 6.0 | 6.0 | QA SQL claim guard and transfer denial; no authenticated transport/native enforcement |
| Recovery | 8.5 | 4.5 | 4.5 | 4.5 | Pre-claim abandon and crash tests pass SQL; claimed unknown cannot resolve end-to-end |
| Engine protocol | 8.5 | 6.0 | 6.0 | 6.0 | Rust regression and live framing/capability evidence missing |
| Native runtime | 8.5 | 2.0 | 2.0 | 2.0 | No implemented native process supervisor; no sanitizer/leak gate |
| Production readiness | 8.5 | 2.5 | 2.5 | 2.5 | No operational daemon, native CI, live engine, observability |
| Benchmark | 8.5 | 3.0 | 3.0 | 3.0 | Cap <=7.0: no actual full-path baseline; partial regression exceeds 3% |

### Next exact checkpoint

Obtain pinned Rust 1.100.0 and C toolchain. Run fmt/build/test/clippy and full CI/supply chain on this source; repair compiler and test failures without reducing assertions. Recheck new claim and domain tests, then implement native supervisor and real execution slice with typed reconciliation, independent budget settlement and terminal usage acknowledgement. Do not enable live dispatch before runtime permit enforcement. Benchmark the same compiled paths and resolve observed regressions (do not remove correctness guards to meet speed target). Only after all phase-4 gates pass may phase-5 certification or round-2 transition proceed. Current round remains blocked under user's tool/environment exception. No asynchronous work promised.

---

## Round 1 maintenance continuation — CURRENT checkpoint

**BLOCKED — Round 1 / Phase 4. No Phase 5 approval or Round 2.**

Input archive SHA-256 `1a0ee57a331b105a22494a0ac909a82e00b72ad763974390247f1293ffe18fe0` (193/193 input manifest entries independently verified); immutable original baseline SHA-256 `9200ed39efd28ff1516c95ca6b993db8df241ec4927533ae7f6ea964758ca95d`. Candidate source inventory SHA-256 `1c7a11c7cc66c133f581c31c81bd946819d4ae510a642081a740dd5c1e7e6c19`. No Git history/remote CI was supplied for this extraction. Builder and Auditor are distinct review passes of one assistant, not an independent human audit.

### Reverification and confirmed gaps

- Before edits: `python scripts/ci.py --output-dir .audit/round-1-next/before-ci --with-supply-chain` returned 1, 7/15 gates passed, 110/110 available tests passed. `cargo`/`rustc` absent; cached toolchain search found none; Rust distribution server DNS failed.
- Reproduced v4 terminal QA with unknown usage: charge 30, direct settlement rejected by immutable verification history. Unclaimed Builder with lost ACK lacked a dedicated owner-authorized zero-effect recovery path. Claimed unknown effects are intentionally still unresolved.
- EXPLAIN QUERY PLAN on SQLite 3.46.1 showed a scan of both reservation tables for a one-run budget read. Correlated per-run aggregation with indexes was verified in the new tests.

### Architect/Builder changes

- Forward migration `0005_maintenance.sql` (0001–0004 byte-identical) adds immutable `builder_abandonments`, scoped current owner/revision/fence validation, no-claim/no-usage requirement, guard against claim replay, zero settlement only for unclaimed abandonment. `MaintenanceStore::abandon_unclaimed_builder` records failure, budget, run/step, recovery directive and journal atomically. Existing explicit retry acknowledgement remains mandatory; attempt counter and epoch preserved. No OS termination inferred from an absent claim.
- `MaintenanceStore::settle_synthetic_terminal_usage` is a separate local trusted maintenance boundary; do not expose directly to REST/MCP. Append-only `synthetic_usage_settlements` bind exact run/target, current owner/policy/revision/fence, reason, final tokens and `synthetic_owner_attestation` source. Only terminal claimed synthetic executions on quiescent runs; no claimed unknown/native settlement. Historical execution/decision remains immutable; receipt overrides original charge in the accounting view, not execution state. Observed lower bound and integer aggregate overflow guarded; over-budget actual is recorded, not truncated; subsequent reservations reject. Duplicate or stale receipt commands conflict. Manual attestation is not provider billing evidence and no completeness claim is made.
- New application-owned maintenance port keeps `StateStore` unchanged; one new adapter module. No dependency/crate added. New Rust tests for preclaim recovery and successor epoch, claimed denial, terminal QA settlement/reopen/duplicate denial; not compiled.
- `run_charged_tokens` rewritten to filter each branch by run_id before aggregation. New run_id indexes; use SUM with integer overflow behavior. Empty run now yields zero (old adapter already COALESCEd). Benchmark does not exercise maintenance command itself.
- Adversarial test pass: 25 new SQLite tests, including real claim-vs-abandon contention, rollback on journal failure, current-owner rotation, cross-run/native denial, lower bounds, over-budget block, overflow, historical migration, immutable receipt including REPLACE using current revision, query plan, and reopen. Prior tests retained. SQL probes use production Rust query constants but do not verify Rust binding or OS authority.

### Mechanical gate

`python scripts/ci.py --output-dir .audit/round-1-next/ci --with-supply-chain` returned 1: 8/16 passed; 8 unavailable. Actual available tests 135/135 (25 v1 + 24 v2 + 16 v3 + 23 v4 + 25 v5 + 22 architecture). `python -m py_compile scripts/*.py` passed. Rust build/fmt/clippy/tests, contract CLI, engine catalog, notices and cargo-deny unavailable; no native CI, leak/race/sanitizer result. Exact receipts `.audit/round-1-next/ci/results.json` and `source_binding.json`.

### Benchmark — final migration, same interleaved SQL workload

Five trials of 200 ops per version/configuration, 1000 pooled latency samples. Baseline and previous archives measured anew, not mixed with old receipts. Raw logs and full trials in `.audit/round-1-next/benchmark_{1,4}w.json`; earlier pre-overflow measurements retained separately. Excludes Rust/engine/auth/native/maintenance path; cannot satisfy full-path benchmark gate.

| Workers | Metric | Original | Previous | Candidate | Delta vs original | Delta vs previous | Gate |
|---:|---|---:|---:|---:|---:|---:|---|
| 1 | ops_sec (ops/s) | 275.528 | 331.783 | 333.352 | +20.99% | +0.47% | within threshold |
| 1 | p50_ms (ms) | 3.056 | 2.793 | 2.674 | -12.50% | -4.27% | within threshold |
| 1 | p95_ms (ms) | 6.066 | 5.237 | 5.893 | -2.85% | +12.53% | FAIL |
| 1 | p99_ms (ms) | 9.337 | 8.258 | 9.613 | +2.95% | +16.41% | FAIL |
| 1 | python_tracemalloc_peak_bytes | 64175 | 64279 | 64279 | +0.16% | +0.00% | within threshold |
| 1 | peak_rss_bytes | 106184704 | 106577920 | 106844160 | +0.62% | +0.25% | within threshold |
| 4 | ops_sec (ops/s) | 290.684 | 288.100 | 296.393 | +1.96% | +2.88% | within threshold |
| 4 | p50_ms (ms) | 2.758 | 2.863 | 2.605 | -5.57% | -9.01% | within threshold |
| 4 | p95_ms (ms) | 5.408 | 5.456 | 4.834 | -10.61% | -11.39% | within threshold |
| 4 | p99_ms (ms) | 187.373 | 188.533 | 189.431 | +1.10% | +0.48% | within threshold |

Zero-Regression FAIL: 1-worker p95/p99 vs previous exceed 3%; 4-worker SQL comparison within threshold. Earlier run had different tail/throughput trade-offs; cannot infer causal performance win from unstable shared-host timing. No full native benchmark.

### Adversarial score control (provisional; no Phase 5 approval)

| Criterion | Target | Baseline | Previous | Current | Remaining cap/evidence |
|---|---:|---:|---:|---:|---|
| Architecture | 9.0 | 8.0 | 8.0 | 8.0 | One-way graph unchanged; no operational daemon |
| SOLID | 9.0 | 7.5 | 7.0 | 7.0 | Narrow maintenance port; broad StateStore and Rust/LSP evidence still missing |
| Source organization | 8.5 | 8.0 | 8.0 | 8.0 | Feature boundary preserved; lint/visibility not verified |
| Domain model | 8.5 | 7.5 | 7.5 | 7.5 | Full active-attempt binding and claimed reconciliation absent |
| Ownership/fencing | 8.5 | 7.0 | 7.0 | 7.0 | SQL claim/abandon passes; OS ownership and compiled permits unverified |
| Persistence | 8.5 | 7.0 | 7.0 | 7.0 | Terminal synthetic attestation and atomic rollback pass; native accounting/corruption verification missing |
| Acceptance/verification | 8.5 | 7.0 | 6.5 | 6.5 | No real candidate/checker E2E; cap remains |
| Authorization | 8.5 | 7.0 | 6.0 | 6.0 | Current-owner guards tested SQL; no transport/native enforcement |
| Recovery | 8.5 | 4.5 | 4.5 | 4.5 | Preclaim recovery only; claimed unknown cannot resume |
| Engine protocol | 8.5 | 6.0 | 6.0 | 6.0 | Rust and live fixtures unverified |
| Native runtime | 8.5 | 2.0 | 2.0 | 2.0 | No native supervisor or leak/race tests |
| Production readiness | 8.5 | 2.5 | 2.5 | 2.5 | No operational daemon, native CI or telemetry |
| Benchmark | 8.5 | 3.0 | 3.0 | 3.0 | Full-path missing and partial gate fails; cap <=7.0 |

No grade inflation from SQL alone; 0/13 target scores. Hard caps and unproven requirements remain.

### Next exact checkpoint

Obtain pinned Rust toolchain/C compiler and verify this candidate with full Rust gates before more uncompiled refactors. Then implement native supervisor, real checker and process/effect reconciliation, terminal provider accounting receipts and authorized session continuation, end-to-end benchmark and three-OS CI. Native dispatch remains disabled; do not resolve claimed unknown by manual synthetic attestation. Retain both baseline and all measured candidate receipts. User-specified tool/environment exception applies. No background work or remote actions.


---

## Round 1 compiled architecture continuation — intermediate checkpoint before startup repair

Work resumed on the exact Maintenance Candidate archive SHA-256 `956348af10f76d40db3fb3a9c7474c7e6c796baba3ff512a0a68357c0c785e5a`; 240/240 manifest records verified on the immutable extraction. Original baseline/archive history above is retained. No remote repository/commit is supplied.

Rust 1.100.0 and dependency cache were recovered. One stale direct internal version pin prevented build even though the old release guard passed; fixed via workspace inheritance. All 91 existing Rust tests passed before new semantic changes. Builder work added domain scope/epoch ownership, AccountingStore, bounded SQLite admission and migration 0006 arithmetic/projection guards. Independent model-agent review found two static gate false passes (missing dependency package alias and examples omitted from source binding); both fixed with evidence. This is model-agent cross-review, not third-party certification.

Integration receipt `.audit/round-1-compiled/integration-ci/results.json`: 20/20 requested local gates passed on its recorded source hash. Three further Rust migration/accounting tests passed separately; final full receipt pending after performance fix.

First compiled AB/BA comparison: six paired trials x 200 operations x two configurations x two versions, 4,800 measured operations. 1W throughput +12.76%, all measured metrics within threshold. 4W p95 +3.56% and p99 +20.16%: measured zero-regression FAILED. Raw receipt preserved as `benchmark_cli_initial.json`; no samples removed. Comparator is the immutable input plus only the manifest resolution repair, with Rust and lockfile bytes unchanged. It is explicitly not an unmodified build of the broken original.

Next active step: reduce unnecessary startup writer lock for an already-current SQLite schema while retaining snapshot validation, migration recheck under IMMEDIATE lock, digest/FK checks and fail-closed errors; targeted concurrency tests, same release benchmark and final full CI afterward. Native/live/three-OS/full-production/allocator gates remain open; no round 2 or Phase 5 certification.

## Round 1 compiled architecture continuation — CURRENT checkpoint (2026-11-28, Asia/Bangkok)

Input continuity remains the exact Maintenance Candidate archive `956348af10f76d40db3fb3a9c7474c7e6c796baba3ff512a0a68357c0c785e5a`; 240/240 input records verified. The original baseline and all intermediate receipts above are retained. No Git remote/commit or remote CI is claimed.

Implemented and locally exercised: workspace version inheritance and alias/package guards; domain ExecutionOwner scope/epoch and consumed AttemptId history; application-owned object-safe AccountingStore; per-store-and-clones bounded admission (default64), with permits held through blocking completion after lost ACK; forward migration0006 exact arithmetic, atomic projections and event/attempt/run overflow checks; current-schema DEFERRED read validation and IMMEDIATE migration recheck; sequential CLI current-thread runtime; source-bound CI and identified cached advisory snapshot. No dependency added, Cargo.lock and migrations 0001–0005 unchanged byte-for-byte. Domain ownership is not yet hydrated by persisted executor; native authority remains unimplemented.

Final receipt: `.audit/round-1-compiled/final-ci/results.json`. 20/20 requested gates PASS, including build/fmt/clippy/tests/supply-chain/source-unchanged. 113 Rust tests PASS (one ignored crash helper is invoked by two passing parent tests, not counted as an additional pass), 174 Python tests PASS. Final CI source before/after: `12d9b2489b2709a2fd9dee3678e70d2459f6c6174850b1d3a3eb1e8953a33f74`. Compiler Rust1.100.0. cargo-deny0.22.1 passed advisories/bans/licenses/sources against clean cached snapshot `c5279d0b0c9e8b70df666eb6d1edbabcfd1176bd`; offline, no refresh. Release build/input/binary identity matches final measured candidate.

Performance evidence is not discarded or rerun until pass. Initial candidate failed4W p95/p99; optimized startup's first6 pairs still failed1W p99 (+4.52%). Before further measurement, `benchmark_confirmation_plan.json` fixed one18-pair extension, all6+18 included, same sources/binaries/harness, same3% threshold, stop after this one extension. Aggregation now contains24 balanced AB/BA pairs per configuration/version,19,200 measured operations total,4,800 samples for each combination. Separate model-agent review verified exact raw concatenation, all hashes, sample arithmetic, ordering, plan timing and independently recomputed statistics.

Final `benchmark_cli.json`:1W throughput57.379→62.720ops/s (+9.31%),p50−10.25%,p95−10.53%,p99+1.80%;4W throughput94.007→143.227ops/s (+52.36%),p50−32.70%,p95−34.17%,p99−25.50%;median maximum-child RSS unchanged. All measured point gates within3%. No confidence/non-inferiority claim; no aggregate-memory/allocator claim. Comparator is original input plus one manifest resolution repair only, not an unmodified build of the broken input. Native/live/full-production workload remains not_run. All failed and successful receipts and raw samples are retained.

Current architecture/docs cross-review corrected policy-rotation wording (old grant invalid, existing run may use a fresh current-policy grant), labeled future DAG/workflow fields and M1+ services, and removed stale S1 status. Three reviewers are model agents, not independent human/third-party certification. See `docs/ROUND1_COMPILED_REVIEW.md` and `.audit/round-1-compiled/review_evidence.json`.

### Acceptance decision and next checkpoint

- Local mechanical gates: PASS on the recorded current source.
- Scoped compiled CLI performance: PASS at the fixed3% point threshold;1W p99 is still1.80% slower.
- Full Round1 acceptance: BLOCKED. Retain caps for native supervisor/isolation, real snapshot/checker, claimed-unknown reconciliation, terminal usage/continuation authority, live engine conformance, remote CI on all3 OS and Rust allocator/full-path workload evidence.
- Domain/runtime owner integration and a distinct domain VerificationOwner remain explicit work; admission is per store+clones; concurrent startup tests cover existing WAL files, not simultaneous creation of a brand-new file.
- No Phase5 certification, no Round2, no invented perfect rubric scores. Next engineering checkpoint is the native execution/reconciliation slice with durable authority and real process/checker evidence, followed by the remaining integration gates.

Delivery contains source/docs/tests, current and historical receipts, all benchmark samples, a source diff and a regenerated manifest. Build targets, binaries, temporary databases and bytecode cache are excluded.


---

## M1 native end-to-end G0 planning and CI-evidence hardening — CURRENT checkpoint (2026-11-28)

**Round 1 / Phase 4 remains BLOCKED for full-system acceptance; native capability disabled.**

Input: latest compiled Round 1 Maintenance Candidate archive SHA-256 `7036c6d481ecb6140f6e6bfe29a3761ceb155c13abf5dd06ca8566bab1eedb43`. Archived Rust source, Cargo.lock, migrations 0001–0006 and runnable engine logic remain byte-identical. This session changed only documentation, machine-readable plan, Python validation/tooling and GitHub CI workflow; no new Rust runtime/OS code was built or claimed. Original 20/20 Linux Rust local receipt and scoped AB/BA synthetic benchmark remain historical baseline for the input archive, **not evidence of this new input SHA**.

New plan: [docs/NATIVE_E2E_IMPLEMENTATION_PLAN.md](../docs/NATIVE_E2E_IMPLEMENTATION_PLAN.md) and [machine-readable dependency graph](../planning/native_e2e_work_items.json): 23 work items over G0–G5, 11 proposed PRs, seven explicitly independent parallel pairs, fault-injection matrix and forward-only data migration strategy. 21 work items remain planned; `Q-02` verified for its local plan checks; `Q-01` implemented locally but requires real GitHub CI artifact evidence. `G0-01` is not blocked by remote CI; final release G5-04 is. Read the plan and constraints before any native execution code. Proposed ADR 032, not accepted architecture implementation.

Changes now present:

- CI plan correctness/negative gates (`scripts/check_native_plan.py`, `scripts/test_native_plan.py`) reject dependency cycles, unknown dependencies, conflicting declared parallel write scopes, missing evidence for verified tasks and premature active work. Presence of an evidence path is only a **structural guard**, not cryptographic/human verification; reviewers still validate receipts manually.
- CI source binding now includes `planning/`, `AGENTS.md`, `CLAUDE.md`; plan/instruction edits invalidate earlier local gate source SHA. Benchmark history and general prose remain out of this execution fingerprint.
- CI evidence checks confirm SHA-pinned third-party Actions, distinct OS/run attempt artifact names and supply-chain failure retention. Workflow uses pinned `actions/upload-artifact` and `if: always()`; **no remote job run executed here**.

Executed command: `python scripts/ci.py --output-dir .audit/native-e2e-g0/local-ci --with-supply-chain` returned code 1. Exactly **15/23 gates passed**, **8 unavailable** (Rust build/fmt/clippy/tests, contract/engines CLI, third-party notices, cargo-deny), **0 failed runnable gates**. All **187 Python tests passed** across 11 test suites (174 previous coverage plus 10 plan negatives and 3 CI evidence tests). `source_before_sha256 = source_after_sha256 = 6e57f36f21e93142931a730c6c33ee77cf15ebaae1d935392c255276baf83c3c`. Full receipt: `.audit/native-e2e-g0/local-ci/results.json` and local summary: `validation/native_plan_validation_20261128.txt`. GitHub Actions YAML parses successfully with two jobs; no live/three-OS evidence.

Local environment: `cargo`/`rustc` absent; Rust distribution DNS resolution fails. Therefore this is **not** a Rust compiled change and not eligible for zero-regression/full CI signoff on the new SHA. Do not mark G1/G2/G3/G4/G5 completed or native production ready.

Next checkpoint: run remote CI on a source-controlled commit with Rust 1.100.0, pin G0-01 source/build fixtures, review/accept ADR 032, then start independent G1 domain hydration and forward-only G1 DB operation intent workstreams. Native dispatch stays disabled until claim+OS containment+reconcile+live usage+independent checker evidence is complete.


## Native implementation checkpoint — 28/11/2026

Implemented controlled native pipeline and authenticated-controller boundary without enabling unverified live/restricted profiles. Original23 work items remain; status1 planning verified,17 locally implemented with scoped evidence,5blocked. Exact input G0 archive SHA256:559c659335ab34e973aa367d2a45655bc3b8dd6a1b41a30cdd94b7fc65ba2d68. Baseline local23/23 rerun before implementation; this is not final candidate evidence.

Current report: `docs/NATIVE_E2E_IMPLEMENTATION_REPORT.md`. Keep original acceptance criteria, missing remote/live/OS/allocator gates and all failed receipts. Independent verifier means a separate Python implementation over DB/bytes; agent peer reviews are not external human approval. Final gate/benchmark receipts will be listed in the report; no score upgrade or perfect/production claim follows from code completion.


### Final native implementation evidence — current source

Source SHA256 `a8b6958365044763c03f2be1cc75a4a57894eaddbac88057a5a0030c4223b362`; release binary SHA256 `a0b0c79fe34dab7a7ea1bb038541f957ca3aa493f3449bed7e644fe75748edca`. Full local gate runner26 passed/3 unavailable/0 failed; Rust199pass/9 ignored; Python214pass; fault matrix20/20 with no observed false acceptance. Full receipt: `.audit/native-implementation/final-ci-optimized/results.json`.

First fault matrix19/20 found redundant restart quarantine; fixed by preserving durable teardown proof, unchanged matrix rerun20/20. Both old and new receipts retained. SQL prepare-cache optimization preserved correctness, but fixed6x200 paired comparison still FAILS3% threshold (1W throughput−6.64%,p50+9.49%;4W throughput−3.13%,p50+11.21%). First failed comparison and optimized comparison retained separately. Native measurement64 measured+16 warmup operations all verified; no native comparator/allocator/live billing.

Production acceptance and Round2 remain BLOCKED. AF_UNIX transport, restricted sandbox/live engine, real continuation, native Windows/macOS, remote same-commit CI and full benchmark gates remain incomplete. No publication/deployment or external human approval is asserted. Machine summary: `.audit/native-implementation/final-summary.json`.


## Independent review repair checkpoint — 28/11/2026

Input candidate and independent audit retained. IR-01/03 migration 0008, IR-02 controlled guardian, IR-04 bytes parser, IR-05 checker-role fault selectors (32 planned cases), IR-06 ordered migration history query. Source `c0d551d43a634252bffefe860dc17974b9fef87f94fdce7d9618ccc40984e527` bound to `.audit/independent-review-fix/final-ci/results.json`. 18 passed, 8 unavailable, 0 failed; 212 Python/SQLite tests, 20/20 v7 copies upgrade and 20/20 oracle, not native reruns. Rust/Cargo unavailable; Rust regressions not compiled; actual 32-case fault matrix and benchmark not rerun. Existing <=3% gate remains FAIL / not revalidated. No acceptance downgrade, no status promotions in 23-item plan. Round1/Phase4 BLOCKED; no Round2, production_accepted=false. See `docs/INDEPENDENT_REVIEW_REPAIR_REPORT.md` for remaining live/recovery/continuation/isolation/OS/CI gates.


## Architecture-first continuation — CURRENT checkpoint

User requested architecture hardening before further feature development under KISS, YAGNI, Rule of Three, SoC, SRP, cohesion/coupling, composition, DIP, CQS, Fail Fast, POLA. Input repair candidate verified 8,419/8,419 file entries. Retain five crates and migrations 0001–0008, Cargo manifests/lockfile and toolchain unchanged.

Refactor: 17 StateStore methods split into five ports, method-free fresh-run composition; 7 native journal methods into four ports; separate Builder/Checker/receipt codec, control/inventory, driver/coordinator, read-only inventory/reconciliation; move SQLite connection, schema, policy, journal and projection; existing Linux identity codec together. No new features, dependencies or migration. Internal Rust import/composition compatibility changes disclosed in ADR 040. Preserve every old test and historical evidence.

Governance: `docs/ENGINEERING_PRINCIPLES.md` linked from `AGENTS.md` and `CLAUDE.md`; canonical doc is source-bound in CI and oracle. Add `check_code_boundaries.py` and 14 test cases; textual guard not proof of semantic purity.

Actual final receipt: 20/28 local gates passed, 8 unavailable, 0 failed; 226 unittest cases passed; 71 structural comparisons passed. Source SHA `d51f48aa50ab5540b12a8304b97d764567c3c598afc8501be3c20c2157ede617` unchanged in CI. Toolchain unavailable, so no compiled acceptance, native 32-case matrix, independent probe rerun, or benchmark remeasurement. Do not reuse previous Rust or benchmark receipts for this source. Performance regression cap remains. No work item or score inflated.

Next: install/use pinned toolchain on authorized environment, run fmt/build/clippy/tests and all repair probes; resolve compile/regression failures before more architectural moves. Then native fault matrix and paired benchmark. Further refactor Linux identity/teardown, controller auth/framing, engine strategy only with compiled evidence and real callers; keep user principles and hard gates. No production or Round 2.


## Independent 11-principles audit — current checkpoint

Round 1 / Phase 4 BLOCKED. Baseline d51f48aa50ab5540b12a8304b97d764567c3c598afc8501be3c20c2157ede617; final a09bb429995470d1eb6f0ff079a54b9ecc66e7e6d008aa883f52ece6028bc60e. ZIP manifest 8467/8467 verified. Source/static audit and independent negative probes, not human third-party approval. All 242 available tests passed, 20/28 gates, eight unavailable, zero failed. Six reproduced old guard bypasses rejected by new 29-case guard suite; no Rust/migration/Cargo change, remote review/CI not run. Guard/CI/policy inputs now source bound; PR checklist and independent architecture job added. Remaining: compile and all IR/native fault probes, CQS startup and validation ordering, narrow coordinator capabilities, OS-specific semantics/fixture coupling, performance gate, live isolation/engine/continuation, external repository protection. No production approval; no new feature before baseline gate. Report docs/INDEPENDENT_PRINCIPLES_AUDIT.md; receipts .audit/independent-principles-audit/.


## Architecture strengthening and rubric v1 — current checkpoint

Input manifest 8539/8539 verified. Source 5d9910da029ba9b7bf40bf7da2086fc93ac0ba135ccbbfb126af14ca7d220892. CQS read-only status/inspect, explicit migrate, seven-method native workflow, abandonment port, reconciliation application owner, receipt/metering separation; no crate, dependency, historical migration changes. 42 exact preservation checks passed. 278 Python/SQLite tests passed, 23/31 requested local gates; eight unavailable, four mandatory native gates not requested; 23/35 foundation gates. Rubric 33 indicators: 10 pass, 6 partial, 17 unknown; [4.1364,9.0455], score null, blocked. Six legacy debt IDs AD-01..06. No external review or protected CI. No Rust build, native faults or benchmark remeasurement. Original performance cap remains; no production or Round2. See docs/ARCHITECTURE_STRENGTHENING_REPORT.md and .audit/architecture-strengthening/.


## Architecture Excellence — latest checkpoint, Round 1 / Phase 4 BLOCKED

Input strengthening ZIP verified 8618/8618. Source before 5d9910da029ba9b7bf40bf7da2086fc93ac0ba135ccbbfb126af14ca7d220892; after ddc376ac6780cdb66abdef8af5c1a28ae90ef2f3b57350353ba8bb23e856198b. ADR 043–044: one exit receipt encode, generic metadata owner, read-only backup_existing, CI receipt v2, same-run native artifact, fresh output, full benchmark raw recomputation and critical RSS. No crate/dependency/migration/rubric/plan changes. Final CI .audit/architecture-excellence/final-ci-retry/results.json: 23/35 passed, 12 unavailable, 0 failed; 296 unittest tests passed. First final-ci incomplete preserved; guardian retry passed. Compiler absent and DNS blocked; no Rust compile, no actual native fault rerun or benchmark. Rubric 10/6/17 pass/partial/unverified, interval [4.1364,9.0455], score null; same interval, no promotions. AD-01/04 partial, AD-02/03/05/06 open. Independent authorized review and remote CI not verified. Historical <=3% performance fail remains not revalidated. Next: pinned toolchain build/fmt/clippy/tests + all IR/native probes, paired benchmark, then remaining debt and independent rubric review; no feature expansion or Round2. Report docs/ARCHITECTURE_EXCELLENCE_REPORT.md.


## Architecture Excellence continuation — latest checkpoint, Round 1 / Phase 4 BLOCKED

Input Excellence ZIP `7dbcd28c5a0477e027c399bbad921e69fddeba4c19e7a8d53121571ddc8dbda8` 8732/8732 verified. Source before ddc376ac6780cdb66abdef8af5c1a28ae90ef2f3b57350353ba8bb23e856198b; after `9ed45920904c50e11a03f7bb22e65b5ad7fc5c140b15fc9770116881b23cf5f7`. ADR 045–046: concrete fixture policy/command recipe shared by CLI/controller, typed validation before fixture IO/admission, explicit client reply exit semantics (ACK not acceptance); strict capability booleans/containment and 5 named controller cases; binary path/hash binding before/after; per-trial RSS validation. Four baseline probes reproduced with synthetic/mocked inputs; 7 new Python tests pass, 4 new Rust tests uncompiled. 18 protected files and 69 source comparisons byte-identical. Final `.audit/architecture-continuation/final-ci-retry/results.json`: 303 Python/SQLite tests, 23/35 gates passed, 12 unavailable, 0 failed. First final-ci incomplete at guardian retained; standalone and full retry guardian 6/6, intermittent interruption cause not established. Rubric unchanged 10 pass/6 partial/17 unverified, [4.1364,9.0455], score null. AD-03 partially improved; AD-01–06 still open. Rust toolchain absent, native/32 faults/benchmark current unverified, historical <=3% fail not remeasured, no external review or remote CI. Next: actual pinned build/fmt/clippy/tests + native faults/controller + paired benchmark before additional Rust changes. No Round2, production_accepted=false. Report docs/ARCHITECTURE_CONTINUATION_REPORT.md.


## Architecture Foundation Recovery — latest checkpoint, Round 1 / Phase 4 BLOCKED

Exact archived Continuation input SHA-256 `4be7ddd99ada983498476ce9a8aef86509b7dc279ea3e23a099de62c912d3a83`, 8845/8845 manifest records verified. Previous interrupted turn not packaged; reproduce AF-01–04 from verified baseline. Source before `9ed45920904c50e11a03f7bb22e65b5ad7fc5c140b15fc9770116881b23cf5f7`; final `048f932ecb5f76be927d737880e0d9f744e37aeb42208cd7f70f61c7fe436195`. ADR 047 guardian SIGCHLD, subreaper, adopted-child reap; strict pin preflight/scorer, timeout output, active gate, CQS doc alignment. All 109 protected files unchanged, no Rust file, crate, dependency, migration, rubric or plan change. Completed receipt `.audit/foundation-recovery/final-ci-diagnostic/results.json`: 313 Python/SQLite tests, 23/35 gates passed, 12 unavailable, 0 failed. Two interrupted foreground receipts retained; cause not proven. Rubric 10/6/17, interval [4.1364,9.0455], score null, blocked. AD-01–06 open; no compiled Rust/native/controller/benchmark rerun, historic <=3% failure not revalidated, no authorized independent review or remote CI. No production, no Round2. Next: pinned compiler and actual Rust regression/native probes/paired benchmark before further runtime refactors. See docs/ARCHITECTURE_FOUNDATION_RECOVERY_REPORT.md.


## Architecture Foundation Refactor Next — latest checkpoint, Round 1 / Phase 4 BLOCKED

Input archive `f75cf4ae0596ca241debc52c25f4037e949e39bf0999c4423d8770d96a5fef27` 8957/8957 verified. Source before `048f932ecb5f76be927d737880e0d9f744e37aeb42208cd7f70f61c7fe436195`; final `6de2fe0e500153574b698e51fee0b26efae2e7404f17361a84f0018bb29e9c21`. ADR 048: concrete CI gate plan isolated from runner; POSIX owned group timeout/normal cancellation cleanup; SIGCHLD precondition prevents false success; toolchain validation before receipt dir. Actual old timeout late effect and false exit status reproduced; new regression tests pass. 192 simulated plan equivalence cases (not runtime multi-OS). 109 protected Rust/Cargo/migration/rubric/plan files unchanged. Final `.audit/foundation-refactor-next/final-ci-reviewed/results.json`: 321 Python/SQLite tests, 23/35 gates passed, 12 unavailable, 0 failed. Earlier 320-test receipt retained but not current-source certification. Rubric unchanged 10/6/17, interval [4.1364,9.0455], score null, blocked. AD-01–06 open. No compiler, native/32 faults/controller/benchmark not revalidated; historical <=3% failure not remeasured. POSIX same-group cleanup tested Linux only; no forced death/escaped descendant or Windows containment guarantee. No external review, remote CI, Round2 or production approval. Next: restore pin and run actual compiler/regression/native/benchmark gates before any additional Rust refactoring. See docs/ARCHITECTURE_FOUNDATION_REFACTOR_NEXT_REPORT.md.


## Native evidence contract checkpoint — ADR 049

Input `rust-agent-harness-foundation-refactor-next-candidate.zip` SHA256 `c6a30ed0afb459637ac1ed3eadc8a996cac4ebf0d19bf8fb7f7f91a435c00f56`; all 9,047 listed bytes/hashes verified. Two defects reproduced: synthetic zero exit reports with no accepted declarations passed old native aggregation; migrated historical fixture with wrong migration digest passed unbound oracle. Added source-root binding, pure report contract, one shared measurement gate, timeout/partial-log handling, nine Python contract tests. Actual historical DB copy verifies positive and rejects modified digest with source bound. No current native binary or timing claimed. Protected 110 files unchanged, all eight migrations untouched.

Final source `7bccc6224898b01d09faba63a655b4ef43454218d5ccf3acae7ab360b9d66512`. Receipt `.audit/foundation-native-evidence/final-ci-reviewed/results.json`: complete, 23 passed/12 unavailable/0 failed, 330 Python/SQLite tests. First complete run retained before test formatting, not current-source evidence. Score `.audit/foundation-native-evidence/architecture-score-reviewed.json`: 10 pass/6 partial/17 unverified, interval [4.1364,9.0455], score null; BLOCKED. All AD-01–06 open. Rust/Cargo absent; official distribution hostname not resolved. Do not add more uncompiled runtime changes. Restore exact pinned toolchain on authorized host, run full CI/fault and paired benchmark, then close debts and obtain independent approval. No Round2 or production release.


## Frozen candidate verifier refactor checkpoint - ADR 050

Input native-evidence candidate SHA256 c2fed9ddefb74d9b1216d0336e9a06cef24ed95388cbb5d291646666273ff548; all 9145 regular-file records verified. Actual component probes reproduce FIFO blocking and replaced-root stale-byte observation. Split pure manifest, bounded descriptor-relative scan and orchestration; nonblocking open, before/after identity/metadata, pre-open bounds and metadata-only rewalk. 11 Linux regression tests added under existing benchmark_oracles gate; 20 historical fixture copies upgraded to v8 have equivalent old/new oracle results and unchanged database bytes. No native execution claim. No Rust/dependency/migration/rubric change; 113 protected files unchanged.

Final source 1cfacaf0d3aea212e9c780138497ad3d2976c9d7733b87e94d7fcaf322f8cc6e. Baseline/final complete CI receipts in .audit/foundation-snapshot; final 341 Python/SQLite tests, 23/37 requested gates pass, 14 unavailable, 0 failed (23/35 mandatory; two additional release gates unavailable). Score null; interval [4.1364,9.0455], 10 pass/6 partial/17 unverified, AD-01--06 open. Rust toolchain absent and distribution DNS failure. Benchmark historical regression not remeasured; no remote CI or independent authorized approval. BLOCKED. Next: restore exact pinned toolchain, compile/fmt/clippy/test and current native fault matrix/benchmark before further runtime refactoring. See docs/ARCHITECTURE_SNAPSHOT_VERIFIER_REPORT.md. No atomic filesystem or sandbox guarantee.


## ADR 051 — Native journal proof and receipt isolation (2026-11-28)

Exact input archive `529561e9aac26e64190ab4e8128eb1adc68af706f241ec823779bf1bb9b9a291`; verified 9242 hash records. Source `460d372bb5b346abb780f6be55aa80f9e78a0dc1e59b70a354e58e2a637c29da`. JP-01--06 reproduced and corrected, 13 new component cases; complete current CI 23 pass /14 unavailable /0 fail, 354 Python/SQLite; 20/20 historical fixture replay and 28/28 historical mutation replay only. Initial incomplete CI and failed replay setup retained. Protected Rust/Cargo/migration/rubric inputs unchanged. Score interval [4.1364,9.0455], no official score. BLOCKED on Rust 1.100.0, native/current benchmark and external review; AD-01--06 open. See `docs/ARCHITECTURE_JOURNAL_PROOF_REPORT.md`, `.audit/foundation-journal-proof/`. Stop broad tooling/runtime refactoring until compiler available, except demonstrable scoped defects. No Round 2/production.


## ADR 052 - Release closure / recovery drill checkpoint (2026-11-28)

Verified Native Journal Proof input SHA-256 `1fd689b53dd3649e83497aabf34bc992cbca55191d18667ae499fc3a385355a4`, 9322 records. Added three real CLI backup/restore and migration regression tests; unexecuted without pinned Rust. Actual 20/20 historical SQLite v7 backup/restore/atomic migration roundtrips with unchanged business data and oracle classifications; committed WAL included, uncommitted writer excluded. No Rust, guardian, Cargo, migration, rubric or native plan change (111 protected files). Current final source `3d79abb8cfddc90b101aa9939fff4981621136ebe5182c6f91a70597c81a69cc`; `.audit/release-closure/current-ci-retry/results.json`: 354 component tests, 23/37 pass, 14 unavailable, 0 failed. Initial interrupted receipt retained. Rubric 10/6/17, interval [4.1364,9.0455], score null. Release checklist 0/16 fully accepted, 6 partial, 10 blocked. AD-01..06 open. No compiler, bwrap, Codex or repository authority. Host AF_UNIX bind alone is not conformance. Live activation disabled in source. Historical benchmark still not remeasured. See docs/RELEASE_CLOSURE_RUNBOOK.md and .audit/release-closure/release-acceptance-status.json. Next: pinned compiler on authorized Linux host, actual Rust/native/backup integration, paired benchmark, debt closure, restricted live engine/MVP and external CI/review. No Round2 or production.


## ADR 053 — Runtime Integration checkpoint

Input SHA256 `6febea57087b4531e5bd76ada9c61af6d869db43f44c88f9a5f064e774a29ea4`; 9400/9400 input records verified. Guardian TERM latch, signal-mask and group escalation repaired against real subprocess probes. 19/19 guardian/integration tests, including exact embedded workers on test-owned pinned Git input and real test-controller death with committed/uncommitted SQLite observation. Full CI `.audit/runtime-integration/final-ci-retry/results.json`: 362 component tests, 23/37 gates passed, 14 unavailable, zero failed; source `cf598c8c61cefeead4bedb95c427c8678b39394d14430da00e8afcf1b65ab008` unchanged. Two interrupted foreground receipts retained. 110 protected files unchanged. Rubric 10/6/17, interval [4.1364,9.0455], score null. 0/16 fully accepted, 6 partial, 10 blocked. No Rust or live feature expansion; no production or independent review. Test harness export/manifest/SQL is not execution of Rust controller/collector. Controlled fixture process group is not security containment, cancel does not undo effects. Next pinned compiler and actual Rust integration, native fault/controller/backup, paired benchmark, AD-01–06, restricted live transport and MVP. No Round 2.


## ADR 054 — Functional MVP integration checkpoint

Verified Runtime Integration archive SHA256 aa02bc54cad3ea32b614a7908ec15f8f6a7ea3c20599c1e196b5c9a95bdf5fcf; 9491 records. Shared `bounded_command.rs` read-only probe has unbounded reader joins after leader exit; OS mechanism reproduced late effect, compared waitable-owner group abort. Narrow uncompiled Rust repair and four tests; no new crate/dependency/migration/port/engine authority. CI `.audit/functional-mvp/final-ci-retry/results.json`: source 0a8b297b7db36c4cdfea6fdc8220fb21301d68a53df6c7c2784f68ec19fbc6df, 362 component tests, 23/37 passed, 14 unavailable, 0 failed; first interrupted receipt retained. Score 10/6/17, null, interval [4.1364,9.0455], AD-01–06 open. 0/16 full, 6 partial, 10 blocked. No compiler, actual Rust or live engine, benchmark, remote CI or independent reviewer. Do not add further uncompiled runtime features. Next: exact toolchain, fmt/build/Clippy/test, four new regression cases, 32 native faults, controller/restore/isolation and paired benchmark, then restricted live MVP. No Round 2/production. Report docs/FUNCTIONAL_MVP_INTEGRATION_REPORT.md.


## ADR 055 — Role orchestration first slice checkpoint

User approved six proposals. Input Functional MVP candidate SHA256 ea4bc0813738c2a95f65a087b8c0f31ec4ea0b12ef62b1b62c93ab50d3f76a95; 9563 input records verified. Added two local read-only CLI commands `planning-context`, `check-plan`, pure proposal validation and static operator routes, exact plan/routes digests and canonical policy/contract bindings, proposed step context. No runtime authority, task registration, session transfer, repair or live model call; no new crate/dependency/migration. 14 Rust tests written, none executed. Source 031c45c9a82fa902baedb4211afd7c3e398813c72fd237d7fbf36829fbb2e6d7; current CI .audit/role-orchestration/current-ci/results.json complete, 362 Python/SQLite tests, 23/37 passed, 14 unavailable, 0 failed. No score promotion; previous AD-01–06 open, no production acceptance. Release 0/16 full, 6 partial, 10 blocked. Compiler unavailable; restore pin and verify before wiring effective routes, durable plans and one live engine. See docs/ROLE_ORCHESTRATION.md and docs/ROLE_ORCHESTRATION_REPORT.md.


## ADR 056 — trusted single-step checkpoint

Baseline ADR 055 verified 9618 records; incomplete previous trusted-work source not recoverable. Migration 0009 and two CLI commands reimplemented; single-step approval only, immutable route/policy binding, no legacy dispatch. 14 SQL tests, 20 V8→V9 historical fixture replays; 377 current component tests and 23/37 current gates passed, 14 unavailable, 0 failed; six Rust tests unexecuted. Current source `fcbc3704d051a32a7b9faaaae8d29f10a5a0536e31e0bcb5ea3dedeee7a26e2c`, receipt `.audit/trusted-single-step/final-ci/results.json`. Author rubric provisional, no promotion, 0/16 release acceptance, AD-01–06 open. No compiler, live or benchmark; restore pinned toolchain and execute actual Rust tests before further migration/dispatch. See docs/TRUSTED_SINGLE_STEP.md.


## ADR 057 — documentation and project handover refresh

ADR 056 runtime source and nine migrations unchanged; 15 living documents updated, four added. Complete current CI: 377 component tests, 23/37 passed, 14 unavailable, 0 failed; source `8423974cdc25f153b26e49be706da898905c1efd804a58e6bf55d906e8584c04`. Receipt `.audit/handover-refresh/final-ci/results.json`. No compiler, live engine, benchmark or authorized review; no production promotion. Read docs/PROJECT_HANDOVER.md, docs/ARCHITECTURE_HANDOVER.md, docs/RESEARCH_REFRESH_2026-11-30.md and docs/INDEX.md. H00–H05: pinned compiler and native tests, trusted atomic single-step admission and controlled E2E; no further uncompiled feature expansion.
