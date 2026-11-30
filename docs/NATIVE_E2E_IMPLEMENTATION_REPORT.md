# Báo cáo thực thi Native E2E — Rust Agent Harness

Ngày: **28/11/2026 (Asia/Bangkok)**. Phiên bản workspace: **0.2.1**, implementation candidate. Không phát hành hoặc thay version của public DTO.

## Kết luận và phạm vi

Đã xây dựng luồng **controlled native fixture** xuyên suốt durable ownership, process supervision, crash reconciliation, accounting và verification độc lập. Builder và checker là process thật; candidate là bytes thật trên filesystem; state, claims, receipt artifacts, usage và decision được lưu SQLite. Đây là bước triển khai sau G0, có build và kiểm thử local, không chỉ là đề xuất kiến trúc.

**Toàn bộ kế hoạch native/live chưa đạt nghiệm thu.** Live Codex, attested sandbox, socket conformance, Windows/macOS native backend, continuation thực sự và các benchmark production vẫn có điều kiện chưa hoàn thành. Không gọi bản này production-ready, không mở Round2, không suy fixture pass thành chứng nhận engine hoặc sandbox.

Kế hoạch giữ nguyên 23 work items và acceptance. Phân loại hiện tại: **1 verified ở mức planning validator, 17 implemented_local với phạm vi ghi riêng, 5 blocked**. `implemented_local` không có nghĩa tất cả dependency/gate của item đã đạt. [Machine-readable work items](../planning/native_e2e_work_items.json) và [kế hoạch gốc](NATIVE_E2E_IMPLEMENTATION_PLAN.md) là nguồn đối chiếu.

## 1. Nguồn và khả năng tái lập

Input chính là `rust-agent-harness-native-e2e-g0-plan-and-ci-hardening.zip`, **2,151,548 bytes**, SHA-256 `559c659335ab34e973aa367d2a45655bc3b8dd6a1b41a30cdd94b7fc65ba2d68`. Archive được giải nén vào cây riêng; baseline được giữ. Không có Git remote hoặc remote CI receipt của source mới. Không tạo/push repository, merge hoặc deploy.

Dùng toolchain Rust/Cargo 1.100.0 và cargo-deny0.22.1 đã cache; Cargo.lock được giữ locked/offline. Baseline G0 đã chạy local 23/23 gate trước chỉnh sửa: [baseline receipt](../.audit/native-implementation/baseline-ci/results.json). Receipt baseline chỉ chứng minh input trước triển khai.

Source fingerprint bao gồm source/tests, script, migration, fixtures, planning, agent instructions, dependency manifests/notices và workflow; loại prose/status/receipt để tránh tự tham chiếu. Mỗi gate cuối và fault matrix lưu hash trước/sau. Source ZIP có MANIFEST riêng cho toàn bộ file đóng gói.

## 2. Kiến trúc và quyền

Giữ năm crate; domain không import Tokio/SQLite/OS. Application sở hữu các port use-case `NativeJournal`, `ProcessSupervisor`, `NativeStages` cùng `NativeRunExecutor`/`NativeReconciler`. Adapter chia theo IO, Linux process, sandbox, transport, snapshot, checker và transaction journal/continuation/accounting. Chi tiết quyết định ở [ADR033–037](ADR.md).

### Durable ownership

Hydration của run/attempt giữ mọi attempt/verifier identity đã dùng, exact execution scope, epoch, revision và fence. VerificationOwner riêng gắn candidate/contract/verifier; ownerless API không thể bypass owner đã hydrate. Read snapshot/hydration không tạo quyền spawn.

`NativeDispatchPermit` chỉ được tạo từ claim mới đã commit; permit không Clone/Deserialize. Intent lưu request/workspace/profile/model/session binding trước side effect. Duplicate/replay/stale policy/fence bị từ chối. Crash hoặc mất ACK không cho phép tạo permit thứ hai.

### Journal và terminal proof

Migration 0007 thêm native_operations/native_observations/continuation grants và guards; migrations 0001–0006 giữ nguyên bytes. Observation append-only và observation ID idempotent; exact replay không ghi charge/event lần hai. Receipt process canonical/redacted ≤64KiB được hash và lưu bytes trong immutable artifacts cùng observation/projection/event trong một transaction.

Terminal cần **receipt exit gốc + teardown được xác nhận + effect đã đối chiếu + usage đầy đủ + không quarantine**. Chỉ inventory process đã dừng không đủ thay receipt bị mất. Known usage được giữ ngay cả khi chưa terminal; budget không tự release vì thiếu thông tin.

### Process supervision

Linux backend dùng explicit executable/argv/cwd/environment, executable hash và request digest; không ghép shell từ request. IO có bound, deadline/cancel, TERM→KILL và RAII cleanup. Identity gồm boot ID, PID namespace inode, PID/group và start ticks. Kiểm namespace trước khi tra PID để không nhận nhầm process cùng số PID ở namespace khác.

ControlledFixture chỉ allowlist executable fixture tin cậy và kiểm owned process group. Nó không phải ranh giới bảo mật cho chương trình ác ý. Restricted profile có bubblewrap allowlists và environment tách riêng; capability thất bại thì không spawn fallback. Teardown scope phân biệt process group với isolated PID namespace; crash inventory chưa chứng minh được inner namespace thì giữ Unknown.

### Snapshot, checker và independent oracle

Collector đọc pinned Git commit/tree bằng raw object/blob, không checkout hook/filter hoặc dùng chung writable Git metadata. Giới hạn file/bytes/entries/depth; từ chối symlink/submodule/hardlink/special file và đường dẫn không an toàn. Freeze sang thư mục mới; serialized manifest, stored hash và actual bytes phải đồng nhất.

Checker là subprocess riêng, script tin cậy ở ngoài builder tree; không import code do Builder tạo. Contract fixture là exact bytes `42\n` tại `value.txt`. Collector đối chiếu invocation, owner, candidate/contract, exact coverage, checker identity, actual file hash, exit semantics và process receipt trước khi ghi decision. Fail/missing không accepted; malformed checker giữ incomplete/quarantine.

`scripts/verify_native_run.py` là verifier Python riêng đọc DB read-only trong snapshot. Nó không import application, không tin summary CLI hoặc SQL view như nguồn chân lý. Nó recompute manifest/artifact/receipt/effect/contract hashes, đọc candidate bytes, kiểm claim/ownership/observation/terminal/decision/coverage và tính accounting độc lập. Phạm vi oracle là protocol/contract fixture cụ thể; không chứng nhận mọi chương trình hoặc compiler. Oracle chưa lưu/reconstruct full executable/argv/request preimage hoặc Git base objects; request được bind bằng digest. Receipt nhất quán không phải attestation độc lập rằng OS process đã chạy trong quá khứ. Runtime được tin cậy và các real-process tests chịu nghĩa vụ đó; oracle không chống một bên có toàn quyền viết lại đồng thời DB, artifacts và toàn bộ nguồn tin cậy.

### Accounting và continuation

Partial counters giữ high-water theo component; thiếu input/output không thành0. Terminal cần exact engine/session/auth/project/epoch và counters đủ; duplicate receipt không double-charge. Reservation giữ max(reserved, known usage) khi chưa rõ; fixture/checker trusted non-LLM có nguồn explicit unmetered nên0 không phải token provider suy đoán.

ContinuationGrant gắn engine/model/workspace/policy/session/expiry, chỉ claim một lần và có negative tests. **Chưa nối grant sang engine resume thực hoặc chuyển accounting owner**; không tuyên bố đã chứng minh monotonic live resume.

### Local controller

Controller lấy singleton file lock trước mở DB, canonicalize/private permission và từ chối symlink/hardlink. Channel Linux dùng SO_PEERCRED cùng euid, HMAC-SHA256 challenge/nonce và binding request/response; không truyền raw token. Chỉ expose typed capabilities/status/inventory/run-fixture; client không chọn principal/argv/engine.

Job sống trong controller dù client ngắt; ACK sau durable intent chỉ là submitted. Default controller read-only; fixture execution cần opt-in. Restart không tự dispatch lại. Transport bị AF_UNIX EPERM ở host này nên các test socket vẫn là gate chưa được chạy đủ; unit tests không thay thế conformance đó.

## 3. Những lỗi cụ thể đã phát hiện và sửa trong triển khai

1. WAL startup trên database mới có thể trả Busy khi nhiều creator đồng thời bật journal mode. Thêm bounded retry chỉ cho cấu hình idempotent, không replay transaction nghiệp vụ.
2. QA unmetered receipt từng cập nhật verification row khi còn Running, xung đột immutable lifecycle trigger. Giữ observation trong journal; settlement final diễn ra ở commit có thẩm quyền.
3. PID/start/boot không đủ khi controller và child có namespace khác nhau. Thêm namespace inode vào identity, canonical request/receipt bindings và parser; identity cũ thiếu namespace bị từ chối.
4. Lưu hash receipt mà không có preimage không đủ cho independent verification. Lưu canonical redacted bytes nguyên tử trong artifacts; thêm SQL guard và corruption tests.
5. Inventory-only recovery từng có khả năng terminal sau khi bổ sung effect/usage dù exit receipt gốc mất. Đóng đường này cả Rust và SQL; vẫn giữ known usage/budget qua reopen.
6. Ownerless domain decision, checker coverage/actual-hash, frozen identity serialization và resource-limit edge cases được siết bằng negative tests.
7. Oracle ban đầu chưa kiểm đủ schema version, reservation/event amount, QA revision và settlement/step projections. Review chéo đã tái hiện sáu corruption omissions trên bản DB trong RAM; revision3 bổ sung event replay và7 regressions,26/26 đạt. Đây không phải runtime SQL bypass.
8. Fault matrix đầu tiên đạt19/20 và phát hiện CLI reconcile có thể quarantine lại process đã chứng minh dừng. Guard mới chỉ quarantine khi chưa có teardown proof; lần chạy source mới đạt 20/20. DB thất bại cũ được giữ Unknown, không chỉnh sửa để biến thành pass.
9. Immediate flock release assertion có thể thấy descriptor còn được child fork giữ trước exec. Test chờ có bound chỉ khi WouldBlock; không biến Busy thành success hoặc nới singleton runtime.

Các failed trial/receipt development được giữ, không ghi đè. Một lần oracle corruption setup bị SQLite CHECK chặn trước oracle; fixture injection đã sửa để giữ đúng byte_count và đi tới hash check, rồi chạy lại ở revision2. Đây là sửa test setup, không giả vờ production từng pass case đó.

## 4. Bằng chứng kiểm chứng

Các kết quả cuối toàn workspace, native gates, fault matrix và benchmark nằm trong mục8 của báo cáo này. Kết quả scoped development có thể khác source cuối và được giữ để truy nguyên, không cộng chồng thành số test hiện hành.

- Hai process khởi tạo DB mới: [six-round receipt](../.audit/native-implementation/fresh-db-two-processes-final/receipt.json).
- Native journal / receipt preimages / migration / backup / E2E: [integration receipt](../.audit/native-implementation/process-receipt-preimages-integration/receipt.json).
- Independent oracle development revision3: [26-case results](../.audit/native-implementation/oracle-development/revision-3/test-results.json). Revision2 19-case và lần lỗi setup trước đó vẫn được giữ.
- Supervisor/controller: [scoped receipt](../.audit/native-controller/scoped-validation/results.json); [lock-race follow-up](../.audit/native-controller/lock-race-validation/result.json).
- Socket conformance bị môi trường chặn: [retained output](../.audit/native-controller/socket-conformance-unavailable.txt).

Kết quả chỉ thuộc OS/toolchain/binary/source ghi trong receipt. Ignored test helper được parent test gọi phải phân biệt với socket test chưa chạy; không tính ignored là pass.

## 5. Các gate còn chặn nghiệm thu toàn bộ

| Gate | Mã hiện có | Bằng chứng hoặc implementation còn thiếu |
|---|---|---|
| Restricted isolation | Bubblewrap backend, capability probe, deny-on-unavailable | Kernel/environment từ chối setup; cần run escape, descendant, credentials/DB/socket denial trên host phù hợp |
| Live Codex | Executable/version/help pin, launch plan, strict offline decoder | Scoped auth transport, restricted egress, actual capture auth/quota/error/cancel/terminal usage; chưa inference |
| Controller transport | Singleton lock, HMAC peer auth, typed CLI daemon/client, disconnect-safe job | AF_UNIX EPERM; cần real socket/replay/timeout/crash conformance |
| Crash completion / resume | Conservative inventory, quarantine, immutable observation, continuation grant | Missing effect/usage không thể tự tái tạo; chưa resumed process + accounting transfer |
| Windows/macOS | Explicit unavailable native profiles, portable core workflow | Native Job Objects/process-containment adapters và receipts thực trên hai OS |
| Native/live performance | Retained native observation + compiled synthetic comparator | Không có native G0 baseline, allocator profile hoặc live cost; ≤3% toàn hệ thống chưa thể chứng nhận |
| Release | Evidence inventory và scope rõ | Same-commit remote CI, các gate trên, review phát hành có thẩm quyền |

Read-only probe local đã thấy Codex `0.172.0-alpha.2`; executable SHA-256 `b8c20a7af7f4608bd02dea61981fa42de10e49101ae19bfa9bff1ed6bc400ec0`, help SHA-256 `34ddfe0641ace4caaad89106468d9121bfa81978990eba230dc810985d00310d`. Đây không phải chứng nhận engine. Môi trường có bubblewrap nhưng từ chối NETLINK_ROUTE/namespace setup, không có cgroup hỗ trợ containment; AF_UNIX creation cũng bị EPERM. Không dùng syscall/bypass hoặc sandbox giả để gỡ gate.

## 6. Runbook hoàn tất trên môi trường phù hợp

1. Pin cùng source archive/commit và toolchain; chạy core CI ba OS, giữ SHA/runID/logs. Native Linux gate chạy trên host thực có AF_UNIX và isolation; không lấy metadata cài đặt làm conformance.
2. Chạy `native probe`; chỉ activate restricted backend sau khi capability và các escape/secret-access tests đạt. Live engine giữ disabled đến khi auth transport/egress được thiết kế và kiểm chứng trong boundary đó.
3. Chạy oracle negatives và predeclared fault matrix trong thư mục mới. Reconcile chỉ giữ trạng thái đã chứng minh; không reset claim, sửa ledger hoặc tự set accepted để làm test xanh.
4. Nối live capture/terminal accounting và continuation successor dưới cùng budget/session fence; chạy mất ACK, policy/model/workspace rotation và replay/reopen negatives.
5. Bổ sung Windows/macOS native backend phù hợp, triển khai conformance theo capability thật. Native unsupported vẫn unavailable; core pass không suy thành native support.
6. Pin native comparator/workload/hardware, chạy AB/BA có cỡ mẫu định trước, tail/RSS/allocator/token/false-completion và retained failures. Chỉ chốt ≤3% trên những metric đã đo đủ; không chọn thêm trial để đổi kết luận.
7. Review final release profile theo acceptance gốc; khi còn một hard gate thiếu, candidate giữ blocked. Không tự triển khai external side effect.

## 7. Rollback và vận hành

Có thể tắt native profiles và vẫn đọc lịch sử; không replay consumed permits. Không sửa bytes migration đã phát hành; dùng forward migration mới nếu schema cần đổi. Development DBv7 có digest cũ không được mở bằng cách thay history; dùng fixture mới và giữ receipt cũ.

Online backup tạo file mới, kiểm DB integrity/FK/history và không ghi đè nguồn. Trước restore production cần đối soát snapshot, writer policy và retained ledger/journal; không copy main DB mà bỏ WAL. Các fixture/root và failure artifacts thuộc bộ thử nghiệm, không dùng làm database vận hành.


## 8. Checkpoint nghiệm thu cuối trên source hiện hành

**Source fingerprint:** `a8b6958365044763c03f2be1cc75a4a57894eaddbac88057a5a0030c4223b362`.  
**Release binary SHA-256:** `a0b0c79fe34dab7a7ea1bb038541f957ca3aa493f3449bed7e644fe75748edca`.  
Toolchain: Rust/Cargo 1.100.0, Python 3.13.5 cho CI, Git 2.56.1, Linux 6.18.57 x86_64/glibc2.41. Source/binary giữ nguyên trong các gate và benchmark cuối.

| Nhóm | Kết quả quan sát | Receipt |
|---|---|---|
| Full local gate runner | **26 passed / 0 failed / 3 unavailable**, exit1 vì required capabilities chưa có; all_requested_gates_passed=false | [CI cuối](../.audit/native-implementation/final-ci-optimized/results.json) |
| Rust workspace | **199 passed,0 failed,9 ignored** | [Rust output](../.audit/native-implementation/final-ci-optimized/tests.txt) |
| Python | **188 core +26 oracle =214 passed** | [CI receipts](../.audit/native-implementation/final-ci-optimized/results.json) |
| Native fault matrix | **20/20**,0 false acceptance quan sát; không tạo thêm claim/attempt/effect; reconcile idempotent | [20 retained cases](../.audit/native-implementation/final-ci-optimized/native-faults/results.json) |
| Release build | Passed, source hash trước/sau giống nhau | [Build receipt](../.audit/native-implementation/release-build-optimized.json) |
| Supply chain | Passed trên cached advisory snapshot; không refresh | [Raw cargo-deny](../.audit/native-implementation/final-ci-optimized/supply_chain.txt) |
| Daemon unavailable behavior | CLI exit3 trước khi tạo DB/control directory/fixture; receipt trước tối ưu SQL | [Zero-creation refusal](../.audit/native-implementation/daemon-unavailable-check/result.json) |
| Compiled ≤3% regression | **FAILED** trên source hiện hành | [Fixed comparison](../.audit/native-implementation/benchmark_cli_optimized.json) |
| Native measurement |64 measured +16 warmup đều verified;0 error trong sample; production_benchmark_passed=false | [Native measurements](../.audit/native-implementation/native-benchmark-final/results.json) |

Trong9 ignored Rust cases,3 là child helper được parent test gọi;5 socket conformance cases cùng1 helper còn unavailable vì AF_UNIX. Không tính ignored hoặc unavailable thành pass. Cached advisory commit `c5279d0b0c9e8b70df666eb6d1edbabcfd1176bd`, timestamp `2026-11-27T11:35:42+01:00`; không coi cached pass là đã refresh toàn bộ advisories.

### Tối ưu và kết quả regression giữ nguyên ngưỡng

Lần đầu trên native candidate chưa cache SQL có1W throughput−9.54%, p50+10.55%, p99+36.96%;4W p50+7.90%, nên fail. [Lần không đạt đầu](../.audit/native-implementation/benchmark_cli.json) được giữ toàn bộ.

Đã sửa đúng một nhóm hot statements:9 câu SQL dùng bounded prepared-statement cache trên connection hiện hữu. Cache chỉ giữ compiled handle; parameters/results/policy/authority luôn được bind/đọc lại trong transaction. Giữ nguyên SQL predicates, FK, migration digest, WAL/FULL, CAS, admission và acceptance. [Rationale + regression verification](../.audit/native-implementation/sqlite-statement-cache/receipt.json).

Lần đo source mới dùng cùng6 paired AB/BA trials×200 operations mỗi binary ở1/4 workers:1,200 samples mỗi bản/mỗi cấu hình,4,800 measured operations tổng. Baseline release binary khớp receipt lịch sử;62Rust build inputs khớp G0 archive. Warmup loại migration execution khỏi thời gian đo; mỗi operation vẫn bao gồm demo và process status mở DB lại. [Comparator provenance](../.audit/native-implementation/comparator-provenance.json), [predeclared plan mới](../.audit/native-implementation/benchmark-plan-optimized.json).

| Workers | Metric | G0 baseline | Candidate cuối | Delta | Kết luận |
|---|---|---:|---:|---:|---|
| 1 | Throughput (ops/s) | 59.786 | 55.815 | -6.64% | FAIL >3% |
| 1 | p50 (ms) | 15.917 | 17.427 | +9.49% | FAIL >3% |
| 1 | p95 (ms) | 20.946 | 21.809 | +4.12% | FAIL >3% |
| 1 | p99 (ms) | 31.386 | 31.110 | -0.88% | Trong ngưỡng đã đo |
| 1 | Median peak child RSS (MiB) | 15.000 | 15.000 | +0.00% | Trong ngưỡng đã đo |
| 4 | Throughput (ops/s) | 140.238 | 135.854 | -3.13% | FAIL >3% |
| 4 | p50 (ms) | 17.995 | 20.012 | +11.21% | FAIL >3% |
| 4 | p95 (ms) | 78.737 | 74.340 | -5.58% | Trong ngưỡng đã đo |
| 4 | p99 (ms) | 194.364 | 164.075 | -15.58% | Trong ngưỡng đã đo |
| 4 | Median peak child RSS (MiB) | 15.125 | 15.125 | +0.00% | Trong ngưỡng đã đo |

**Không đạt gate ≤3%.** Không lấy p95/p99 tốt hơn ở một cấu hình hoặc RSS không tăng để che throughput/p50 vượt ngưỡng. Hai đợt đo là hai implementation khác nhau, không cộng/chọn trial lại để đổi kết luận. Đây là compiled synthetic compatibility path; không chứng minh native/live performance.

Diagnostic20 AB/BA pairs với `engines` và `--version` không mở DB cho chênh lệch nhỏ và trái dấu; không đủ cơ sở quy regression cho Clap. Cả demo và reopen chậm hơn, phù hợp với giả thuyết cold SQLite/schema/check work tăng; đây là suy luận, chưa phải causal profile. [Diagnostic](../.audit/native-controller/cli-startup-diagnostic/result.json), [phase decomposition](../.audit/native-controller/cli-startup-diagnostic/benchmark-decomposition.json). Không bỏ validation để ép gate đạt.

### Native fixture measurement riêng

4 trials×8 operations mỗi mức concurrency, thêm1 warmup trial mỗi mức. Tất cả80 run có independent oracle;64 run được tính thống kê. Latency gồm CLI setup +native work, throughput còn gồm chạy oracle. Mỗi operation dùng database/root mới; số này không so sánh trực tiếp với compiled synthetic shared-DB workload ở trên.

| Workers | Measured ops | Median ops/s có oracle | p50ms | p95 ms | p99ms | Max sampled tree RSS/operation (MiB) | Errors |
|---|---:|---:|---:|---:|---:|---:|---:|
| 1 | 32 | 4.737 | 160.431 | 169.472 | 178.468 | 8.78 | 0 |
| 4 | 32 | 15.719 | 191.934 | 211.571 | 214.160 | 8.83 | 0 |

0 false completion trong64 measured runs không chứng minh xác suất lỗi bằng0. Mỗi cấu hình chỉ32 samples của cùng fixture; Wilson interval95% mang tính mô tả là0..10.72%, và samples có tương quan. RSS lấy mẫu mỗi5 ms có thể bỏ lỡ peak, không phải Rust allocator profile hoặc tổng memory của4 worker. Fixture không gọi model; explicit token usage0 không được suy thành provider billing/monetary cost0.

### Kết luận gate

Mã và local evidence được giao dưới dạng **implementation candidate**. Runtime/correctness phần chạy được đã đạt, nhưng required capabilities còn unavailable và regression gate còn fail. Không gỡ hard cap, không chốt production, không mở Round2. [Machine-readable adjudication](../.audit/native-implementation/final-summary.json) giữ `production_accepted=false` và cả nhóm failed/unavailable.
