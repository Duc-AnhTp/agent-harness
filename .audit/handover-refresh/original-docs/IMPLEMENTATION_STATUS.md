# Trạng thái hiện thực và kiểm chứng

**Latest checkpoint — Role orchestration first slice (ADR 055): BLOCKED; Rust source uncompiled.** Two read-only CLI commands validate operator role routes, prepare structured planning context and export a non-authorizing step handoff. No change to live execution, durable authority, dependencies, migration or rubric. CI 362 component tests, 23/37 gates passed, 14 unavailable, 0 failed. 14 new Rust tests not run. See [operator workflow](docs/ROLE_ORCHESTRATION.md), [report](docs/ROLE_ORCHESTRATION_REPORT.md), [receipt](.audit/role-orchestration/current-ci/results.json).

**Historical checkpoint — Functional MVP integration (ADR 054): BLOCKED, Rust repair uncompiled.** Shared read-only Git/Codex probe deadline defect analyzed; Linux OS mechanism reproduced retained pipe and late effect, proposed bounded capture/owned cleanup and four new Rust regression tests. Current component CI: 362/362 tests, 23/37 requested gates pass, 14 unavailable, 0 failed; source `0a8b297b7db36c4cdfea6fdc8220fb21301d68a53df6c7c2784f68ec19fbc6df`. Four new Rust tests not run. Live engine, native faults/controller, benchmark and independent review remain blocked; 0/16 fully accepted, 6 partial, 10 blocked. See [report](docs/FUNCTIONAL_MVP_INTEGRATION_REPORT.md), [CI receipt](.audit/functional-mvp/final-ci-retry/results.json).

**Historical checkpoint — Runtime Integration (ADR 053): BLOCKED.** Three actual Linux signal defects reproduced and fixed; 19/19 guardian/component-integration tests (exact embedded Builder/Checker on pinned disposable Git input; real test-controller crash + SQLite v8 committed/uncommitted observation). Full CI 362/362 component tests, 23/37 requested gates passed, 14 unavailable, 0 failed; source `cf598c8c61cefeead4bedb95c427c8678b39394d14430da00e8afcf1b65ab008`. Rust/Cargo, native binary, restricted isolation, live engine, benchmark and independent authorized review remain blocked. 0/16 fully accepted, 6 partial, 10 blocked. See [report](docs/RUNTIME_INTEGRATION_REPORT.md), [release runbook](docs/RELEASE_CLOSURE_RUNBOOK.md), [receipt](.audit/runtime-integration/final-ci-retry/results.json).


**Historical checkpoint - Release Closure (ADR 052): BLOCKED.** 20/20 historical SQLite backup/restore and v7-to-v8 migration roundtrips, unchanged business table hashes and oracle outcomes; WAL committed/uncommitted drill passed. Three real-binary backup/restore regression tests added but not executed. Current CI 354/354 component tests, 23/37 requested gates passed, 14 unavailable, 0 failed; 23/35 foundation. Source `3d79abb8cfddc90b101aa9939fff4981621136ebe5182c6f91a70597c81a69cc`. Rust/Cargo, live engine, performance and external review still blocked. 0/16 release criteria fully accepted, 6 partial, 10 blocked. [Report](docs/RELEASE_CLOSURE_REPORT.md), [operator runbook](docs/RELEASE_CLOSURE_RUNBOOK.md), [current status](.audit/release-closure/release-acceptance-status.json).


**Checkpoint lịch sử — Architecture Foundation Recovery (ADR 047):** guardian bảo toàn exit status và reap descendant, CI pin đúng Rust/Cargo, giữ timeout output và active gate; 313 Python/SQLite tests, 23/35 gate đạt, 12 unavailable, 0 failed trong lượt hoàn tất. Hai lượt CI incomplete giữ nguyên. Rubric 10/6/17, khoảng 4,1364–9,0455, score null; Rust/native/benchmark/independent review chưa nghiệm thu. **BLOCKED.** Xem [báo cáo](docs/ARCHITECTURE_FOUNDATION_RECOVERY_REPORT.md).

**Checkpoint lịch sử — Architecture Excellence continuation (ADR 045–046):** recipe fixture chung cho CLI/controller, reply exit code phân biệt ACK và acceptance, kiểm đúng process capability, named controller cases, binary path/hash và RSS từng trial. 303 Python/SQLite tests; 23/35 gates passed, 12 unavailable, 0 failed; rubric 10/6/17, khoảng 4,1364–9,0455, score null. Chưa build Rust; không nâng acceptance. Xem [báo cáo](docs/ARCHITECTURE_CONTINUATION_REPORT.md).

**Checkpoint lịch sử — Architecture Excellence candidate (ADR 043–044):** receipt encode digest/bytes cùng lúc; backup nguồn read-only; CI evidence v2 và benchmark verifier fail-closed. 296 Python/SQLite tests, 23/35 gates pass, 12 unavailable, 0 failed. First incomplete CI retained; full retry receipt source-bound. Rubric 10 pass/6 partial/17 unverified, khoảng 4,1364–9,0455, score null. Rust build, full faults, benchmark, independent review và remote CI chưa đủ. BLOCKED; xem [report](docs/ARCHITECTURE_EXCELLENCE_REPORT.md).
<!-- workspace-version: 0.2.1 -->

**Checkpoint lịch sử — Architecture strengthening + rubric v1:** Narrow workflow/abandonment ports, explicit migration và query-only status/inspect, tách receipt/metering khỏi native observation. 278 Python/SQLite tests, 23/31 requested gates (8 unavailable), 23/35 mandatory foundation gates; 42 source comparisons pass. Rubric: 10 pass, 6 partial, 17 unverified; khoảng 4,1364–9,0455, không có điểm chính thức. Rust chưa build, benchmark lịch sử chưa đạt, remote approval thiếu. BLOCKED. Xem [report](docs/ARCHITECTURE_STRENGTHENING_REPORT.md), [rubric](docs/ARCHITECTURE_RUBRIC.md), [score](.audit/architecture-strengthening/architecture-score.json).

**Checkpoint lịch sử — Independent principles audit / governance hardening:** 242 Python/SQLite tests, 20/28 gate đạt, 8 unavailable, 0 failed; 6 guard bypass probes đã bị khóa; 29 boundary tests. Không đổi Rust, Cargo hay migration bytes. CI remote/branch protection chưa xác minh; Rust/native/performance vẫn BLOCKED. Xem [audit 11 nguyên tắc](docs/INDEPENDENT_PRINCIPLES_AUDIT.md) và [quy chuẩn bắt buộc](docs/ENGINEERING_PRINCIPLES.md).

**Checkpoint lịch sử — Architecture foundation refactor candidate:** đã refactor theo 11 nguyên tắc trong [quy chuẩn kỹ thuật](docs/ENGINEERING_PRINCIPLES.md), tách port, driver, read-only inventory, identity codec và SQLite facade; không thêm tính năng hoặc migration. **20 gate đạt / 8 unavailable / 0 failed; 226 Python/SQLite tests và 71 structural comparisons đạt.** Source chưa compile Rust, native/fault/benchmark chưa chạy lại. Round 1 vẫn BLOCKED. Xem [report](docs/ARCHITECTURE_REFACTOR_REPORT.md), [CI receipt](.audit/architecture-refactor/final-ci/results.json) và [preservation evidence](.audit/architecture-refactor/source-preservation.json).

**Checkpoint lịch sử — Independent review repair candidate:** migration 0008, guardian controlled Linux, parser `/proc` dạng bytes, fault plan QA và tối ưu migration-history query đã sửa source. **18 gate đạt / 8 unavailable / 0 failed; 212 Python/SQLite tests đạt; 20/20 historical v7 database copies upgrade + oracle pass.** Không có Rust/Cargo để biên dịch lại, 32 actual native fault cases và benchmark mới chưa chạy. Production và Round 2 vẫn BLOCKED. Các số 199 Rust, 214 Python, 20 fault cases phía dưới là **lịch sử của source v7 trước sửa**, không là nghiệm thu source hiện tại. Xem [báo cáo sửa độc lập](docs/INDEPENDENT_REVIEW_REPAIR_REPORT.md) và [receipt mới](.audit/independent-review-fix/final-ci/results.json).

**Native E2E implementation candidate, 28/11/2026 — controlled Linux fixture; chưa production.**

**Checkpoint cuối:**199 Rust +214 Python tests passed;20/20 fault cases passed; local runner26 passed/3 unavailable/0 failed. **Compiled≤3% benchmark FAILED** (1W throughput−6.64%,p50+9.49%;4W p50+11.21%). Native benchmark 64 measured+16 warmup verified,0observed false completion; không có native comparator/allocator/live billing. [Final receipt](.audit/native-implementation/final-summary.json), [full local CI](.audit/native-implementation/final-ci-optimized/results.json).

[Báo cáo hiện hành](docs/NATIVE_E2E_IMPLEMENTATION_REPORT.md) là nguồn mô tả implementation, bằng chứng và phần còn thiếu. [23 work items](planning/native_e2e_work_items.json) giữ nguyên acceptance: 1 verified ở planning, 17 implemented_local, 5 blocked. Không dùng các receipt source cũ để gọi source mới đã pass.

| Thành phần | Đã triển khai | Giới hạn nghiệm thu |
|---|---|---|
| Domain ownership | Hydrated ExecutionOwner, VerificationOwner, history/epoch/revision/fence; ownerless bypass bị chặn | Hydration không cấp spawn permit; production dependency gates chưa đủ |
| Durable dispatch | Intent/claim/observation append-only; permit chỉ từ claim commit mới | Không exactly-once external effects; claimed-unknown không tự retry |
| Linux supervision | Owned process group, bounded IO, deadline/cancel/RAII, namespace-qualified identity, immutable receipt artifact | Controlled fixture không là sandbox; Restricted unavailable tại host này |
| Snapshot/checker | Raw pinned Git export, bounded manifest, candidate bytes, checker process và collector riêng | Contract fixture cố định; strong isolation/live repository profile chưa nghiệm thu |
| Independent verifier | Read-only Python oracle tính lại hashes/ownership/decision/accounting từ DB và bytes; corruption negatives | Có scope fixture, không thay chứng nhận mọi workload |
| Recovery | Inventory namespace/boot/start, quarantine, dừng được chứng minh không đồng nghĩa effect/usage đầy đủ | Missing exit preimage không terminal; không auto-resume/retry |
| Accounting | Partial high-water, unknown không thành zero, idempotent settlement, reservation giữ khi chưa rõ | Live terminal billing chưa capture;0 chỉ trusted non-LLM fixture/checker |
| Continuation | Exact grant binding/expiry/one-use claim | Chưa successor spawn hoặc accounting-owner transfer thực |
| SQLite | Forward0007, online backup/corruption drill, fresh startup contention fix | Windows/macOS execution chưa quan sát; production restore chưa diễn tập |
| Controller | Singleton DB ownership, private paths, same-user HMAC channel, bounded typed commands, disconnect-safe job | AF_UNIX EPERM chặn socket conformance; restart không tự resume |
| Engine | Codex installed probe + launch plan + strict decoder offline | Auth/egress/quota/cancel/terminal live chưa kiểm chứng; activation disabled |
| CI/benchmark | Scoped native gates, retained fault/oracle cases, raw native/compiled comparison tooling | Remote three-OS, native comparator, allocator và live cost còn thiếu |

## Kiểm chứng

```sh
python scripts/ci.py --output-dir ci-results --with-supply-chain
python scripts/ci.py --output-dir native-results --native-only --with-native --codex /absolute/path/to/codex
cargo build --release --workspace --locked
```

Thêm `--offline` nếu dùng cache; advisory snapshot không được refresh ở chế độ đó. Native output directory phải mới. `all_requested_gates_passed` chỉ thuộc các gate đã yêu cầu; report luôn giữ `production_accepted=false`. Chi tiết receipt cuối, số test, fault matrix và benchmark được ghi trong checkpoint nghiệm thu của báo cáo thực thi.

Round1 chưa được đóng và Round2 chưa bắt đầu. Các receipt `round-1`, `round-1-compiled`, `native-e2e-g0` là lịch sử. Các lỗi development và lần kiểm thử không đạt được giữ để truy nguyên.


### Historical architecture checkpoint — Foundation Refactor Next

Round 1 / Phase 4 remains **BLOCKED**. ADR 048 separates gate planning and execution, corrects POSIX CI timeout/exit-status ownership, and validates toolchain pin before output creation. Final CI: 321 Python/SQLite tests, 23/35 gates passed, 12 unavailable, 0 failed; source `6de2fe0e500153574b698e51fee0b26efae2e7404f17361a84f0018bb29e9c21`. No Rust, Cargo, dependency, migration or rubric change. 192 simulated gate-plan comparisons, not cross-platform runtime proof. No current Rust build/native fault/benchmark or independent authorized approval. See [report](docs/ARCHITECTURE_FOUNDATION_REFACTOR_NEXT_REPORT.md) and `.audit/foundation-refactor-next/`.


### Historical architecture checkpoint — Native Evidence Contract (ADR 049)

Round 1 / Phase 4 remains **BLOCKED**. Native benchmark separates report validation from measurement and aggregation, binds migration digests to the oracle source, requires matching CLI/oracle identity, outcome and accounting, and retains timeout evidence. Native plan schema v2; historical native results remain historical. Final source `7bccc6224898b01d09faba63a655b4ef43454218d5ccf3acae7ab360b9d66512`. 330 Python/SQLite tests, 23/35 gates passed, 12 unavailable, 0 failed. No Rust/Cargo/migration/rubric changes; no actual current native benchmark, compiled regression or authorized independent review. [Report](docs/ARCHITECTURE_NATIVE_EVIDENCE_REPORT.md), [CI receipt](.audit/foundation-native-evidence/final-ci-reviewed/results.json), [rubric score](.audit/foundation-native-evidence/architecture-score-reviewed.json).


### Latest architecture checkpoint - Frozen Candidate Verifier (ADR 050)

Round 1 / Phase 4 **BLOCKED**. Independent oracle separates pure manifest validation, bounded descriptor-relative hashing and metadata recheck; reproduced FIFO timeout and stale root observation now reject. 341 Python/SQLite tests, 23/37 requested gates passed, 14 unavailable, 0 failed (23/35 foundation). 20/20 historical v7 fixture copies upgraded to v8 retain old/new oracle results; not current native execution. Source `1cfacaf0d3aea212e9c780138497ad3d2976c9d7733b87e94d7fcaf322f8cc6e`. Rust, Cargo, migrations, rubric unchanged. Compiled/native/benchmark and independent review blocked. [Report](docs/ARCHITECTURE_SNAPSHOT_VERIFIER_REPORT.md), [CI receipt](.audit/foundation-snapshot/final-ci/results.json), [score](.audit/foundation-snapshot/architecture-score.json).

### Latest architecture checkpoint - Native Journal Proof (ADR 051)

Round 1 / Phase 4 **BLOCKED**. Reconstructed native observation history; reject wrong event state, projection, quarantine, malformed event and unbound migration history; exclusive receipt output protects input DB and candidate. 354 Python/SQLite tests; 23/37 requested gates passed, 14 unavailable, 0 failed (23/35 foundation). 20/20 historical fixture replays and 28/28 historical mutation tests (not current binary). Source `460d372bb5b346abb780f6be55aa80f9e78a0dc1e59b70a354e58e2a637c29da`. Rust, Cargo, migrations and rubric unchanged. [Report](docs/ARCHITECTURE_JOURNAL_PROOF_REPORT.md), [CI receipt](.audit/foundation-journal-proof/final-ci-retry/results.json), [score](.audit/foundation-journal-proof/architecture-score.json).


### ADR 056 — Trusted single-step registry (candidate)

377 component tests, 23/37 gates passed, 14 unavailable, 0 failed. Source `fcbc3704d051a32a7b9faaaae8d29f10a5a0536e31e0bcb5ea3dedeee7a26e2c`. Migration V9 adds immutable approval and role routes, blocks legacy execution on approved task version. 14 new SQL tests and 20 historical replays pass; 6 new Rust tests unexecuted. No plan dispatch, live engine or release acceptance. See [runbook](docs/TRUSTED_SINGLE_STEP.md) and [report](docs/TRUSTED_SINGLE_STEP_REPORT.md).
