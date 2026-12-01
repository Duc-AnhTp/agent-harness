# Trạng thái hiện thực và kiểm chứng

<!-- workspace-version: 0.2.1 -->

**ADR 056 implementation / ADR 057 documentation refresh — BLOCKED.** Đây là current status duy nhất; các báo cáo cũ trong docs/.audit thuộc đúng checkpoint của chúng. Không có Rust runtime change, dependency/migration/rubric change trong ADR 057. Xem [bàn giao tiến độ](docs/PROJECT_HANDOVER.md) và [bàn giao kiến trúc](docs/ARCHITECTURE_HANDOVER.md).

**GitHub CI/CD candidate:** [Pipeline and operator instructions](docs/CI_CD.md). The existing foundation gates are retained; current remote build/CI and candidate packaging require actual Actions results. Production status remains BLOCKED.

## Repository hygiene — CI checkout repair

[CI run 46378839843](https://github.com/Duc-AnhTp/agent-harness/actions/runs/46378839843): checkout failed before Rust validation (164 unsupported nested fixture Gitlinks, no `.gitmodules`). This repair removes only those Gitlinks, retains historical audit blobs, ignores new untracked audit output, and adds mandatory Git index guard and five regression cases. GitHub Actions run 46382295864 verified checkout on all three OSes and both repository hygiene checks; the original artifacts remain historical evidence. No Rust, SQL, rubric, dependency, release or live-engine promotion. See [CI/CD](docs/CI_CD.md).

## H00 — Rust Stabilization candidate (CI run 46382295864)

- Prior remote evidence: checkout, architecture and supply chain passed; Cargo workspace build passed on Ubuntu, Windows and macOS. Linux controlled native fault matrix 32/32, native oracle and controller gates passed. Core was not green: fmt/Clippy and CI evidence regression failed on all three platforms; Windows also failed the backup integration suite. See [CI run and artifacts](https://github.com/Duc-AnhTp/agent-harness/actions/runs/46382295864).
- Candidate fixes: apply the exact 87 rustfmt hunks to 34 Rust files, preserve backup sync/integrity and use a writable file handle for Windows, replace the manual ASCII digit check, canonicalize test paths and align regression assertions with the mandatory receipt/matrix/fail-closed contract. No changes to CI gate execution, dependency pins, migrations, authorization or release criteria.
- Verification at head `f1285f2d7a309f4e076ba6fc3723125569db8254`: [CI run 46413783600](https://github.com/Duc-AnhTp/agent-harness/actions/runs/46413783600) completed with Required CI failure. Architecture and supply chain passed; Linux 34/34, macOS 29/29 and Windows 28/29 core gates. Build, rustfmt, workspace tests and CI evidence regression passed on all three platforms. Windows backup integration tests passed; Linux native fault matrix 32/32 passed, with native oracle and controller gates passing. Windows Clippy alone failed at the Windows-only tamper fixture in `crates/harness-adapters/tests/git_snapshot.rs` (`permissions_set_readonly_false`).
- Follow-up candidate: narrowly scoped Clippy allowance on the Windows-only fixture statement, documenting why the read-only attribute is cleared for a disposable tamper-detection test. Unix owner-only permissions, the tamper assertion, workspace lint flags and all CI gates remain unchanged.
- Follow-up: [CI run 46455342076 attempt 2](https://github.com/Duc-AnhTp/agent-harness/actions/runs/46455342076/attempts/2) succeeded (all six jobs; macOS retry artifact [15405756079](https://github.com/Duc-AnhTp/agent-harness/actions/runs/46455342076/artifacts/15405756079), complete 29/29 on synthetic merge `92d6454`). PR #1 was merged externally; main `2aacb53f97f0085884f68e4254d15dd75aa1022d` has the same tree as head `4d1f6c0`. Main push CI [46477124697](https://github.com/Duc-AnhTp/agent-harness/actions/runs/46477124697) was in progress at this checkpoint. No recorded independent GitHub review. H00–H02 technical baseline evidence is historical for the next candidate, not production acceptance.
- Checkpoint names follow PROJECT_HANDOVER: H00 compiler, H01 Rust stabilization, H02 native V9, H03 registry/binding, H04 atomic admission, H05 controlled E2E.

## H01/H03 — Batched stabilization and approval integrity (candidate)

Input head `cbd90e2d3cf50baa9499003069e91350bb96a7d4`; [CI 46495018753](https://github.com/Duc-AnhTp/agent-harness/actions/runs/46495018753) failed the format gate. This batch applies the reported `connection.rs` formatting correction, tests that non-lock errors are not retried, and reuses persisted-head validation for exact approval replay rather than reporting success from raw byte equality alone. Disposable-fixture integration tests cover corrupted approval owner, simultaneous exact replay, conflicting approvals, and mutually exclusive legacy reservation/approval. No change to public DTO, routes, migration 0001–0009, legacy guards, dispatch, rubric, or CI gate definitions. Local compiler unavailable; tests are authored, not executed. Fresh same-source CI, evidence and independent review remain required. H03 remains partial; H04 binding/admission and H05 plan-aware verification remain blocked. Roll back the batch by reverting its commit; preserve failed receipts and never rewrite migrations.

## H03 — Registry read-side preparation (candidate)

The approved head is selected before resolving the exact project/policy/route identity, then its owner, relational contract, raw document/route digests, revision and single-step semantics are validated in the same read snapshot. Inspection remains descriptive and cannot authorize execution. Added Rust regression cases for latest logical step and tampered plan/route bytes. No new public port, binding write, migration, reservation or claim behavior. The existing V9 legacy dispatch guards are unchanged. The logical plan step ID is not a durable StepExecutionId: H04 must use an explicit, verified relationship rather than assume string equality. See [trusted registry](docs/TRUSTED_SINGLE_STEP.md).

Verification at candidate `fa32d94`: [PR #2 CI run 46477723508](https://github.com/Duc-AnhTp/agent-harness/actions/runs/46477723508) completed with failure only in rustfmt on all three OSes; workspace build, Clippy and Rust tests passed on all three OSes. Linux 34/34 log SHA-256 and byte lengths verified; complete receipt on synthetic merge `c3ede29`, source before/after equal, 33/34 gates passed and all 9 registry tests passed. [Main CI 46477124697](https://github.com/Duc-AnhTp/agent-harness/actions/runs/46477124697) completed successfully. Follow-up applies exactly the three rustfmt hunks from the [Linux artifact](https://github.com/Duc-AnhTp/agent-harness/actions/runs/46477723508/artifacts/15405747665), with no logic change. New candidate CI pending; previous receipts are historical. Local pinned compiler unavailable; independent review is still required. No claim of H03 completion, rubric improvement, or independent acceptance. Keep H04 writes and H05 plan-aware oracle blocked until new evidence and independent review.

## H03 — SQLite startup concurrency follow-up (candidate)

[PR #2 CI 46482415544](https://github.com/Duc-AnhTp/agent-harness/actions/runs/46482415544) at `f800b809b554e89cfe984c94059f649fe2d5b8a1`: Architecture, supply chain, Windows and macOS passed; Linux 33/34 gates (build, rustfmt, Clippy, native fault matrix, oracle and controller passed). Linux workspace tests stopped at `completely_new_database_concurrent_creators_keep_one_valid_history` in `startup_tests.rs:256`, `Unavailable("database is locked")`. [Linux artifact 15409680063](https://github.com/Duc-AnhTp/agent-harness/actions/runs/46482415544/artifacts/15409680063): ZIP SHA-256 `5c00ac3dbeaa8230e4ba69c4e412f9e46be3cd16188e680878169fc0b5765501`, 34/34 log hashes and lengths verified; complete receipt; source before/after equal; synthetic merge `a4d917fb`. The log does not identify which SQLite operation returned the lock error.

Candidate addresses a plausible startup lock-upgrade/livelock mechanism: each retry opens a fresh connection, drops the failed handle, verifies the actual returned WAL mode before proceeding, and backs off with the existing bounded three-second setup window. Connection-local safety pragmas and normal busy timeout retained. No migration/business transaction retry, no schema rewrite, no stress test reduction or gate weakening. New regression fixture holds a rollback-journal read lock through the first WAL attempt and releases it only on reopening. Pinned Rust compiler and full CI pending; the fix is not a confirmed root-cause closure. Independent review remains required; no H04 admission or release promotion.

## Bằng chứng baseline ADR 056

| Hạng mục | Trạng thái |
|---|---|
| Source binding | `fcbc3704d051a32a7b9faaaae8d29f10a5a0536e31e0bcb5ea3dedeee7a26e2c` (trước cập nhật docs) |
| 377 component tests | PASS; Python/SQLite, không Rust |
| CI foundation / extended | 23/35, 23/37; 14 extended unavailable, 0 completed failures |
| SQL trusted registry | 14 mới + 1 history test; 19 query/registry tests tổng; cạnh tranh writer/lost ACK crash component |
| Migration v8→v9 replay | 20/20 historical fixture copies; unchanged old rows/history/oracle; no current process run |
| Rust integration | BLOCKED; 4 + 14 + 6 new tests ở ADR 054–056 chưa thực thi, nhiều thay đổi tích lũy chưa compile |
| Native current 32 cases | BLOCKED; historical 20/20 không thay thế |
| Controller/isolation/live | BLOCKED; chưa actual current conformance |
| Benchmark | BLOCKED; historical compiled >3%, không có current measurement |
| Rubric | 10 PASS/6 PARTIAL/17 UNVERIFIED, score null, interval [4.1364,9.0455]; author review only |
| Release | 0/16 fully accepted, 6 partial, 10 blocked |

Receipts: [CI](.audit/trusted-single-step/final-ci/results.json), [counts](.audit/trusted-single-step/component-test-counts.json), [replay](.audit/trusted-single-step/historical-replay-v9-final.json), [rubric](.audit/trusted-single-step/architecture-score.json), [release matrix](.audit/trusted-single-step/release-acceptance-status.json). Các source-bound receipts này không thuộc fingerprint ADR 057.

## Feature status (source, not release acceptance)

| Capability | Source state | Còn thiếu |
|---|---|---|
| Typed ownership, policy, domain acceptance, budget | Implemented foundation | Rust full regression and independent review |
| SQLite/native journal V9 | Implemented local | Actual V9 runtime, recovery and backup/restore integration |
| Controlled Builder/Checker + guardian | Implemented source, historical/component evidence | Current native executable and fault matrix |
| Independent oracle | Fixture only, V9 default, V8 explicit historical API | Plan-aware and generic repository proof |
| Offline engine protocols / Codex probe | Implemented source, live blocked | Scoped auth, egress, isolation, real provider receipt |
| Role routes / planning | Validated local proposals | Runtime enforcement by role, scope and approved routes |
| Trusted plan registry | Local-owner approve/inspect, 1 step, immutable | Plan-to-run/step/attempt binding + atomic admission |
| Execution after approval | Intentionally blocked | New plan-aware existing-run path; no trigger bypass |
| Multi-step / live planner/reviewer / repair / delivery | Planned/partial domain primitives | One verified vertical slice, then extend |
| TUI/Web/REST/MCP, Windows/macOS native, distributed | Planned/unsupported | Separate conformance and owner-approved scope |

## ADR 057 document refresh validation

See `.audit/handover-refresh/` and MANIFEST.json for the refresh source inventory and observed validation. Historical source receipts remain immutable; documentation-bound source fingerprint may differ even though Rust/SQL are unchanged. No score or release promotion. The latest CI receipt, if complete, is `.audit/handover-refresh/final-ci/results.json`. Do not interpret absence/incomplete as pass.

## Next checkpoint

H00–H05 in [PROJECT_HANDOVER](docs/PROJECT_HANDOVER.md): pinned compiler and full integration → current 32 native cases → trusted role binding and atomic single-step admission → controlled E2E with explicit new proof. Then restricted Codex and practical patch delivery. No additional uncompiled migrations or live features. AD-01–06 open; retain 23 native work items and rubric unchanged. Preserve failure/unknown receipts; no blind retry. Historical descriptions: [index](docs/INDEX.md).


## ADR 057 — kết quả chạy lại trên fingerprint mới

Source `8423974cdc25f153b26e49be706da898905c1efd804a58e6bf55d906e8584c04` trước/sau khớp. **377/377 Python/SQLite tests; 23/37 gates passed, 14 unavailable, 0 failed** (complete receipt, process exit 1 vì các gate không khả dụng). [CI receipt](.audit/handover-refresh/final-ci/results.json) · [test counts](.audit/handover-refresh/component-test-counts.json). Hash và dung lượng 37 logs khớp receipt. Không có compiler hoặc native/live/benchmark mới; 16 tiêu chí vẫn 0 full, 6 partial, 10 blocked.
