# Đánh giá độc lập Rust Agent Harness

**Ngày đánh giá:** 28/11/2026, Asia/Bangkok.  
**Đối tượng:** Native E2E implementation candidate 0.2.1, controlled Linux fixture.  
**Kết luận:** Nền tảng kiến trúc đáng tiếp tục phát triển; chưa đủ điều kiện nghiệm thu native end-to-end đầy đủ hoặc production. Giữ Round 1 mở.

## 1. Kết luận điều hành

Dự án đã vượt qua mức một bản thiết kế thuần túy. Có thực thi subprocess thật, intent và claim lưu bền, ownership có revision/fence, collector tạo candidate từ bytes thật, checker riêng và một verifier Python đọc lại SQLite/artifact. Các lớp domain, application và adapters được tách có ý nghĩa. Những điểm đó được xác nhận bằng mã nguồn, kiểm thử chạy lại và các probe trực tiếp trong đợt đánh giá này.

Tuy nhiên, invariants giữa workflow state, native operation và trạng thái tiến trình chưa được khóa kín trên tất cả đường chuyển trạng thái. Đợt review phát hiện hai lỗi chức năng về ownership/recovery, một lỗi inventory trên Linux, một khoảng trống vòng đời khi controller chết, cùng một thiếu sót trong fault coverage. Các phát hiện vẫn xuất hiện khi bộ kiểm thử hiện có pass. Vì vậy, test count chưa đại diện đủ cho độ an toàn của các tổ hợp trạng thái.

Quyết định kỹ thuật đề xuất:

- **Tiếp tục đầu tư:** có. Giữ modular monolith năm crate và các boundary hiện tại.
- **Sử dụng cho thử nghiệm có kiểm soát:** phù hợp với fixture và môi trường đã được nêu rõ.
- **Mở scheduler/retry native tổng quát:** cần đóng IR-01 trước; cần xử lý IR-02 theo guarantee của profile.
- **Chạy code không tin cậy, engine thật, tự động vận hành lâu dài:** chưa đủ điều kiện.
- **Đóng toàn bộ kế hoạch hoặc gọi production ready:** chưa được bằng chứng hỗ trợ.

Không chấm một điểm trung bình để bù trừ các blocker. Một lỗi cho phép hai tiến trình cùng ghi workspace không thể được bù bằng thêm unit tests ở lớp khác.

## 2. Phạm vi và phương pháp độc lập

Đây là một lượt review mới, đối chiếu trực tiếp source với hành vi và tìm phản ví dụ. Ba nhánh rà soát song song tập trung vào storage/ownership, runtime/process, và verification/evidence. Các probe riêng được viết ngoài source tree, liên kết với các crate hiện tại hoặc dùng binary hiện tại. Đây là tính độc lập của phép kiểm tra và bằng chứng; chưa phải chứng nhận của tổ chức kiểm toán bên thứ ba.

Đợt review không sửa production source, migration, acceptance criteria hoặc trạng thái kế hoạch. Không chạy inference trả phí, không publish, không deploy, không lấy lại benchmark cho đến khi có số đẹp hơn. Các subprocess chẩn đoán được giới hạn và đã dọn/reap; chỉ database sao chép dùng cho corruption probes bị thay đổi.

### Danh tính của bản được đánh giá

| Thành phần | Giá trị |
|---|---|
| Source fingerprint | `a8b6958365044763c03f2be1cc75a4a57894eaddbac88057a5a0030c4223b362` |
| Release binary SHA-256 | `a0b0c79fe34dab7a7ea1bb038541f957ca3aa493f3449bed7e644fe75748edca` |
| ZIP đã bàn giao SHA-256 | `3de1c43aef967d03d77670eef03208d5a89aa4145c60541d786f857812dad968` |
| Đối chiếu | Cả 146 input trong source fingerprint khớp source hiện tại và ZIP đã bàn giao |
| Nền tảng kiểm tra | Linux; Rust/Cargo 1.100.0; các giới hạn capability được probe lại |

Source fingerprint bao gồm code, tests, execution instructions, native plan, manifests, migrations, fixtures và tooling; không bao gồm toàn bộ prose hay receipt lịch sử. Nó là định danh nội dung trong phạm vi công bố, không phải chữ ký chứng thực độc lập.

Nguồn: `evidence/identity.json`, `evidence/source_before.json`, `evidence/source_after.json`. Bản source hoàn chỉnh đã bàn giao: [rust-agent-harness-native-implementation-candidate.zip](https://chatgpt.com/library?file_id=libfile_a684491b6c5c81919e47814f1b73b601&account_id=3ccd52ab-a9af-4f07-912c-671ea0eb3cf5).

## 3. Những gì đã kiểm tra lại

| Kiểm tra trong đợt đánh giá này | Kết quả | Giới hạn |
|---|---|---|
| `cargo test --workspace --locked` | 199 passed, 0 failed, 9 ignored | 3 helper được gọi bởi parent tests; 5 socket tests và 1 helper socket chưa chạy |
| Architecture guard tests | 22/22 passed | Kiểm dependency và cấu trúc; không chứng minh mọi invariant runtime |
| CI evidence tests | 4/4 passed | Kiểm cách ghi nhận/pin/retain bằng chứng, không phải remote CI run |
| Native plan checker | Passed | 23 work items; 1 verified, 17 implemented_local, 5 blocked |
| Independent oracle suite | 26/26 passed | Phạm vi fixed native fixture và corruption cases đã định nghĩa |
| Capability probe | Fixture available; controller transport, restricted isolation, live execution chưa khả dụng | Codex chỉ probe version/help; không inference |
| Tính lại benchmark từ raw samples | 32 kiểm tra số học khớp; 4.800 samples được dùng | Không đo lại; không suy luận nhân quả từ thay đổi thời gian |
| Probe ownership/rotation mới | Tái hiện hai lỗi | API nội bộ có trust boundary được ghi rõ ở IR-01 |
| Probe runtime mới | Tái hiện lỗi UTF-8 và khoảng trống sau spawn | Controlled profile; không sử dụng malicious detach |
| Probe QA fault selection | Xác nhận chỉ dừng Builder ở các checkpoint chung | Chưa có QA crash matrix đối xứng |

Kết quả 26 passed/3 unavailable của full local gate runner và 20/20 fault cases trong bàn giao trước vẫn là bằng chứng có giá trị trên đúng source hash. Review này kiểm tra source binding và đọc lại receipts, đồng thời chạy lại các suite và probe nêu trên; không gọi tất cả receipts cũ là mới được chạy lại.

Nguồn: `evidence/rust-tests.log`, `evidence/rust-tests-summary.json`, `evidence/oracle-tests.log`, `evidence/capability.json`, `evidence/benchmark-recomputed.json`.

## 4. Danh sách phát hiện ưu tiên

P1: cần giải quyết trước khi mở rộng phần native chịu ảnh hưởng hoặc chấp nhận guarantee tương ứng. P2: lỗi availability/recovery hoặc khoảng trống kiểm chứng có tác động cụ thể. Mức ưu tiên không đồng nghĩa đã có đường tấn công từ xa.

| ID | Ưu tiên | Phát hiện | Bằng chứng |
|---|---|---|---|
| IR-01 | P1 | Failure API cho phép attempt mới khi tiến trình native cũ chưa dừng | Hai subprocess thật cùng sống trên cùng workspace; fence tăng, observation cũ bị Conflict |
| IR-02 | P1 cho guarantee chịu controller crash | Child tiếp tục chạy và tạo effect sau deadline khi controller chết trước khi lưu Running identity | Executor thật; identity null; reconcile MissingIdentity; child vẫn sống |
| IR-03 | P2 | Policy rotation khóa cả việc abandon native intent chưa claim | Same owner; Prepared/Running; reservation 100 vẫn giữ; control cases thành công |
| IR-04 | P2 | Tên một process không liên quan ngoài UTF-8 làm hỏng inventory | Positive → OutcomeUnknown → positive sau dọn helper |
| IR-05 | P2 | Fault matrix không gây crash trong lifecycle của QA/checker | 14 Builder crashes + 2 post-decision crashes + 4 ordinary scenarios; 0 QA intermediate crashes |
| IR-06 | Gate đã biết, còn chưa đạt | Benchmark regression ≤3% không đạt | Số liệu tính lại khớp; throughput và p50 có regression vượt ngưỡng |

IR-01, IR-03, IR-04 là lỗi được tái hiện. IR-02 là khoảng trống lifecycle được tái hiện, với safety/quarantine vẫn giữ. IR-05 là thiếu coverage đã xác nhận. IR-06 là gate thất bại đã được báo cáo trung thực từ trước.

## 5. IR-01 — Failure API có thể làm tồn tại hai tiến trình native trên cùng run

### Hành vi quan sát

Probe tạo policy và run, reserve attempt, prepare/claim native operation, rồi start một Python subprocess được allowlist qua `NativeProcessSupervisor` thật. Sau khi ghi identity thật thành Running, probe gọi:

```rust
record_failure(lease, Failure::new(Product, Confirmed, ...), None)
```

Store chấp nhận chuyển run thành `NeedsRepair`. Probe tiếp tục xin grant mới, reserve attempt mới, claim và spawn tiến trình thứ hai trong cùng workspace. Cả hai PID đều còn sống, trong khi native operation đầu chưa có teardown.

```text
FAILURE_BYPASS run=NeedsRepair charged=100 old_native=RunningObserved teardown=false
SECOND_DISPATCH_PERMITTED op=second-op fence=3 old_fence=2
TWO_NATIVE_PROCESSES_LIVE first=true second=true old_teardown=false
OLD_OPERATION_FENCED_WITHOUT_TEARDOWN result=Err(Conflict)
PROBE_CLEANUP first=Confirmed second=Confirmed
```

### Nguyên nhân và tác động

`sqlite/recovery.rs::record_failure_tx` suy chuyển trạng thái từ `Failure` và cập nhật attempt/run mà không yêu cầu bằng chứng dừng native operation. `sqlite/dispatch.rs::begin_attempt_tx` cho phép `NeedsRepair` và kiểm budget/attempt limits, nhưng không chặn native operation cũ còn unresolved. Fence tăng giúp từ chối writer cũ tại DB; nó không thu hồi khả năng ghi filesystem của tiến trình OS cũ. Sau đó chính observation của operation cũ cũng bị fence mới chặn.

Reservation cũ vẫn được giữ nên probe không chứng minh underbilling. Lỗi nằm ở ownership của effect và khả năng đối soát: hai tiến trình có thể cùng sửa workspace, còn operation cũ mất đường cập nhật bình thường.

**Phạm vi bắt buộc:** caller ở đây là application/store port được tin cậy. `NativeRunExecutor` hiện không gọi `record_failure`. Chưa có bằng chứng CLI fixture tự mở đường retry này hoặc người dùng từ xa gọi được API. Đây là invariant escape quan trọng trước khi tái sử dụng error handler/scheduler tổng quát với native.

### Hướng sửa và nghiệm thu

Thêm một invariant chung tại storage: không cấp owner/claim thay thế trong cùng phạm vi xung đột khi owner cũ còn native process/effect unresolved. Các API failure/cancel/interrupt/retry phải sử dụng transition riêng cho native hoặc chứng cứ closure có kiểu rõ ràng. Cần guard ở admission của attempt mới và ở đường failure; sửa riêng caller hiện tại sẽ không bảo vệ caller tương lai.

Nghiệm thu phải dùng subprocess thật: process cũ đang sống, gọi từng đường failure/cancel/interrupt, thử reserve/claim mới, yêu cầu bị chặn cho tới khi closure hợp lệ. Giữ conservative accounting và khả năng ghi nhận historical outcome; không đổi unknown thành zero để làm test pass.

Nguồn: `crates/harness-adapters/src/sqlite/recovery.rs` (`record_failure_tx`), `sqlite/dispatch.rs` (`begin_attempt_tx`), `sqlite/native/queries.rs` (`authority`), migration 0002; `evidence/storage/receipt.json`, `evidence/storage/probe-output.txt`, `evidence/storage/src/main.rs`.

## 6. IR-02 — Controller chết sau spawn làm mất deadline và định danh để phục hồi

### Hành vi quan sát

Một `NativeStages` chẩn đoán dùng executor, supervisor, authorization, journal và claim thật. Child là Python fixture tin cậy, có deadline 1.000 ms. Controller kết thúc đột ngột bằng exit 97 ở `AfterSpawn`, trước khi ghi `Running`. Child không gọi `setsid` hoặc detach; nó ngủ 1,5 giây rồi ghi file effect.

Kết quả:

- Controller thoát sau khoảng 0,511 giây.
- DB có một dispatch claim, `process_identity = null`, không có decision.
- Child tiếp tục sống, giữ cùng PID/start ticks.
- Effect sau deadline đã xuất hiện; thời điểm kiểm tra vượt deadline 1.363 ms.
- `native reconcile` trả `MissingIdentity`, quarantine và giữ unknown; child vẫn sống.
- Probe bên ngoài đã kill/reap đúng child do chính nó sở hữu để kết thúc thí nghiệm.

### Ý nghĩa chính xác

`native_run.rs` gọi `supervisor.start`, đi qua `AfterSpawn`, rồi mới lưu identity. Controlled supervisor giám sát deadline trong controller process. Khi controller chết mà không chạy destructors, RAII cleanup và monitor không còn thực thi. Reconciler hiện chỉ inventory; không có identity thì không thể xác định operation đó qua cơ chế đang triển khai.

Safety vẫn giữ trong probe: không có false acceptance, không replay claim, không suy usage thiếu thành zero. Yêu cầu G2-02 hẹp về quarantine ở cửa sổ spawn-registration được đáp ứng. Nhưng bằng chứng đó chưa chứng minh dọn child hoặc duy trì deadline sau controller crash. Đây là P1 khi nghiệm thu mục tiêu native có khả năng chịu controller crash; không được mô tả thành sandbox bypass của restricted profile chưa chạy được.

### Hướng sửa và nghiệm thu

Ownership của containment/deadline cần sống độc lập với controller có thể chết: OS scope được quản lý hoặc một execution supervisor có lifecycle riêng. Tạo định danh scope trước khi spawn và dùng handshake để worker chỉ bắt đầu effect khi quyền đã được ghi bền. Chỉ chuyển dòng ghi identity lên sớm hơn sẽ thu hẹp cửa sổ, không làm DB commit và OS spawn thành atomic.

Linux cgroup v2 là một cơ chế có thể khảo sát cho scope và teardown: tài liệu kernel mô tả `cgroup.kill` cho cả cây cgroup và xử lý concurrent forks. Đây là đề xuất thiết kế cần capability và conformance thực tế; chưa là tính năng của candidate hiện tại. Parent-death signal hoặc PID file đơn lẻ cũng chưa đủ để chứng minh containment toàn bộ descendants.

Nghiệm thu cần kill controller ở trước/sau spawn, trước/sau ghi identity, trong lúc child/descendant đang sống; quan sát effect sau crash/deadline, cleanup, unknown budget và khả năng restart. Chấm safety và liveness thành hai nhóm assertion riêng.

Nguồn: `crates/harness-application/src/native_run.rs` (`execute`), `native_recovery.rs` (`inspect`), `crates/harness-adapters/src/native_process/linux.rs`; `evidence/runtime/crash-after-spawn-probe.json`, `runtime_probe.rs`, `crash_spawn_probe.py`; [Linux cgroup v2](https://docs.kernel.org/admin-guide/cgroup-v2.html).

## 7. IR-03 — Policy mới làm kẹt native intent chưa claim

Probe chuẩn bị native intent, chưa có claim, rồi cài policy revision 2 với cùng owner. Current owner gọi `abandon_unclaimed_builder`; kết quả `Conflict`, run `Running`, operation `Prepared`, reservation 100 vẫn giữ. Chẩn đoán trigger trả `stale native owner`.

Hai control case tách nguyên nhân:

| Trường hợp | Kết quả |
|---|---|
| Prepared native intent, policy không đổi | Abandoned, Blocked, charge 0 |
| Policy đổi, chưa tạo native intent | Abandon thành công, charge 0 |
| Prepared native intent rồi policy đổi | Conflict, Running/Prepared, charge 100 |

Maintenance API kiểm current owner là đúng. Tuy nhiên abandonment trigger cần cập nhật `native_operations`, còn native state guard yêu cầu digest policy lịch sử bằng policy hiện hành cho mọi update, kể cả cleanup. Operation lưu policy digest bất biến nên không còn đường abandon an toàn qua API đã triển khai.

Đây là lỗi availability/recovery. Việc từ chối dispatch bằng policy cũ vẫn đúng; phần thiếu là quyền current owner được đóng một công việc có durable proof chưa từng claim. Hướng sửa cần phân biệt **quyền tạo side effect mới** với **quyền ghi nhận/đối soát lịch sử và cleanup**. Cleanup được phép theo policy hiện tại nhưng không thay lịch sử, hồi sinh permit cũ hoặc cho spawn lại.

Source cũng cho thấy lỗi ở `prepare_native`/`claim_native` được trả `incomplete` mà không chạy abandonment ngay cả khi chưa có claim; đây là related gap được đọc từ code, chưa được tính thành một lỗi tái hiện riêng. Cần bổ sung invariant “preclaim failure có đường đóng reservation”, đồng thời kiểm trường hợp claim đã commit nhưng ACK mất để tránh release sai.

Nguồn: `sqlite/maintenance.rs`, migrations 0005/0007, `sqlite/native/queries.rs`, `native_run.rs`; `evidence/storage/receipt.json` và probe. Khi sửa bản đã bàn giao, dùng migration mới phù hợp; không chỉnh lại bytes migration đã có rồi xem database cũ như đã được chứng nhận lại.

## 8. IR-04 — Inventory phụ thuộc UTF-8 của process không thuộc operation

`native_process/linux.rs::stat` dùng `read_to_string` cho toàn bộ `/proc/PID/stat`. Phần `comm` có thể chứa bytes ngoài UTF-8. `group_has_live_processes` quét mọi PID và coi một lỗi decode bất kỳ là inventory incomplete, dù process đó thuộc nhóm khác.

Probe giữ nguyên positive fixture và thực hiện ba bước:

| Điều kiện | Quan sát |
|---|---|
| Không có helper bất thường | Accepted, exit 0 |
| Một helper không liên quan có tên `probe-\xff` | Exit 2, `native_receipt_unconfirmed`, `OutcomeUnknown`, reservation 100 giữ lại |
| Helper đã reap, chạy positive control mới | Accepted, exit 0 |

Việc fail closed khi inventory thật sự không chắc chắn là đúng. Việc decode trường không cần thiết làm hỏng inventory lại là lỗi có thể sửa. Nên đọc bytes, tìm phần kết thúc `comm`, parse các trường ASCII cần dùng cho state/group/start ticks, giữ kiểm tra format và conservative handling với lỗi thật. Test cần bao gồm tên có spaces/parentheses và non-UTF-8, process liên quan/không liên quan, disappearance race.

Nguồn: `native_process/linux.rs` (`stat`, `group_has_live_processes`); `evidence/runtime/proc-comm-probe.json`, `proc_comm_probe.py`; [Linux PR_SET_NAME](https://man7.org/linux/man-pages/man2/PR_SET_NAME.2const.html).

## 9. IR-05 — Fault matrix chưa kiểm tra crash của QA/checker

`Faults::reached` trong CLI chỉ exit ở checkpoint khớp nếu role là Builder hoặc checkpoint là AfterDecision. Vì vậy, các checkpoint AfterIntent/Claim/Spawn/Exit/Effect/Usage có trong application nhưng chưa thể được chọn ở lần xuất hiện thuộc checker qua CLI.

20 cases hiện tại gồm chính xác: **14 lần crash tại 7 checkpoint Builder × 2; 2 lần crash sau QA decision; 4 ordinary scenarios**. Không có crash bên trong lifecycle QA trước decision. Probe mới với `after-exit` và `after-usage` đều exit 97 ở operation Builder, chưa có verification rows.

QA vẫn có các test pass/fail/missing/malformed và corruption; không được suy luận “QA không được test”. Phần thiếu là crash quanh reservation, claim và journal của QA, cùng cửa sổ sau usage nhưng trước atomic decision/settlement.

Bổ sung selector role hoặc fault enum riêng cho checker, rồi chạy ma trận đối xứng. Cần kiểm một claim, ownership hiện hành, budget QA giữ trước settlement, incomplete usage không thành zero, không thêm decision/effect khi reconcile, không accept thiếu bằng chứng, và liveness/teardown trong phạm vi guarantee. Hai lần reconcile phải idempotent. Ma trận cần công bố từng ô role × phase × expected outcome để số lượng cases không che khuất vùng chưa có coverage.

Nguồn: `apps/harness-cli/src/native.rs` (`Faults::reached`), `scripts/run_native_fault_matrix.py`; `evidence/verification/qa-fault-coverage-probe.json`, `review.json`.

## 10. Hiệu năng và chất lượng bằng chứng

Đã tính lại bằng Python stdlib độc lập, không import benchmark implementation: median throughput của các trial và nearest-rank percentiles của toàn bộ retained samples. Cả 32 kiểm tra số học đều khớp; tổng 4.800 operations của comparison cuối được giữ.

| Metric | 1 worker: baseline → candidate | Thay đổi | 4 workers: baseline → candidate | Thay đổi |
|---|---:|---:|---:|---:|
| Throughput, ops/s | 59,786 → 55,815 | −6,64% | 140,238 → 135,854 | −3,13% |
| p50, ms | 15,917 → 17,427 | +9,49% | 17,995 → 20,012 | +11,21% |
| p95, ms | 20,946 → 21,809 | +4,12% | 78,737 → 74,340 | −5,58% |
| p99, ms | 31,386 → 31,110 | −0,88% | 194,364 → 164,075 | −15,58% |

Gate ≤3% vẫn FAIL. Một số tail metrics tốt hơn không bù cho metric bắt buộc vượt ngưỡng. Đây là comparison compiled CLI với synthetic stages và reopen riêng; nó không chứng minh native supervisor hoặc LLM workload chậm đúng các phần trăm này. Chưa có kết luận nguyên nhân hay kiểm định non-inferiority.

Native observational benchmark trước đó có 64 measured + 16 warmup operations, toàn bộ verified trong fixture. Tuy nhiên chỉ có 32 measured samples/configuration và cùng một loại tác vụ. Không có native comparator hoặc Rust allocator profile. Con số 0 false completion quan sát được chưa đủ để suy xác suất lỗi bằng 0; upper Wilson 95% danh nghĩa tại n=32 là khoảng 10,72%, và các lần lặp có tương quan. Báo cáo cũ đã nêu giới hạn này đúng mức.

Thứ tự tối ưu phù hợp: profiling thời gian mở process/store, kiểm schema/migration, transaction, collector và oracle; xác định critical workload; sửa đúng bottleneck; chạy lại benchmark với baseline và protocol được khóa trước. SQLite serializes writers, nên tăng worker không tự bảo đảm throughput tuyến tính. Đo contention và cold-start cost trước khi thay database hoặc tách service.

Nguồn: `evidence/benchmark-recomputed.json`; `.audit/native-implementation/benchmark_cli_optimized.json`, `native-benchmark-final/results.json`; [SQLite isolation](https://www.sqlite.org/isolation.html).

## 11. Đánh giá kiến trúc

| Khía cạnh | Đánh giá | Căn cứ |
|---|---|---|
| Crate/dependency boundaries | Tốt và nên giữ | Domain không có external dependency; application phụ thuộc domain; IO nằm ở adapters; 22 architecture checks pass |
| Typed ownership và claim | Có nền tảng đúng nhưng chưa kín mọi transition | Fresh claim tạo permit; stale fences bị chặn; IR-01 là đường failure bỏ qua native lifecycle |
| Persistence/accounting | Có nhiều bảo vệ thực chất | Transaction, immutable observations/receipt artifact, high-water unknown, forward migrations; IR-03 cho thấy guard composition có thể deadlock cleanup |
| Process supervision | Có giá trị trong vòng đời bình thường | Bounded IO/deadline/cancel/identity; IR-02 và IR-04 giới hạn độ tin cậy khi crash/inventory |
| Acceptance/checker | Hợp lý trong fixture đã định nghĩa | Bytes/candidate/contract/coverage/receipt được đối chiếu; chưa general repository/engine acceptance |
| Independent verification | Độc lập implementation ở mức hữu ích | Python không dùng CLI verdict; narrow oracle chưa là full execution attestation; IR-05 cần bổ sung |
| Recovery tổng quát | Chưa đạt | Có quarantine và inventory; chưa hoàn tất missing effect/usage, continuation và mọi policy/retry interaction |
| Production operation | Chưa đủ bằng chứng | Controller transport/restricted/live/cross-OS/remote CI, native comparator và allocator còn mở |

Vấn đề chính là **ba vòng đời chưa có invariant chung đủ mạnh**: workflow/attempt, native operation, và OS process. Mỗi phần có nhiều kiểm tra cục bộ, nhưng một transition generic có thể làm phần khác mất owner hoặc mất đường ghi nhận kết quả. Thêm một abstract layer hoặc tách crate sẽ không tự giải quyết việc này.

Nên xây một bảng invariant ở application/storage boundary, rồi yêu cầu mọi command sử dụng cùng quy tắc:

1. Owner mới không được hoạt động trong phạm vi có native effect cũ chưa đóng.
2. Database fencing không được mô tả là đã dừng OS process.
3. Current authority được phép ghi nhận lịch sử/cleanup an toàn mà không cấp lại side-effect authority cũ.
4. Không có claim là một proof khác hẳn “đã claim nhưng chưa biết spawn”.
5. Terminal acceptance đòi đủ process/effect/usage/checker evidence theo profile.
6. Unknown phải có đường xử lý vận hành cụ thể; giữ unknown an toàn vẫn có thể gây hệ thống mắc kẹt.

Giữ domain thuần và ports hẹp. Khi thu hẹp `StateStore`, ưu tiên tách quyền transition native/generic theo invariant thực; không tạo nhiều wrapper chỉ để đổi tên. SQL guards tiếp tục là lớp bảo vệ quan trọng, nhưng cần test các tổ hợp transition xuyên module chứ không chỉ từng trigger riêng.

## 12. Năng lực chưa có và giới hạn không nên nhầm với lỗi mới

Những mục sau được tài liệu hiện hành khai báo rõ, review không phát hiện việc giả vờ chúng đã pass:

- Live Codex inference, auth/egress transport và provider terminal billing chưa được bật/kiểm chứng.
- Strong restricted sandbox có implementation/probe nhưng host hiện không cho conformance.
- AF_UNIX bị từ chối, nên controller socket authentication/lifecycle tests chưa được thực thi ở đây.
- Actual session resume và accounting-owner transfer chưa được nối vào tiến trình mới.
- Native Windows/macOS và same-commit remote CI chưa có bằng chứng.
- General recovery cho missing effect/usage và các lịch sử bất thường chưa hoàn chỉnh.
- Native/live comparator, allocator profile, soak/load workload và real task diversity chưa có.

Không phải tất cả blocker trên đều chỉ do môi trường. Live activation/continuation/cross-OS còn cả phần triển khai. Các lỗi IR-01/03/04 cũng được tái hiện trong capability hiện có, nên không thể giải thích chúng bằng AF_UNIX hay bubblewrap unavailable.

Oracle độc lập hiện kiểm candidate bytes và các bản ghi quan trọng trong fixture; nó không phục dựng đầy đủ executable/argv/request preimages hoặc Git base, không attestation lịch sử OS chống một controller độc hại có thể rewrite toàn bộ trusted DB/artifacts. Corruption probes bổ sung có một số metadata vẫn được narrow oracle chấp nhận; review giữ chúng như giới hạn audit scope, không gán thành runtime false acceptance khi byte criterion/decision/accounting chưa bị chứng minh sai.

Một quan sát tĩnh chưa được nghiệm chứng qua socket: hai database `state.sqlite3` và `state.db` trong cùng directory đều được ánh xạ thành `state.control` bằng `with_extension("control")`. Path collision đã được chứng minh; ảnh hưởng routing thực tế chưa chạy được do transport unavailable. Nên bind endpoint với toàn bộ canonical database identity và kiểm tra trên host hỗ trợ socket. Chi tiết nằm ở `evidence/runtime/controller-routing-probe.json`.

## 13. Trình tự hoàn thiện được đề xuất

### Đợt A — Đóng lỗi tại các invariant hiện có

1. Sửa IR-01 và thêm cross-transition tests với process thật; chặn owner mới trước mọi unresolved native scope xung đột.
2. Sửa IR-03 bằng authority riêng cho no-claim cleanup/reconciliation; kiểm race với claim và lost ACK.
3. Sửa IR-04 bằng byte parser; giữ các lỗi inventory thật ở trạng thái unknown.
4. Bổ sung toàn bộ QA crash checkpoints theo IR-05, cùng assertions về budget/decision/effect.

Các thay đổi parser/test-matrix có thể làm song song với thay đổi storage nếu phạm vi file được phân công rõ. Ownership và cleanup phải được review tích hợp cùng nhau vì cùng ảnh hưởng transition và migration.

### Đợt B — Chốt guarantee lifecycle trên một host Linux phù hợp

Chọn cách giữ ownership/containment/deadline qua controller death cho IR-02; kiểm crash windows với worker và descendants sống lâu. Chạy controller transport, restart, lost ACK, path identity và restricted sandbox conformance thật. Giữ capability fail closed cho profile chưa có proof.

### Đợt C — Một luồng engine thật đủ hẹp để nghiệm thu

Nối một engine, một profile, một host; dùng auth/egress có scope, task repository thật, checker thật và usage thực. Tách timeout, quota, malformed protocol, provider error và product failure. Thực hiện continuation/accounting transfer chỉ khi các invariants ownership và recovery trước đó đã đóng. Các interface/TUI/multi-engine không nằm trên critical path này.

### Đợt D — Release evidence

Khóa source commit/build input; chạy CI trên các platform được công bố hỗ trợ; backup/restore drill và migration tương thích; native benchmark có comparator và workload đa dạng; allocator/aggregate memory và operation errors được tính đầy đủ. Giữ gate ≤3% hiện tại cho workload tương ứng hoặc thay acceptance bằng một quyết định rõ ràng trước khi đo, không sửa ngưỡng sau khi thấy kết quả.

Chỉ đóng Round 1 khi từng blocker có bằng chứng trên source cuối. Kết quả ở đợt này không làm thay đổi `production_accepted=false` của candidate.

## 14. Gói bằng chứng và cách tái kiểm tra

Gói `rust-agent-harness-independent-review-evidence.zip` chứa báo cáo này, identity/hash manifests, logs chạy lại, probe source/Cargo manifests, receipts và phần source được audit. Các artifacts chẩn đoán không thuộc production project. Không đóng gói build caches, compiled binaries, credentials hoặc helper truyền file.

Các probe dùng path của workspace tại thời điểm review; khi chạy trên máy khác cần điều chỉnh dependency paths trong Cargo.toml và đường dẫn binary/output trong script đến bản source đúng fingerprint. Luôn dùng output directory mới. Probe crash chủ động tạo child sống lâu và có cleanup bằng ownership; chỉ chạy trong môi trường thử nghiệm được kiểm soát.

Receipt storage giữ riêng một lỗi compile trung gian trong code chẩn đoán (`u64: ToSql`), sau đó probe đã được sửa bằng checked conversion và chạy thành công. Đây không phải lỗi compile của dự án. Các kết quả cuối đều gắn với file probe cuối và output tương ứng.

**Kết luận nghiệm thu:** tiếp tục phát triển trên kiến trúc hiện tại; ưu tiên đóng các transition và lifecycle gaps nêu trên. Bản hiện tại có bằng chứng tốt cho controlled native fixture, nhưng chưa đạt mục tiêu native end-to-end tổng quát có durable ownership, supervision, reconciliation, live accounting và verification đầy đủ.
