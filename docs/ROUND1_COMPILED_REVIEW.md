# Review vòng 1 — compiled architecture continuation

**Chốt ngày 28/11/2026, Asia/Bangkok. Candidate 0.2.1.**

**20/20 gate local đạt; 113 test Rust và 174 test Python đạt. Benchmark release tổng hợp 19.200 thao tác đạt ngưỡng hồi quy tối đa 3% trên các chỉ số đã đo. Round 1 vẫn ở Phase 4; chưa nghiệm thu toàn hệ thống hoặc chuyển Round 2.**

Lõi đã được sửa, biên dịch và kiểm chứng trên Linux. Execution/checker vẫn synthetic; native supervisor, đối soát effect chưa rõ kết quả, live engine, CI ba hệ điều hành và allocator profile chưa có bằng chứng. Review này không gán điểm “hoàn hảo” cho các phần chưa hiện thực.

## 1. Nguồn và lịch sử

Nguồn đầu vào là Maintenance Candidate v0.2.1, SHA-256 `956348af10f76d40db3fb3a9c7474c7e6c796baba3ff512a0a68357c0c785e5a`. Đã kiểm 240/240 bản ghi manifest trên bản giải nén bất biến. Baseline gốc và các vòng trước được giữ trong [trạng thái vòng lặp](../.audit/REFACTOR_LOOP_STATE.md).

Một pin nội bộ `harness-domain = "=0.2.0"` trong workspace 0.2.1 khiến Cargo không build được dù guard cũ báo đạt. Sau sửa pin qua workspace inheritance và chuẩn hóa format, 91 test Rust có sẵn đều đạt trước thay đổi semantic mới. Lần chốt có thêm 22 test Rust và 39 test Python. [Receipt sửa build](../.audit/round-1-compiled/repair/build-repair-checks.json).

Không thêm dependency; `Cargo.lock` và migrations 0001–0005 giữ nguyên byte. Chỉ thêm migration forward 0006. [Đối chiếu lịch sử](../.audit/round-1-compiled/historical_integrity.json). Không có Git remote/commit được cung cấp, nên không có tuyên bố remote CI hoặc phát hành GitHub.

## 2. Thay đổi kiến trúc đã hoàn thành

### Ownership trong domain

`ExecutionOwner` giữ scope và epoch bằng trường private. `WorkflowRun::bind_attempt` chỉ bind attempt Prepared vào run Running; kiểm scope, epoch dự kiến, owner hiện hành và mọi AttemptId từng bind trước khi đổi state. Epoch tăng có kiểm overflow. Freeze candidate và record failure yêu cầu đúng owner. Repair xóa owner hiện tại nhưng giữ lịch sử AttemptId/epoch.

Test mới kiểm owner cũ, sai scope/epoch, bind trùng và tái dùng AttemptId sau failure/repair. Có 30 invariant tests domain và một compile-fail doctest. Đây là bảo vệ API aggregate domain; `RunExecutor`/SQLite vẫn dùng durable revision/fence và claims riêng, chưa hydrate trực tiếp aggregate này. Không suy test domain thành enforcement trên native process. [Domain](../crates/harness-domain/src/task.rs), [owner](../crates/harness-domain/src/scope.rs), [tests](../crates/harness-domain/tests/invariants.rs).

### Accounting contract thuộc application

Thêm port object-safe `AccountingStore` và `AccountingScope`, `UsageMode`, `UsageSample`, `UsageDelta` trong application. SQLite implement port; adapter protocol reexport type để giữ đường import hiện có. Port không phụ thuộc Tokio/SQLite.

Integration test qua `dyn AccountingStore` kiểm replay, reopen và rollback đồng thời event/baseline/budget khi ghi journal thất bại. Counter vắng vẫn unknown, không tự đổi thành zero. ACK một sample chưa chứng minh usage cuối phiên đầy đủ; live stream chưa nối vào port. [Port](../crates/harness-application/src/accounting.rs), [adapter](../crates/harness-adapters/src/sqlite/accounting.rs), [test](../crates/harness-adapters/tests/accounting_port.rs).

### SQLite có giới hạn nhận việc

`SqliteStore::open_with_capacity` cấu hình số operation đang chạy/chờ, mặc định 64, dùng chung giữa store và clone. Lấy semaphore permit trước `spawn_blocking`; quá capacity trả `StoreError::Busy` trước khi enqueue.

Permit nằm trong blocking closure đến khi operation/connection guard kết thúc. Caller abort/mất ACK không trả slot sớm khi transaction vẫn chạy. Bốn test kiểm saturation, clone, cancellation/lost ACK, rollback và capacity không hợp lệ. Giới hạn áp dụng cho một store và clone; không bao trùm handle/process độc lập. [Hiện thực](../crates/harness-adapters/src/sqlite/mod.rs), [tests](../crates/harness-adapters/src/sqlite/admission_tests.rs).

### Migration 0006 bảo vệ ledger và projections

Migration kiểm lịch sử trước khi cài guard: total/delta đúng với sample trước, baseline khớp ledger, observed budget không thấp hơn usage đã biết, tổng theo attempt/run không overflow. Lịch sử mâu thuẫn làm toàn bộ migration rollback; không tự viết lại dữ liệu để qua kiểm tra.

Trigger kiểm arithmetic khi insert usage rồi cập nhật baseline và observed budget nguyên tử. Counter thiếu giữ NULL. Có guard overflow ở event, attempt, tổng run và lịch sử nhiều attempt. Session mới bắt đầu epoch 0/baseline zero; owner transfer chưa được phép khi chưa có continuation authority. Hai index hỗ trợ tra high-water mark input/output theo session.

18 test Python kiểm SQL trực tiếp, gồm hai writer tranh cùng baseline, replay/replace, counter thiếu, rollback projection và undercharge lịch sử. Ba test Rust dùng migrator thực tế và accounting port kiểm upgrade valid v5, rollback v5 sai và usage sau upgrade. [Migration](../migrations/0006_accounting_invariants.sql), [SQL tests](../scripts/test_accounting_invariants.py), [Rust tests](../crates/harness-adapters/tests/accounting_invariants.rs).

### Giảm tranh writer lock khi startup

Schema hiện hành được kiểm trong transaction đọc DEFERRED, vẫn kiểm version, số bản ghi, từng migration digest và foreign keys. Khi cần migrate, đóng snapshot đọc, lấy IMMEDIATE writer lock rồi đọc lại version/history trước DDL. Kết quả trước writer lock không được dùng làm authority để migrate.

Connection đọc journal mode trước, chỉ yêu cầu đổi WAL khi cần; foreign keys, recursive triggers, synchronous FULL và kiểm WAL cuối vẫn giữ. CLI tuần tự dùng Tokio current-thread; DB I/O vẫn vào blocking worker.

Bảy startup tests kiểm mở dưới writer đang hoạt động, hai starter upgrade, reread sau migration cạnh tranh, digest bị đổi, history/FK lỗi và version không hỗ trợ. Test đồng thời dùng file WAL đã tồn tại; chưa bao phủ hai process cùng tạo file mới hoàn toàn và đổi journal mode. [Startup tests](../crates/harness-adapters/src/sqlite/startup_tests.rs), [CLI](../apps/harness-cli/src/main.rs).

### Guard và receipt gắn với nguồn thật

Version guard kiểm internal dependencies ở normal/dev/build/target, alias và workspace inheritance; lockfile phải nhận đúng package nội bộ. Structure guard từ chối alias không khai báo `package` phù hợp với package tại path. Reviewer tái hiện guard cũ qua nhưng `cargo metadata --offline` lỗi; đã sửa và đưa vào negative tests.

CI hash nguồn trước/sau, gồm Rust, scripts, migrations, configs, workflows, fixtures, examples, references, manifests/lock. Prose/status, audit receipts, cache và MANIFEST được tách khỏi fingerprint thực thi. Hai inventory đầy đủ nằm cạnh receipt. CI fail nếu input đổi trong khi chạy. Receipt phân biệt scan advisory offline với refresh online và ghi snapshot thực dùng. [Version guard](../scripts/check_release_version.py), [CI runner](../scripts/ci.py), [review evidence](../.audit/round-1-compiled/review_evidence.json).

## 3. Kiểm chứng cuối

Nguồn chuẩn là [final local CI receipt](../.audit/round-1-compiled/final-ci/results.json), hoàn tất ngày 28/11/2026 theo Asia/Bangkok. 19 nhóm lệnh và một gate nguồn không đổi đều đạt.

| Nhóm | Kết quả |
|---|---|
| Build debug/release | Đạt, `--workspace --locked`, Rust/Cargo 1.100.0 |
| Formatting / Clippy | Đạt; toàn workspace/all targets với `-D warnings` |
| Rust tests | 113 passed, 0 failed; gồm một compile-fail doctest |
| Python tests | 174 passed, 0 failed |
| Structure / version / notices | Đạt, gồm 22 architecture negatives và 11 version negatives |
| CLI contract / engine catalog | Đạt; không phải live engine conformance |
| Supply chain | Advisories, bans, licenses, sources đạt trên cached snapshot |
| Nguồn trước/sau CI | Cùng SHA-256, không phát hiện input thay đổi |

Một crash helper được đánh dấu ignored ở lượt test thông thường và được hai parent crash tests gọi bằng subprocess. Không tính helper đó là một test độc lập đã pass. [Rust log](../.audit/round-1-compiled/final-ci/tests.txt).

Phân bố Rust: 11 unit admission/startup, 3 migration/accounting invariants, 1 accounting port, 2 crash parent, 28 offline engine, 22 persistence, 3 review regression, 7 authorization, 5 CLI, 30 domain, 1 doctest. Phân bố Python: 25 schema v1, 24 correctness v2, 16 audit v3, 23 verification v4, 25 maintenance v5, 18 accounting v6, 22 architecture, 11 release version, 10 benchmark oracle.

CI source SHA-256: `12d9b2489b2709a2fd9dee3678e70d2459f6c6174850b1d3a3eb1e8953a33f74`. Release build-input SHA-256: `2ae0861f16fc16f116bc5c6e6efc6c8256099ba2ab294f6a418d4703265ee6f3`. Hai hash có phạm vi khác nhau; release receipt và benchmark dùng cùng build inventory. Candidate binary SHA-256: `7080e1fe2c2a76c1fd4152398a4a5567cf95723dc537719930bff9470e637b62`. [Release receipt](../.audit/round-1-compiled/release-build.json).

`cargo-deny 0.22.1` dùng advisory snapshot commit `c5279d0b0c9e8b70df666eb6d1edbabcfd1176bd`, commit time `2026-11-27T11:35:42+01:00`, worktree sạch trước/sau. Không refresh advisory qua Internet trong lượt offline. Chưa có remote CI run ID/commit được xác nhận.

## 4. Benchmark release

### Phạm vi và phương pháp

Mỗi operation chạy binary Rust thực: CLI `demo --scenario pass`, rồi process `status` riêng để reopen. Authorization/persistence/SQLite là code thực; execution/checker synthetic. Oracle kiểm accepted, charged 120, identity và trạng thái reopen; sau trial kiểm integrity/FK, số run/tổng charge. Đây không phải benchmark native/live production.

Comparator là input bất biến cộng đúng một sửa manifest `harness-domain.workspace = true`, vì input gốc không build được. Tất cả Rust source và `Cargo.lock` của comparator giữ nguyên. Không gọi đây là binary của input nguyên trạng. [Provenance](../.audit/round-1-compiled/repair/comparator-preparation.json), [build comparator](../.audit/round-1-compiled/repair/comparator-build.json).

Mỗi cấu hình 1 và 4 workers dùng 24 cặp trial AB/BA cân bằng, 200 operation đo/trial, một warmup không tính latency, DB mới dùng chung trong từng trial. Tổng 19.200 operation đo, 4.800 cho mỗi cặp version/worker. Throughput là median qua trial; p50/p95/p99 là nearest-rank trên mọi latency của cùng version/worker. Giữ toàn bộ raw sample. [Báo cáo tổng hợp](../.audit/round-1-compiled/benchmark_cli.json), [harness/oracle](../scripts/benchmark_compare_cli.py).

### Kết quả cuối

| Workers | Chỉ số | Comparator | Candidate | Thay đổi |
|---:|---|---:|---:|---:|
| 1 | Throughput, ops/s | 57.38 | 62.72 | +9.31% |
| 1 | p50, ms | 17.090 | 15.338 | -10.25% |
| 1 | p95, ms | 22.218 | 19.878 | -10.53% |
| 1 | p99, ms | 30.349 | 30.896 | +1.80% |
| 4 | Throughput, ops/s | 94.01 | 143.23 | +52.36% |
| 4 | p50, ms | 26.098 | 17.565 | -32.70% |
| 4 | p95, ms | 117.558 | 77.389 | -34.17% |
| 4 | p99, ms | 241.511 | 179.916 | -25.50% |

Median peak RSS của child process bằng nhau: 15.000 MiB ở 1 worker, 15.125 MiB ở 4 workers. Đây là high-water mark của một child lớn nhất trong trial, gồm warmup; không phải RSS cộng gộp các process hoặc Rust allocator footprint.

**Ngưỡng 3% đạt trên point estimates của các chỉ số đã đo.** p99 một worker vẫn tăng 1.80%, không phải mọi chỉ số đều cải thiện. Không có confidence interval, kiểm định non-inferiority hoặc chứng minh hiệu quả trên mọi máy/workload. Tail vẫn biến động giữa các trial. Candidate gồm nhiều thay đổi nên không quy toàn bộ mức tăng throughput cho riêng một tối ưu.

### Giữ đầy đủ những lần đo chưa đạt

1. [Lần đầu](../.audit/round-1-compiled/benchmark_cli_initial.json), trước sửa startup: 6 cặp/cấu hình; 4-worker p95 +3.56%, p99 +20.16%, không đạt.
2. [Sau sửa startup, 6 cặp đầu](../.audit/round-1-compiled/benchmark_cli_after_startup.json): bốn worker cải thiện; p99 một worker +4.52%, vẫn không đạt.
3. Trước khi chạy thêm, ghi [kế hoạch xác nhận](../.audit/round-1-compiled/benchmark_confirmation_plan.json): cố định nguồn/binary/harness; chạy đúng một extension 18 cặp; gộp tất cả 6+18, không bỏ sample/trial; dừng sau extension dù đạt hay không. [Raw extension](../.audit/round-1-compiled/benchmark_cli_confirmation.json) giữ nguyên.
4. [Script tổng hợp](../.audit/round-1-compiled/aggregate_cli.py) kiểm hash kế hoạch/receipt, input identity và số mẫu trước khi gộp. Bảng cuối dùng đủ 24 cặp; không chạy lại cho tới khi đạt. Binary cũ trước sửa startup được giữ riêng, không trộn vào số liệu binary mới.

Reviewer riêng đã tính lại tất cả thống kê; xác nhận raw rows bằng đúng phép nối hai nguồn, sample không bị loại, AB/BA cân bằng và mọi hash khớp. Kết luận chỉ là point gate 3% trong phạm vi đã đo.

## 5. Review và giới hạn nghiệm thu

Ba model-agent thực hiện Builder/Reviewer trên các phần khác nhau. Review tìm ra lỗi pin build, alias false pass, thiếu examples trong fingerprint, thiếu Rust migrator evidence và hồi quy tail. Các phát hiện đã được sửa hoặc giữ giới hạn trong receipt. Đây là review chéo của model-agent, không phải review con người độc lập hay chứng nhận bên thứ ba. [Chi tiết](../.audit/round-1-compiled/review_evidence.json).

| Gate còn mở | Bằng chứng cần có để đóng |
|---|---|
| Domain/runtime ownership thống nhất | Hydrate aggregate từ durable state; owner/epoch xuyên application, DB và dispatch; QA owner domain riêng |
| Native supervisor/isolation | Durable claim trước effect, spawn/cancel/process-tree cleanup, sandbox/FS boundary, crash evidence trên process thật |
| Claimed-unknown reconciliation | Process/effect đã rõ, usage đủ, quyền retry hợp lệ; không tự đổi unknown thành failed để chạy lại |
| Usage completeness/continuation | Terminal usage proof, session resume/cancellation, continuation authority; nối accounting port vào live stream |
| Real candidate/checker | Immutable repository snapshot, checker thật, evidence binding và acceptance end-to-end |
| Live engine conformance | Capture/version/auth/quota/cancellation thực cho engine được hỗ trợ |
| Đa nền tảng/delivery | Remote CI Ubuntu/Windows/macOS cùng commit; delivery broker/daemon/UI theo roadmap |
| Hiệu năng toàn đường chạy | Workload native/live và allocator profile; hiện chỉ có CLI synthetic trong phạm vi nêu trên |

Hard cap tương ứng vẫn giữ. Không chuyển Phase 5/round tiếp theo hoặc nâng điểm rubric bằng số test/benchmark local. Trạng thái chính thức: **Round 1 / Phase 4 — local mechanical gates PASS, scoped performance PASS, full-system acceptance BLOCKED.**

## 6. Tái chạy và bàn giao

Với Rust 1.100.0, Python và C toolchain cho bundled SQLite:

```sh
python scripts/ci.py --output-dir ci-results --with-supply-chain
cargo build --release --workspace --locked
```

Chỉ dùng `--offline` khi cache dependency/advisory đã hợp lệ. Scan có mạng không mặc nhiên tái tạo đúng snapshot của receipt này; đối chiếu snapshot ở lần chạy mới.

Benchmark cần hai source/build release riêng. Comparator dùng input và manifest repair đã ghi; không trỏ hai binary về cùng candidate:

```sh
python scripts/benchmark_compare_cli.py \
  --baseline-binary /path/to/comparator/target/release/harness \
  --baseline-root /path/to/comparator \
  --candidate-binary /path/to/candidate/target/release/harness \
  --candidate-root /path/to/candidate \
  --baseline-note "Maintenance input plus only documented manifest repair" \
  --operations 200 --trials 24 --output benchmark-repeat.json
```

Gói chứa source, tests, docs, receipt hiện hành/lịch sử, raw benchmark, [patch so với input](../.audit/round-1-compiled/source_changes.patch) và [MANIFEST](../MANIFEST.json). Patch gồm cả format từ `cargo fmt`; phần semantic mô tả ở mục 2. Không kèm build target, binary, bytecode cache hoặc DB tạm. Manifest hash mọi file bàn giao ngoại trừ chính nó để tránh vòng tự tham chiếu.
