# Đặc tả tích hợp Coding Engine

> **Cập nhật ADR 057 — 30/11/2026.** Current v9 implementation has offline decoders/probes only; [research refresh](RESEARCH_REFRESH_2026-11-30.md) verifies current public Codex/Claude/Gemini/Goose docs. Vendor flags and grammar require pin/probe of installed version; `--full-auto` is described as removed in current Codex docs. Model API and coding runtime stay distinct. ADR 056 role routes are immutable per policy but not enforced by runtime admission yet. No new adapter or dependency.

**S1.1 addendum:** `EngineRunner::start` nhận move-only `DispatchPermit`, chỉ fixture engine triển khai. Native dispatch bị từ chối. Durable accounting schema dùng engine/profile/project/session/epoch và stable event identity, cập nhật budget trong transaction. Chưa có binding live event stream hoặc hard quota. Xem [S1.1 review](S1_1_REVIEW.md).


Ngày đối chiếu nguồn: **28/11/2026**. Trạng thái: **đặc tả runtime mục tiêu**; S1 đã hiện thực async ports, ba decoder và offline conformance tại [ENGINE_CONFORMANCE.md](ENGINE_CONFORMANCE.md). Chưa có live runtime adapter được bật.

Tài liệu này xác minh khả năng được công bố của Codex, Claude Code và Google Antigravity (`agy`). Chưa chạy CLI thật trên máy người dùng. Bảng dưới không phải chứng nhận tương thích phiên bản đã cài; adapter phải được kiểm thử trước khi bật.

## 1. Ranh giới trách nhiệm

**Coding Engine** cung cấp vòng lặp agent, công cụ sửa mã, quản lý context và session. **Model API** cung cấp suy luận. Gọi Responses API hay Gemini API trực tiếp không tự tạo thành coding engine; muốn hỗ trợ đường đó phải xây runtime công cụ riêng hoặc tích hợp runtime đã có.

Harness sở hữu task, policy, budget, candidate, acceptance và recovery. Engine chỉ thực thi một attempt. Không cho phép câu trả lời cuối của engine tự chuyển task sang `Accepted`.

Ba adapter đầu tiên gọi executable được người dùng cài sẵn. Chưa đóng gói binary nhà cung cấp, chưa giả định quyền phân phối lại, chưa nhúng SDK JavaScript/Python vào Rust.

## 2. Ma trận khả năng công bố

| Khả năng | Codex | Claude Code | Antigravity |
|---|---|---|---|
| Batch | `codex exec` | `claude -p` | `agy -p` |
| Sự kiện | `--json` | `--output-format stream-json --verbose` | `--output-format stream-json` |
| Schema cuối | `--output-schema FILE` | `--json-schema JSON` | `--json-schema JSON_OR_PATH` |
| Tiếp tục phiên cụ thể | `exec resume ID` | `--resume ID` | `--conversation ID` |
| Giao thức nâng cao | App Server | Agent SDK | `agy acp` |
| Model/effort | App Server capabilities | `--model`, `--effort` | `agy models`, `--model`, `--effort` |

Nguồn: [S1], [S2], [S3], [S4], [S5], [S6]. Giá trị effort phụ thuộc model và phiên bản; không chuẩn hóa bằng cách âm thầm thay một mức không hỗ trợ.

MVP dùng batch/event stream. App Server và ACP là transport bổ sung khi cần approval tương tác hoặc phiên lâu dài; không bắt mọi provider theo một giao thức thấp nhất.

## 3. Các khác biệt decoder phải giữ

### Codex

JSONL phân biệt thread, turn và item. Schema cuối không thay lifecycle. Resume có thể kế thừa working directory, workspace roots và sandbox từ phiên trước [S1]. Adapter phải đối chiếu project/worktree/policy trước khi tái sử dụng.

App Server có `model/list`, `supportedReasoningEfforts` và `account/rateLimits/read`; các endpoint account có điều kiện xác thực riêng [S2]. Không coi quota thiếu dữ liệu là không giới hạn.

### Claude Code

`structured_output` có thể vắng mặt. Event khác có thể xuất hiện sau `result`; không lấy dòng cuối làm đáp án. `system/init.capabilities` hỗ trợ phát hiện tính năng; `system/api_retry` báo retry nội bộ. `--bare` bỏ discovery, gồm CLAUDE.md và nhiều tích hợp [S3]. Vì vậy cần quản lý instruction bundle và kiểm tra dependency đã nạp.

`--max-budget-usd` dựa trên ước tính client, có thể vượt cap và không cộng số liệu phiên cũ vào cap mới khi resume [S4]. Harness vẫn phải quản lý ngân sách tổng.

### Antigravity

Tool thiếu approval có thể bị **soft-denied** nhưng process vẫn exit `0`. Phải thu stderr và diagnostics. Với streaming input, `usage`, `num_turns`, `duration_seconds` cộng dồn theo session; `response` thuộc turn hiện tại [S5]. Không cộng nguyên các snapshot để tính tổng.

ACP khởi chạy bằng **`agy acp`**, giao tiếp JSON-RPC qua stdin/stdout [S6]. Không giả định parity với headless cho schema, quota hoặc permission; mỗi transport có bộ kiểm thử riêng.

## 4. Contract phát hiện khả năng

`CapabilitySnapshot` là dữ liệu có thời hạn, gắn với:

- Executable path, version, engine và transport.
- OS, kiến trúc CPU, execution backend, auth profile.
- Structured output, resume, cancellation, permission interaction.
- Model identifiers và các effort hợp lệ.
- Sandbox scope, effective mode và các usage fields.
- Thời điểm kiểm tra, bằng chứng, lỗi và trạng thái chưa biết.

Quy trình `doctor`: xác định binary; đọc version/help; kiểm tra transport; kiểm tra auth bằng cơ chế chính thức; chạy smoke test đã được phép trong workspace dùng một lần. Tách probe không suy luận khỏi probe có thể tiêu token.

Mỗi capability có `Supported`, `Unsupported` hoặc `Unknown`; lưu nguồn `Documentation`, `Probe` hay `FixtureTest`. Tài liệu quảng bá không thay kết quả probe. Chưa xác minh capability bắt buộc thì không dispatch task phụ thuộc nó.

Probe phải kiểm tra effective policy, không chỉ flags gửi đi. Không tự nâng quyền hay đăng nhập thay người dùng khi probe thất bại.

## 5. Interface nhỏ và luồng bất đồng bộ

Các tên dưới là **thiết kế**, không khẳng định mã khung đã triển khai:

| Port | Trách nhiệm |
|---|---|
| `EngineProbe` | Mô tả binary và capability snapshot |
| `EngineRunner` | Khởi chạy attempt, trả execution handle |
| `SessionResumer` | Resume khi provider hỗ trợ |
| `ExecutionControl` | Cancel/interrupt theo transport |
| `UsageReporter` | Chuẩn hóa usage và quota khả dụng |
| `ProcessSupervisor` | IO, deadline, process tree và thoát |

Không buộc mọi engine triển khai method không hỗ trợ. Có thể compose các port bằng capability registry. Trait nghiệp vụ không phụ thuộc kiểu JSON của vendor, SDK HTTP, TUI hoặc SQLite.

Execution handle cung cấp stream có backpressure và một terminal outcome. `EngineEvent` gồm lifecycle, text delta, tool activity, permission request/denial, usage, retry và diagnostics. Giữ vendor payload đã redact ngoài domain; event lạ được bảo tồn để chẩn đoán.

Luồng output và việc chờ process phải diễn ra đồng thời để tránh đầy pipe. Giới hạn kích thước dòng, tổng output và hàng đợi; spill artifact có kiểm soát. Lỗi parse quan trọng kết thúc attempt ở trạng thái lỗi giao thức, không suy đoán thành công.

Cancel là yêu cầu, không phải bằng chứng đã dừng. Supervisor xác nhận process tree kết thúc; chưa xác định được thì chặn worker mới ghi cùng workspace. Rust cần implementation riêng theo OS và kiểm thử deadline.

`ExecutionOutcome` giữ riêng exit code, terminal protocol status, schema validity, denied actions và diagnostics. `Completed` ở đây chỉ kết thúc attempt; Quality Gate kiểm tra candidate bằng evidence độc lập.

## 6. Auth, quota và kế toán

Ưu tiên để CLI tái sử dụng đăng nhập hiện có; Harness lưu `auth_profile_ref`, không sao chép token vào task. API key chính thức dùng profile riêng, chỉ cấp tại execution boundary cần thiết và loại khỏi log/handoff.

Agy hỗ trợ keyring và Gemini API key; API key cần cả `modelProvider = "gemini"` lẫn `GEMINI_API_KEY` [S7]. Không sửa global settings mỗi lượt. Native login và remote worker có credential lifecycle khác nhau; remote không mặc nhiên được đọc keyring local.

Mô hình dữ liệu nên biểu diễn:

```text
Measurement = Reported | Estimated | Unknown
UsageScope  = TurnDelta | SessionCumulative
Quota       = Available(snapshot, observed_at) | Limited(reset_at?) | Unknown
Cost        = Money(currency, amount, source, pricing_version?) | Unknown
```

Snapshot cộng dồn được tính chênh lệch theo session và checkpoint cuối; event được deduplicate theo identity/sequence. Counter giảm hoặc reset phải mở accounting epoch mới và phát diagnostic. Không đưa delta âm vào tổng.

Budget reservation được ghi trước dispatch; quyết toán khi có usage. Crash để lại reservation chưa rõ phải đối soát. Giới hạn task/project gồm chi phí, token, thời gian, attempt và concurrency. Chi phí subscription không đồng nhất với giá API; số liệu thiếu không được ghi bằng không.

## 7. Session và chuyển engine

`SessionRef` gắn engine, auth profile, project, worktree, role và version. Không dùng `--last`/`--continue` trong scheduler nhiều task. Không cho hai worker đồng thời tiếp tục cùng native session.

Failover tạo attempt mới. Native session của Codex không thể truyền sang Claude hoặc agy. Handoff trung lập gồm mục tiêu, contract hash, candidate manifest, diff, bằng chứng, lỗi còn lại, decisions và action journal; mọi tham chiếu phải còn truy cập được.

Trước khi đổi engine: dừng attempt cũ, đối soát process và tác động, đóng snapshot, giữ nguyên budget đã tiêu rồi chọn engine mới. Nếu thao tác ngoài đang `OutcomeUnknown`, chuyển recovery thay vì chạy lại mù quáng.

Routing lọc điều kiện cứng trước: policy, capability, auth, backend, model, quota và deadline. Sau đó chấm điểm từ chất lượng thực nghiệm, latency, chi phí. Phân công engine cố định của người dùng được tôn trọng; fallback ngoài danh sách phải theo policy.

Không tiến triển được xác định bằng repeated defect, diff không hữu ích và acceptance coverage; im lặng ngắn không đủ kết luận. Có cooldown và giới hạn chuyển engine để tránh dao động vô hạn.

## 8. Sandbox và nền tảng

Cross-platform của Harness không bảo đảm sandbox parity. Claude native Windows không có sandbox tích hợp; sandbox macOS/Linux/WSL2 chỉ bao shell, còn file tools/MCP/hooks nằm ngoài [S8]. Boundary toàn agent cần backend bên ngoài.

Agy `auto` phụ thuộc sandbox và có thể fallback `default`; yêu cầu Windows sandbox được mô tả riêng trong [S9]. Codex có các implementation Windows với điều kiện tương thích khác nhau [S10]. Backend không đáp ứng policy bắt buộc phải từ chối dispatch, không tự hạ mức bảo vệ.

## 9. Tiêu chí bật adapter

- Fixture tests: thành công, malformed/truncated stream, schema thiếu, permission denied, quota và event lạ.
- Smoke tests: explicit resume, cwd, cancel/process tree, usage accounting trên OS mục tiêu.
- Kiểm tra redaction, auth isolation, effective policy và output giới hạn.
- Version compatibility được ghi trong release manifest; chưa thử Windows/macOS thì ghi chưa thử.
- Không nhận lời tuyên bố `DONE`, exit `0` hoặc schema hợp lệ làm acceptance evidence.

## Nguồn chính thức

[S1]: https://learn.chatgpt.com/docs/non-interactive-mode
[S2]: https://learn.chatgpt.com/docs/app-server
[S3]: https://code.claude.com/docs/en/headless
[S4]: https://code.claude.com/docs/en/cli-reference
[S5]: https://antigravity.google/docs/cli/headless/
[S6]: https://antigravity.google/docs/cli/acp/
[S7]: https://antigravity.google/docs/install?tab=cli
[S8]: https://code.claude.com/docs/en/sandboxing
[S9]: https://antigravity.google/docs/cli/modes
[S10]: https://learn.chatgpt.com/docs/windows/windows-sandbox

Các trang có thể thay đổi sau ngày đối chiếu. Implementation phải lưu version/fixture/probe cụ thể; chưa có chứng nhận runtime trong bộ tài liệu này.
