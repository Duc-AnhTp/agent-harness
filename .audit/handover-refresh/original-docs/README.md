# Rust Agent Harness

**Latest checkpoint — Role orchestration first slice (ADR 055): BLOCKED; Rust source uncompiled.** Two read-only CLI commands validate operator role routes, prepare structured planning context and export a non-authorizing step handoff. No change to live execution, durable authority, dependencies, migration or rubric. CI 362 component tests, 23/37 gates passed, 14 unavailable, 0 failed. 14 new Rust tests not run. See [operator workflow](docs/ROLE_ORCHESTRATION.md), [report](docs/ROLE_ORCHESTRATION_REPORT.md), [receipt](.audit/role-orchestration/current-ci/results.json).

**Historical checkpoint — Functional MVP integration (ADR 054): BLOCKED, Rust repair uncompiled.** Shared read-only Git/Codex probe deadline defect analyzed; Linux OS mechanism reproduced retained pipe and late effect, proposed bounded capture/owned cleanup and four new Rust regression tests. Current component CI: 362/362 tests, 23/37 requested gates pass, 14 unavailable, 0 failed; source `0a8b297b7db36c4cdfea6fdc8220fb21301d68a53df6c7c2784f68ec19fbc6df`. Four new Rust tests not run. Live engine, native faults/controller, benchmark and independent review remain blocked; 0/16 fully accepted, 6 partial, 10 blocked. See [report](docs/FUNCTIONAL_MVP_INTEGRATION_REPORT.md), [CI receipt](.audit/functional-mvp/final-ci-retry/results.json).

**Historical checkpoint — Runtime Integration (ADR 053): BLOCKED.** Three actual Linux signal defects reproduced and fixed; 19/19 guardian/component-integration tests (exact embedded Builder/Checker on pinned disposable Git input; real test-controller crash + SQLite v8 committed/uncommitted observation). Full CI 362/362 component tests, 23/37 requested gates passed, 14 unavailable, 0 failed; source `cf598c8c61cefeead4bedb95c427c8678b39394d14430da00e8afcf1b65ab008`. Rust/Cargo, native binary, restricted isolation, live engine, benchmark and independent authorized review remain blocked. 0/16 fully accepted, 6 partial, 10 blocked. See [report](docs/RUNTIME_INTEGRATION_REPORT.md), [release runbook](docs/RELEASE_CLOSURE_RUNBOOK.md), [receipt](.audit/runtime-integration/final-ci-retry/results.json).


**Historical checkpoint - Release Closure (ADR 052): BLOCKED.** 20/20 historical SQLite backup/restore and v7-to-v8 migration roundtrips, unchanged business table hashes and oracle outcomes; WAL committed/uncommitted drill passed. Three real-binary backup/restore regression tests added but not executed. Current CI 354/354 component tests, 23/37 requested gates passed, 14 unavailable, 0 failed; 23/35 foundation. Source `3d79abb8cfddc90b101aa9939fff4981621136ebe5182c6f91a70597c81a69cc`. Rust/Cargo, live engine, performance and external review still blocked. 0/16 release criteria fully accepted, 6 partial, 10 blocked. [Report](docs/RELEASE_CLOSURE_REPORT.md), [operator runbook](docs/RELEASE_CLOSURE_RUNBOOK.md), [current status](.audit/release-closure/release-acceptance-status.json).


**Checkpoint hiện hành — Architecture Foundation Recovery (ADR 047):** guardian bảo toàn exit status và reap descendant, CI pin đúng Rust/Cargo, giữ timeout output và active gate; 313 Python/SQLite tests, 23/35 gate đạt, 12 unavailable, 0 failed trong lượt hoàn tất. Hai lượt CI incomplete giữ nguyên. Rubric 10/6/17, khoảng 4,1364–9,0455, score null; Rust/native/benchmark/independent review chưa nghiệm thu. **BLOCKED.** Xem [báo cáo](docs/ARCHITECTURE_FOUNDATION_RECOVERY_REPORT.md).

**Checkpoint lịch sử — Architecture Excellence continuation (ADR 045–046):** recipe fixture chung cho CLI/controller, reply exit code phân biệt ACK và acceptance, kiểm đúng process capability, named controller cases, binary path/hash và RSS từng trial. 303 Python/SQLite tests; 23/35 gates passed, 12 unavailable, 0 failed; rubric 10/6/17, khoảng 4,1364–9,0455, score null. Chưa build Rust; không nâng acceptance. Xem [báo cáo](docs/ARCHITECTURE_CONTINUATION_REPORT.md).

**Checkpoint lịch sử — Architecture Excellence candidate (ADR 043–044):** receipt encode digest/bytes cùng lúc; backup nguồn read-only; CI evidence v2 và benchmark verifier fail-closed. 296 Python/SQLite tests, 23/35 gates pass, 12 unavailable, 0 failed. First incomplete CI retained; full retry receipt source-bound. Rubric 10 pass/6 partial/17 unverified, khoảng 4,1364–9,0455, score null. Rust build, full faults, benchmark, independent review và remote CI chưa đủ. BLOCKED; xem [report](docs/ARCHITECTURE_EXCELLENCE_REPORT.md).

**Previous architecture foundation strengthening (candidate):** [review rubric](docs/ARCHITECTURE_RUBRIC.md), read-only `status`/`native inspect`, explicit `harness migrate --database <path>`, minimal native workflow/abandonment ports. Old database queries reject migration-required; explicit command startup still migrates where documented. Rust build/test pending; production and native live dispatch remain disabled.

<!-- workspace-version: 0.2.1 -->

**Checkpoint lịch sử — Independent principles audit / governance hardening:** 242 Python/SQLite tests, 20/28 gate đạt, 8 unavailable, 0 failed; 6 guard bypass probes đã bị khóa; 29 boundary tests. Không đổi Rust, Cargo hay migration bytes. CI remote/branch protection chưa xác minh; Rust/native/performance vẫn BLOCKED. Xem [audit 11 nguyên tắc](docs/INDEPENDENT_PRINCIPLES_AUDIT.md) và [quy chuẩn bắt buộc](docs/ENGINEERING_PRINCIPLES.md).

**Checkpoint lịch sử — Architecture foundation refactor candidate:** tách các capability, execution driver, CQS inventory và SQLite module ownership; chưa compile/test Rust hoặc rebenchmark. Tuân thủ [11 nguyên tắc phát triển](docs/ENGINEERING_PRINCIPLES.md) và [báo cáo refactor](docs/ARCHITECTURE_REFACTOR_REPORT.md). Không bật thêm live/native production capability.

**Checkpoint lịch sử — Independent review repair candidate:** migration 0008, guardian controlled Linux, parser `/proc` dạng bytes, fault plan QA và tối ưu migration-history query đã sửa source. **18 gate đạt / 8 unavailable / 0 failed; 212 Python/SQLite tests đạt; 20/20 historical v7 database copies upgrade + oracle pass.** Không có Rust/Cargo để biên dịch lại, 32 actual native fault cases và benchmark mới chưa chạy. Production và Round 2 vẫn BLOCKED. Các số 199 Rust, 214 Python, 20 fault cases phía dưới là **lịch sử của source v7 trước sửa**, không là nghiệm thu source hiện tại. Xem [báo cáo sửa độc lập](docs/INDEPENDENT_REVIEW_REPAIR_REPORT.md) và [receipt mới](.audit/independent-review-fix/final-ci/results.json).

**Native E2E implementation candidate — 0.2.1, Linux controlled fixture. Chưa nghiệm thu production.**

Đã nối durable ownership, SQLite journal, Linux process supervisor, collector snapshot Git, checker subprocess độc lập và accounting thành một luồng chạy tiến trình thật. Luồng này dùng **fixture Python cố định, được tin cậy**, không gọi mô hình và không có chi phí provider. Codex live và sandbox restricted vẫn bị khóa khi thiếu bằng chứng capability.

Kết quả lịch sử:199 Rust +214 Python tests passed,20/20 fault cases passed. Local runner26 passed/3 unavailable; **gate regression≤3% chưa đạt**. Xem [final adjudication](.audit/native-implementation/final-summary.json) và báo cáo để phân biệt correctness, capability và performance.

[Báo cáo thực thi lịch sử](docs/NATIVE_E2E_IMPLEMENTATION_REPORT.md) · [Trạng thái](IMPLEMENTATION_STATUS.md) · [Audit loop](.audit/REFACTOR_LOOP_STATE.md) · [Kế hoạch gốc và acceptance](docs/NATIVE_E2E_IMPLEMENTATION_PLAN.md) · [23 work items](planning/native_e2e_work_items.json).

## Phạm vi đã xây dựng

Giữ modular monolith với năm Cargo crate. Domain giữ `ExecutionOwner` và `VerificationOwner`; application sở hữu các port journal/dispatch/observation/continuation, `ProcessSupervisor`, `ProcessInventory`, Builder/Checker/ReceiptCodec, orchestration và reconciliation; adapters triển khai SQLite, Linux process control, Git collector, checker và local controller. Không giữ transaction khi subprocess đang chạy.

Một run fixture thực hiện authorize → reserve → durable intent → claim một lần → Builder subprocess → receipt và snapshot → QA reservation/claim riêng → checker subprocess → evidence/decision/settlement nguyên tử. Script Python `verify_native_run.py` đọc SQLite ở chế độ chỉ đọc và đối chiếu bytes/hash, không dùng verdict của CLI làm oracle.

| Profile | Trạng thái và giới hạn |
|---|---|
| `controlled-fixture` / `native-checker-controlled` | Có mã và kiểm thử Linux với process thật; chỉ chạy chương trình fixture được allowlist. Process group không phải security sandbox. |
| `restricted-sandbox` / `native-checker-isolated` | Có backend bubblewrap và capability probe; môi trường kiểm chứng hiện tại từ chối namespace/network setup. Fail closed. |
| Codex live | Pin/probe executable, launch plan và decoder có kiểm thử offline; không bật inference khi chưa có sandbox, auth transport, egress và capture conformance. |
| Local controller | Singleton lock, same-user peer authentication, HMAC challenge và typed commands đã xây dựng. AF_UNIX bị môi trường này từ chối; socket conformance chưa được nghiệm thu. |
| Windows/macOS | Profile native trả unsupported/unavailable. CI core có cấu hình ba OS; chưa có remote receipt cho source hiện tại. |

## Build và kiểm chứng

Rust theo `rust-toolchain.toml` (1.100.0), C toolchain để build bundled SQLite, Python 3.11+, Git; controlled fixture hiện yêu cầu Linux và Python ở đường dẫn được kiểm tra.

```sh
python scripts/ci.py --output-dir ci-results --with-supply-chain
python scripts/ci.py --output-dir native-results --native-only --with-native-fixtures
python scripts/ci.py --output-dir full-native-results --native-only --with-native --codex /absolute/path/to/codex
cargo build --release --workspace --locked
```

Mỗi thư mục kết quả native phải mới để giữ nguyên các trial cũ. Thêm `--offline` khi sử dụng cache hợp lệ; receipt sẽ ghi rõ advisory chưa refresh. Full-native gate trả nonzero khi capability bắt buộc unavailable. Core pass không đồng nghĩa toàn bộ native plan hoặc production đã đạt.

## Chạy fixture thật

```sh
cargo run -p harness-cli --locked -- native probe
cargo run -p harness-cli --locked -- native fixture --root /tmp/native-example-new --run native-example
python scripts/verify_native_run.py --database /tmp/native-example-new/state.sqlite3 --run native-example --expect accepted
cargo run -p harness-cli --locked -- native inspect --database /tmp/native-example-new/state.sqlite3 --run native-example
```

`--root` phải chưa tồn tại; lệnh không ghi đè repository/database hiện có. `pass` kiểm tra file `value.txt` có bytes `42\n`; `fail` và `missing` không accepted; `malformed-checker` giữ trạng thái chưa đủ bằng chứng. `native fixture --fault after-claim` cố ý kết thúc process với mã 97; chỉ dùng cho fixture, không dùng dữ liệu thật.

```sh
python scripts/run_native_fault_matrix.py --binary target/debug/harness --output-dir fault-results
python scripts/test_native_oracle.py --binary target/debug/harness --output-dir oracle-results
python scripts/benchmark_native.py --binary target/release/harness --output-dir native-benchmark
```

Daemon trên host hỗ trợ AF_UNIX:

```sh
harness native serve --database /private/directory/controller.sqlite3 --fixture-root /private/directory/new-fixtures
harness native client --database /private/directory/controller.sqlite3 run-fixture --run example --scenario pass
harness native client --database /private/directory/controller.sqlite3 status --run example
```

ACK chỉ xác nhận đã lưu durable intent. Kết quả accepted phải đọc lại và kiểm chứng. Theo ADR 045 (candidate chưa build), `native client` trả 0 cho query thành công hoặc durable submission ACK, 2 cho rejection/unknown/response contract không khớp, 3 cho lỗi transport/parse/capability. Không retry khi ACK unknown; poll status trước. JSON response giữ nguyên các field hiện có. Bỏ `--fixture-root` để chạy controller chỉ đọc. Client không được truyền arbitrary argv, principal hoặc engine. Quá trình phục hồi không tự chạy lại claim đã tiêu thụ.

## Persistence, migration và recovery

- SQLite local file, WAL, FULL, foreign keys và recursive triggers; migration 0001–0006 được giữ nguyên bytes. Migration mới 0007 thêm journal native, observation, continuation grant và các guard.
- Journal phân biệt process, effect và usage. Unknown giữ quarantine và budget; PID biến mất không chứng minh effect hoặc billing đã biết. Receipt gồm boot ID, PID namespace, start ticks, PID/group, request hash và bounded output metadata.
- Receipt redacted được lưu trong `artifacts` cùng observation trong một transaction. Thiếu receipt exit gốc không thể terminal, kể cả inventory xác nhận process đã dừng.
- `harness native reconcile` chỉ inventory và đối soát trạng thái dừng trong phạm vi chứng minh được; không spawn, không tự accept, không suy usage thiếu thành zero.
- `harness native backup --database DB --output NEW_DB` dùng SQLite online backup API, không copy riêng main DB đang có WAL. Destination phải mới; kiểm history/FK/integrity và sync trước khi trả thành công. Restore production vẫn cần quy trình riêng.
- Admission SQLite giữ slot đến khi worker thực sự xong dù caller mất ACK. Native supervisor có admission, bounded logs, deadline/cancel và cleanup. Các giới hạn này không biến fixture thành sandbox cho mã không tin cậy.

## Tài liệu

[Kiến trúc](docs/ARCHITECTURE.md), [ADR](docs/ADR.md), [roadmap](docs/ROADMAP.md), [verification](docs/VERIFICATION.md), [security/recovery](docs/SECURITY_RECOVERY.md), [engine conformance](docs/ENGINE_CONFORMANCE.md), [dependency governance](docs/DEPENDENCY_GOVERNANCE.md).

Các báo cáo `round-1`, `round-1-compiled`, `native-e2e-g0` là lịch sử của source trước. Kết quả hiện hành và phần còn thiếu được chỉ rõ trong báo cáo thực thi; không gộp receipt cũ thành nghiệm thu source mới.


### Historical architecture checkpoint — Foundation Refactor Next

Round 1 / Phase 4 remains **BLOCKED**. ADR 048 separates gate planning and execution, corrects POSIX CI timeout/exit-status ownership, and validates toolchain pin before output creation. Final CI: 321 Python/SQLite tests, 23/35 gates passed, 12 unavailable, 0 failed; source `6de2fe0e500153574b698e51fee0b26efae2e7404f17361a84f0018bb29e9c21`. No Rust, Cargo, dependency, migration or rubric change. 192 simulated gate-plan comparisons, not cross-platform runtime proof. No current Rust build/native fault/benchmark or independent authorized approval. See [report](docs/ARCHITECTURE_FOUNDATION_REFACTOR_NEXT_REPORT.md) and `.audit/foundation-refactor-next/`.


### Historical architecture checkpoint — Native Evidence Contract (ADR 049)

Round 1 / Phase 4 remains **BLOCKED**. Native benchmark separates report validation from measurement and aggregation, binds migration digests to the oracle source, requires matching CLI/oracle identity, outcome and accounting, and retains timeout evidence. Native plan schema v2; historical native results remain historical. Final source `7bccc6224898b01d09faba63a655b4ef43454218d5ccf3acae7ab360b9d66512`. 330 Python/SQLite tests, 23/35 gates passed, 12 unavailable, 0 failed. No Rust/Cargo/migration/rubric changes; no actual current native benchmark, compiled regression or authorized independent review. [Report](docs/ARCHITECTURE_NATIVE_EVIDENCE_REPORT.md), [CI receipt](.audit/foundation-native-evidence/final-ci-reviewed/results.json), [rubric score](.audit/foundation-native-evidence/architecture-score-reviewed.json).


### Latest architecture checkpoint - Frozen Candidate Verifier (ADR 050)

Round 1 / Phase 4 **BLOCKED**. Independent oracle separates pure manifest validation, bounded descriptor-relative hashing and metadata recheck; reproduced FIFO timeout and stale root observation now reject. 341 Python/SQLite tests, 23/37 requested gates passed, 14 unavailable, 0 failed (23/35 foundation). 20/20 historical v7 fixture copies upgraded to v8 retain old/new oracle results; not current native execution. Source `1cfacaf0d3aea212e9c780138497ad3d2976c9d7733b87e94d7fcaf322f8cc6e`. Rust, Cargo, migrations, rubric unchanged. Compiled/native/benchmark and independent review blocked. [Report](docs/ARCHITECTURE_SNAPSHOT_VERIFIER_REPORT.md), [CI receipt](.audit/foundation-snapshot/final-ci/results.json), [score](.audit/foundation-snapshot/architecture-score.json).

### Latest architecture checkpoint - Native Journal Proof (ADR 051)

Round 1 / Phase 4 **BLOCKED**. Reconstructed native observation history; reject wrong event state, projection, quarantine, malformed event and unbound migration history; exclusive receipt output protects input DB and candidate. 354 Python/SQLite tests; 23/37 requested gates passed, 14 unavailable, 0 failed (23/35 foundation). 20/20 historical fixture replays and 28/28 historical mutation tests (not current binary). Source `460d372bb5b346abb780f6be55aa80f9e78a0dc1e59b70a354e58e2a637c29da`. Rust, Cargo, migrations and rubric unchanged. [Report](docs/ARCHITECTURE_JOURNAL_PROOF_REPORT.md), [CI receipt](.audit/foundation-journal-proof/final-ci-retry/results.json), [score](.audit/foundation-journal-proof/architecture-score.json).


## ADR 056 — Trusted single-step planning (candidate)

The new local approval and read-only inspection commands store a one-step plan under the current policy with exact role-route binding. Explicit migration 0009 is required on existing databases. **Approving a task version currently blocks legacy execution; use disposable registered tasks only.** No plan-aware dispatch or live engine yet; Rust integration remains unverified. See [instructions and limits](docs/TRUSTED_SINGLE_STEP.md).
