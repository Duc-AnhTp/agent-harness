# F-008 và F-011 — Execution ports và engine conformance

> **Cập nhật ADR 057 — 30/11/2026.** All compiled conformance results below are historical unless source-bound to the new host receipt. Current V9 Rust/compiler unavailable; live launch remains fail-closed. Next: build current bounded_command and registry, native matrix, then verify actual restricted auth/egress and terminal usage. See [handover](PROJECT_HANDOVER.md) and [engine research](RESEARCH_REFRESH_2026-11-30.md).

## Native Codex boundary hiện hành

Đã kiểm tra read-only executable cài sẵn bằng `--version` và `exec --help`, lưu executable/help digest; đã xây strict decoder và launch-plan binding operation/request/session/epoch/namespace. Test offline không chứng minh auth, quota, cancellation hoặc terminal billing thật. `into_spawn_request` còn từ chối live activation khi thiếu restricted isolation, scoped auth transport, egress và live conformance; chưa thực hiện model inference trong đợt này. Xem [báo cáo thực thi](NATIVE_E2E_IMPLEMENTATION_REPORT.md) để xem version/receipt và giới hạn.

## Lịch sử foundation và thiết kế bổ sung


**S1.1 addendum:** kết quả 23 Rust tests dưới đây là lịch sử S1 0.2.0, không phải kết quả chạy lại 0.2.1. Bản mới bổ sung malformed session, terminal conflict, scoped usage replay và anchored/structured error decoding. Unknown stderr fail-closed cho cả ba engine. Chưa thu live fixtures hoặc chạy Rust suite của candidate. Xem [S1.1 review](S1_1_REVIEW.md).


Ngày: **28/11/2026**. Phiên bản: **S1 Foundation Hardening**.

## Kết luận kiểm chứng

Đã hiện thực execution ports bất đồng bộ độc lập runtime, ba decoder và runner
fixture có queue giới hạn. **23 test conformance đã chạy và đạt trên Linux với
Rust 1.100.0**. Đây là bằng chứng cho code/fixture trong gói S1. Chưa có phiên bản
Codex, Claude Code hoặc `agy` nào được chứng nhận bằng live execution.

`Completed` của engine chỉ là kết quả thực thi. Nó không chứa và không tạo
`VerifiedEvidence`, candidate hoặc quyết định nghiệm thu. Các runtime adapter
trong catalog tiếp tục bị tắt cho đến khi đạt gate live.

## 1. Boundary đã có trong mã

| Module | Trách nhiệm |
|---|---|
| `harness-application::execution` | Boxed `Send` futures; EngineProbe, EngineRunner, ExecutionSession và CancellationSignal |
| `ExecutionRequest` | Scope có identity, engine/model/effort, session scope, deadline và cancellation |
| `NativeSession::validate_resume` | Đối chiếu engine/version/auth/project/workspace/role/policy trước resume |
| `StreamDecoder` | Giới hạn bytes/records, lifecycle, terminal, denial, quota và diagnostics |
| `UsageLedger` | Chênh lệch cumulative, delta, deduplication và baseline rõ ràng |
| `FixtureEngine` | Producer Tokio synthetic, bounded channel, cancellation và deadline thật trong process test |

Application không import Tokio, JSON vendor, database hoặc API SDK. Tokio ở
adapter triển khai cancellation bằng watch channel, tránh mất tín hiệu gửi trước
khi consumer bắt đầu chờ. `finish()` tiếp tục drain queue trước khi trả terminal,
vì chờ producer trong lúc queue đầy có thể tự gây deadlock.

`next_event()` giữ completion/join state qua các điểm `await`; bỏ một future đang
chờ không được tiêu mất terminal acknowledgement. Hoàn thành session không tự
gửi cancel vào signal của caller. Drop khi chưa kết thúc chỉ là yêu cầu hủy,
không phải bằng chứng một process tree đã dừng.

`CapabilitySnapshot::require_live` chỉ kiểm dạng dữ liệu và provenance khai báo.
Service có thẩm quyền vẫn phải xác minh nguồn probe, scope và thời hạn; method
này không phải authentication hay authorization boundary.

## 2. Coverage được thực thi

| Tiêu chí | Codex | Claude | Agy | Mức bằng chứng |
|---|---|---|---|---|
| Parse stream và result | Đạt | Đạt | Đạt | Fixture synthetic theo tài liệu |
| Thiếu terminal, malformed JSON | Chặn | Chặn | Chặn | Negative tests |
| Exit 0 sau denial | Chặn | Chặn | Chặn | Denial fixture; Agy gồm stderr synthetic |
| Quota rejection | Nhận diện | Nhận diện | Nhận diện | Tín hiệu lỗi; chưa đo quota còn lại |
| Resume khác scope/native ID | Chặn | Chặn | Chặn | Validation; chưa gọi native resume thật |
| Deadline/cancel giữa stream | Đạt | Đạt | Đạt | Producer Tokio, không có subprocess |
| Queue nhỏ và consumer chậm | Đạt | Đạt | Đạt | Drain-on-finish với capacity 1 |
| Exit khác 0/termination unknown | Chặn completion | Chặn completion | Chặn completion | Protocol + process-condition fixture |
| Usage duplicate/cumulative | Đạt | Đạt | Đạt | Normalizer có trusted baseline |

Các test chung chạy cùng contract trên cả ba engine. Các test riêng kiểm Codex
không lặp terminal ngoài turn, Claude không coi event cuối là result và không
nuốt denial sai kiểu, Agy không cộng usage của step với tổng result.

Lỗi protocol/denial/quota phát hiện sau dispatch giữ `EffectCertainty::Unknown`.
Harness phải đối soát tác động trước khi retry hoặc chuyển engine. Trong runner
fixture, timeout/cancel có `NoEffect` vì code không tạo process hay tác động ngoài.
Runtime adapter thật không được sao chép giả định này.

## 3. Usage và quota: phần đã biết và phần chưa biết

Codex decoder đọc usage cuối turn. Claude ưu tiên `modelUsage` cộng dồn; chỉ có
main-loop `usage` thì tổng cần cho accounting vẫn unknown. Agy decoder dùng result
cumulative, bỏ qua usage step khi tính tổng. Đây là lựa chọn dựa trên các nguồn
chính thức ở cuối tài liệu, chưa phải xác nhận hành vi của executable cài trên máy.

`UsageLedger` yêu cầu đăng ký session mới hoặc phục hồi baseline cụ thể. Thiếu
baseline, đổi mode, counter giảm, hoặc cùng event identity nhưng payload khác
đều bị từ chối. Record không hợp lệ không thay một phần counter và không chiếm
identity, nên retry record đã sửa vẫn được kiểm đúng.

Helper này nằm trong bộ nhớ. M1 phải nối checkpoint và stable event identity vào
transaction của budget store; một baseline được khôi phục trong test không phải
bằng chứng live engine accounting đã crash-safe. Các counter hiện tại là số
input/output được báo, không bao mọi cache/auxiliary call. Chi phí, currency,
quota còn lại và reset time chưa được suy ra từ chúng; dữ liệu thiếu giữ unknown.

## 4. Các gate chưa đạt để bật runtime adapter

1. Probe executable path/version và capability trên OS mục tiêu; ghi actual fixture
   đã redaction với version, invocation và provenance.
2. Kiểm login/API-key profile, effective model/effort và permission mode. Không tự
   đổi profile hoặc hạ policy khi capability không có.
3. Chạy explicit resume với session lease, đúng workspace, auth và policy;
   lưu baseline usage qua restart.
4. Kiểm đọc đồng thời stdout/stderr, process spawn failure, stream bị cắt, child
   process sống sau parent, deadline/cancel và cả process tree dừng.
5. Kiểm sandbox và credential boundary cho toàn engine, build/test/hooks/MCP.
6. Chạy live quota/denial/recovery trong phạm vi được phép và xác nhận không retry
   mù; sau đó chạy CI Windows/Linux/macOS cho adapter và workload tương ứng.

Stderr Agy chưa được pin grammar thực. S1 nhận diện một số marker denial/quota
synthetic và fail-closed với diagnostic khác. Việc này có thể từ chối cả cảnh báo
vô hại; cần actual fixture để xây allowlist có căn cứ, không bỏ toàn bộ stderr.

## 5. Lệnh kiểm chứng

```sh
cargo test -p harness-adapters --test engine_conformance --locked
```

Kết quả của lượt chạy: **23 passed, 0 failed, 0 ignored**. Các bài deadline và
cancellation dùng queue/task trong process test. Windows/macOS, native CLI,
auth/quota thật và sandbox vẫn **chưa kiểm chứng**.

## 6. Nguồn và provenance

- [Codex JSONL và explicit resume](https://learn.chatgpt.com/docs/non-interactive-mode)
- [Claude headless và permission denial](https://code.claude.com/docs/en/headless)
- [Claude SDKResultMessage, modelUsage và SDKRateLimitEvent](https://code.claude.com/docs/en/agent-sdk/typescript)
- [Agy stream/result, cumulative usage và soft-denial](https://antigravity.google/docs/cli/headless/)
- [Fixture provenance](../fixtures/engines/provenance.json)
- [Fixture limitations](../fixtures/engines/README.md)

Fixture chỉ dùng schema tối thiểu và dữ liệu tự tạo, không sao chép token/tài khoản
hoặc transcript. `captured_cli_version` là `null` và `live_capture` là `false` có
chủ đích; không thay bằng version phỏng đoán để hoàn tất checklist.
