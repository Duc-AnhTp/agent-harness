# Khảo sát mã nguồn mở cho Rust Agent Harness

> **Cập nhật ADR 057 — 30/11/2026.** Read [research refresh (30/11/2026)](RESEARCH_REFRESH_2026-11-30.md) for updated official documentation, Google multi-model and mini-SWE/AutoGen comparison, build-vs-reuse decisions and experiment design. The pinned historical source survey below is preserved; no upstream dependency/code imported.

Ngày khảo sát: **28/11/2026, Asia/Bangkok**. Mục tiêu: chọn những thiết kế đáng học để xây dựng nền tảng điều phối SDLC bằng Rust, hỗ trợ Codex, Claude Code, `agy` và các engine khác.

## 1. Kết luận kiến trúc

Nên xây dựng **outer harness riêng bằng Rust**, sử dụng coding agent hiện có qua adapter. Harness sở hữu yêu cầu, workflow, policy, lịch sử, tiêu chí nghiệm thu và bằng chứng. Coding runtime sở hữu vòng lặp suy luận và thực thi công cụ bên trong phạm vi được cấp.

Nguồn ưu tiên cho **outer harness** là **Symphony**: một authority điều phối, workspaces, agent runner, retry và reconciliation. **Codex** cung cấp mẫu tổ chức Rust/lifecycle; **Goose/oi-kit** cho provider và khả năng mở rộng; **OpenHands SDK** cho ranh giới core, workspace và ứng dụng. **ACP** hỗ trợ giao tiếp coding agent. **LangGraph/Temporal** cung cấp bài học về checkpoint, retry và phục hồi.

Các lựa chọn kiến trúc trong tài liệu này là đề xuất từ khảo sát. Chưa có benchmark chứng minh một cấu hình đạt hiệu quả tốt nhất cho dự án.

## 2. Phạm vi và độ tin cậy

Đã đọc tài liệu chính thức, README, manifest và một số module nguồn được liệt kê bên dưới. Chưa clone, build, kiểm thử xâm nhập hoặc audit toàn bộ các dự án. Không đánh giá mức độ production chỉ từ README, số sao hoặc danh tiếng.

S1 bổ sung [upstream-lock.json](../references/upstream-lock.json): commit chính thức đã xác nhận, license, file digest và phạm vi đọc của bảy repository chính. Đây là **khóa nguồn tham khảo**, khác `Cargo.lock` khóa dependency thực thi. Không source/binary nào từ các repository này được vendored vào scaffold. Mỗi bản ghi có `built=false`; đọc nguồn không chứng minh build hoặc test của upstream đã đạt.

Các liên kết `main` ngoài tập được pin và tài liệu web vẫn có thể thay đổi. Khi lấy code hoặc thêm dependency, phải pin đúng phiên bản sẽ dùng, kiểm license/dependencies và test tương thích theo [DEPENDENCY_GOVERNANCE.md](DEPENDENCY_GOVERNANCE.md). License ghi ở đây áp dụng repository/thành phần đã xem, không bảo đảm cho mọi dependency, dịch vụ cloud hoặc thư mục chưa đọc.

## 3. Ma trận build-vs-reuse

| Nguồn | Nên học hoặc tái sử dụng | Không đưa vào MVP | Quyết định |
|---|---|---|---|
| Symphony | Single authority, scheduler/runner boundary, workspace safety, reconciliation, bounded retry, observability | Runtime Elixir; giả định tracker/filesystem recovery đủ cho evidence và budget của Harness | Tự hiện thực invariant bằng Rust; tham khảo SPEC và selected source đã pin |
| Codex | Typed event, lifecycle, giao thức App Server, core dùng chung giữa CLI/TUI | Toàn bộ workspace hoặc dependency trực tiếp vào crate nội bộ | Tích hợp giao thức/CLI; tham khảo code |
| Goose/oi-kit | Provider abstraction, session capability, ứng dụng sở hữu policy/storage | Runtime alpha làm nền tảng bắt buộc | Tham khảo; thử nghiệm ACP hoặc API-native runtime sau |
| OpenHands SDK | Workspace local/remote, event, tách ứng dụng và runtime | Python runtime trong domain Rust | Tham khảo; optional REST adapter |
| OpenHands Automation | Intake, lịch thực thi, webhook, run history, dispatch | Service Cloud beta và các phụ thuộc vận hành | Tự làm phạm vi tối thiểu trong daemon |
| ACP | Negotiation, session, event, permission request; official Rust SDK | Giả định mọi engine có cùng capability | Transport adapter tùy chọn |
| LangGraph | Checkpoint, pending writes, retry boundary, unknown outcome | JS/Python orchestrator chỉ để có retry | Tự triển khai state machine/journal tối thiểu |
| Temporal | Activity boundary, idempotency, workflow versioning | Cụm workflow server ở MVP local | Đánh giá lại khi cần distributed/HA |

### 3.1. Symphony: nguồn đối chiếu cho S1

Pin: [`be10a1b79df723d6d7612b5651c8522704dafb2e`](https://github.com/openai/symphony/commit/be10a1b79df723d6d7612b5651c8522704dafb2e), commit ngày 15/09/2026; xác nhận qua GitHub API ngày 28/11/2026. [SPEC](https://github.com/openai/symphony/blob/be10a1b79df723d6d7612b5651c8522704dafb2e/SPEC.md) là Draft v1, độc lập ngôn ngữ. Reference implementation dùng Elixir; README tự mô tả là engineering preview cho trusted environments. [LICENSE](https://github.com/openai/symphony/blob/be10a1b79df723d6d7612b5651c8522704dafb2e/LICENSE) là Apache-2.0; repository có [NOTICE](https://github.com/openai/symphony/blob/be10a1b79df723d6d7612b5651c8522704dafb2e/NOTICE). Không build reference implementation trong đợt này.

| Nguồn tại commit được pin | Trách nhiệm nhìn thấy | Ánh xạ vào Rust Harness | Điều chỉnh có chủ đích |
|---|---|---|---|
| SPEC §4, §7; `elixir/lib/symphony_elixir/orchestrator.ex` | Domain orchestration, claim/running/retry; owner quản lý dispatch và reconciliation | F-001: Task, Run, StepExecution, Attempt có ID và lifecycle riêng | Contract/task revision bất biến; lịch sử attempt lưu bền |
| SPEC §8, §14; cùng `orchestrator.ex` | Giới hạn concurrency, retry/backoff, đối soát trạng thái issue và run | F-007: quyết định retry theo cause và certainty; controller là authority | Không retry khi effect chưa xác định; budget xuyên restart |
| SPEC §9; `workspace.ex`, `path_safety.ex` | Workspace creation/reuse/cleanup, canonical path và hook lifecycle | WorkspaceManager/Snapshotter, ownership theo attempt | Worktree không là sandbox; hook và code dự án vẫn nằm trong execution boundary |
| SPEC §10; `agent_runner.ex`, `codex/app_server.ex` | Session/turn lifecycle, streaming, timeout và interaction requests | F-008/F-011: async execution port, decoder và conformance suite | Codex/Claude/agy có capability riêng; lời completion không tạo acceptance |
| SPEC §5–6; `workflow_store.ex` | Load/validate/reload cấu hình workflow | Versioned WorkflowDefinition và frozen run inputs | Markdown/repo config không được hạ host policy hoặc cấp quyền, F-002 |
| SPEC §13.5; `orchestrator.ex` token accounting | Xử lý usage theo semantics của event, tránh cộng trùng cumulative totals | F-009: usage observations + durable reservations | Unknown khác zero; reservation và dedupe thuộc transaction store |
| SPEC §17–18 | Test matrix và operational validation | F-012: CI/negative tests/fault scenarios | Chỉ claim OS/engine đã có kết quả thực tế; fixture không thay live run |

Các đường dẫn trong bảng nằm dưới cùng [source tree được pin](https://github.com/openai/symphony/tree/be10a1b79df723d6d7612b5651c8522704dafb2e/elixir/lib/symphony_elixir); exact URLs và SHA-256 của file đã lấy được lưu trong reference lock.

**Khác biệt quyết định:** SPEC §2.1, §7.4 và §14.3 nêu recovery dựa tracker/filesystem, không khôi phục nguyên trạng scheduler trong bộ nhớ. Đó là lựa chọn hợp lệ cho phạm vi Symphony, nhưng chưa đáp ứng lịch sử nghiệm thu và budget không reset của Harness. Vì vậy S1 giữ transactional store cho state, event, evidence, acceptance decision và budget. Không tuyên bố Symphony thiếu an toàn chỉ vì mục tiêu khác.

SPEC §1 và §11.5 cho phép agent thực hiện tracker writes qua provider tools; policy và sandbox của implementation được mô tả riêng. Harness chọn boundary chặt hơn: issue/repo là input, external write phải qua authorization và operation intent. Git/release credentials không đi theo quyền Builder mặc định. Đây là quyết định của dự án, không phải tính năng được thừa hưởng từ đọc SPEC.

**Build-vs-reuse:** tự xây các aggregate, gate, authorization và transaction boundary trong năm crate hiện có; không embed runtime Elixir hoặc port nguyên khối scheduler. Tham khảo thuật toán và failure cases, ghi khác biệt bằng ADR. Việc dùng protocol CLI/App Server/ACP tiếp tục qua adapter, không kéo crate nội bộ upstream vào domain.

## 4. Codex: Rust runtime và giao diện dùng chung

Nguồn đã đọc: [Cargo workspace](https://github.com/openai/codex/blob/18c09f20ce44d9e2dfb3c77b49a5800231c5ad47/codex-rs/Cargo.toml), [App Server client README](https://github.com/openai/codex/blob/18c09f20ce44d9e2dfb3c77b49a5800231c5ad47/codex-rs/app-server-client/README.md), [source client](https://github.com/openai/codex/blob/18c09f20ce44d9e2dfb3c77b49a5800231c5ad47/codex-rs/app-server-client/src/lib.rs), [license](https://github.com/openai/codex/blob/18c09f20ce44d9e2dfb3c77b49a5800231c5ad47/LICENSE).

README mô tả client dùng chung cho exec và TUI. Giao tiếp trong process dùng typed channels; boundary bên ngoài sử dụng JSON. Source có request handle, event stream, phản hồi yêu cầu từ server và shutdown có timeout trước khi abort worker.

Bài học: TUI, web và REST/MCP nên dùng cùng application service. Adapter phải quản lý đầy đủ lifecycle, không chỉ spawn rồi đọc stdout. Tuy nhiên, shutdown task Rust không tự chứng minh toàn bộ cây process ngoài đã dừng; Harness cần kiểm thử process containment riêng.

License gốc: **Apache-2.0**. Đề xuất dùng CLI hoặc App Server qua contract được kiểm tra, tránh phụ thuộc trực tiếp các crate nội bộ có phạm vi lớn và gắn chặt với Codex.

## 5. Goose và oi-kit: provider khác coding runtime

Nguồn đã đọc: [README hiện tại](https://github.com/aaif-goose/goose/blob/c546eaa1cd02696e4cd628e203df51429e158175/README.md), [Cargo.toml](https://github.com/aaif-goose/goose/blob/c546eaa1cd02696e4cd628e203df51429e158175/Cargo.toml), [ProviderDef](https://github.com/aaif-goose/goose/blob/c546eaa1cd02696e4cd628e203df51429e158175/crates/goose/src/providers/base.rs), [oi-kit Hello World](https://goose-docs.ai/docs/oi-kit/hello-world/), [license](https://github.com/aaif-goose/goose/blob/c546eaa1cd02696e4cd628e203df51429e158175/LICENSE).

Repository hiện ở `aaif-goose/goose`; không nên dùng mô tả kiến trúc cũ của `block/goose` làm hiện trạng. README giới thiệu oi-kit là các thành phần Rust tái sử dụng, đang ở **alpha**, còn goose là ứng dụng dựng trên runtime đó. Ứng dụng tích hợp có thể sở hữu policy và storage.

Source `ProviderDef` thể hiện hai khác biệt đáng chú ý: `SESSION_BOUND` và `RUNS_OWN_TOOL_LOOP`. Một runtime có session riêng không nên bị dùng chung tùy tiện; engine tự chạy tool loop cần được nhận diện rõ.

Đề xuất tách `EngineAdapter` khỏi `ModelProvider`. Codex/Claude/agy là coding runtime; một API model thuần chưa phải coding agent. License repository: **Apache-2.0**. Chưa đưa oi-kit alpha vào core; có thể thử nghiệm sau nếu cần engine API-native.

## 6. OpenHands SDK: tách core khỏi ứng dụng

Nguồn đã đọc: [README](https://github.com/OpenHands/software-agent-sdk/blob/cf8158bc25f5552c50ad131a5f0ce2dbc297789b/README.md), [CONTRIBUTING](https://github.com/OpenHands/software-agent-sdk/blob/cf8158bc25f5552c50ad131a5f0ce2dbc297789b/CONTRIBUTING.md), [architecture overview](https://docs.openhands.dev/sdk/arch/overview), [Conversation factory](https://github.com/OpenHands/software-agent-sdk/blob/cf8158bc25f5552c50ad131a5f0ce2dbc297789b/openhands-sdk/openhands/sdk/conversation/conversation.py), một phần [conversation state](https://github.com/OpenHands/software-agent-sdk/blob/cf8158bc25f5552c50ad131a5f0ce2dbc297789b/openhands-sdk/openhands/sdk/conversation/state.py), [SDK license](https://github.com/OpenHands/software-agent-sdk/blob/cf8158bc25f5552c50ad131a5f0ce2dbc297789b/LICENSE).

Tài liệu tách SDK, tools, workspace và agent-server. Source `Conversation` chọn local hoặc remote implementation theo workspace. Đây là mẫu hữu ích để giữ workflow ổn định khi chuyển nơi thực thi.

CONTRIBUTING mô tả bài học coupling: nhu cầu của CLI, web hoặc Cloud lọt vào core làm thay đổi hành vi ở nơi khác. Với Harness, domain không nên biết người gọi là TUI hay API; môi trường phải đi qua capability và execution interface rõ ràng.

SDK và [OpenHands application LICENSE](https://github.com/OpenHands/OpenHands/blob/main/LICENSE) đã xem ghi **MIT**. Chưa audit mọi thư mục/dependency. Đề xuất học boundary; không đưa Python SDK thành phụ thuộc của domain Rust.

## 7. OpenHands Automation: lifecycle ngoài agent

Nguồn đã đọc: [repository/README](https://github.com/OpenHands/automation), [license](https://github.com/OpenHands/automation/blob/main/LICENSE), cùng mô tả ownership trong README SDK.

Automation được tách riêng để quản lý lịch, sự kiện và dispatch conversation tới Agent Server. README ghi **beta**. Điều đáng học là sự phân chia giữa nguồn công việc và coding runtime, thay vì mọi trigger trực tiếp tạo một phiên agent.

Áp dụng: prompt, Markdown, GitHub và repository analysis cùng tạo `WorkRequest` có provenance, qua bước chuẩn hóa rồi mới thành task được phép thực thi. Discovery không tự trở thành quyền merge/deploy. License: **MIT**. Đây là khảo sát tài liệu, chưa đọc implementation scheduler của repository này.

## 8. ACP: chuẩn giao tiếp tùy chọn

Nguồn đã đọc: [overview](https://github.com/agentclientprotocol/agent-client-protocol/blob/927e31867b31b1e3c961c7edee7e3680b90be718/docs/protocol/v1/overview.mdx), [schema repository](https://github.com/agentclientprotocol/agent-client-protocol), [official Rust SDK](https://github.com/agentclientprotocol/rust-sdk/blob/4656755a625c6747ecde84b3358a0a9e8af9f9b0/README.md), [license](https://github.com/agentclientprotocol/agent-client-protocol/blob/927e31867b31b1e3c961c7edee7e3680b90be718/LICENSE).

ACP định nghĩa JSON-RPC giữa client và coding agent: initialize, capability negotiation, session, prompt, update và cancel. Tài liệu SDK phân biệt stable-v1 và draft-v2; không suy ra wire compatibility chỉ từ số phiên bản crate/schema.

Harness có thể triển khai ACP như một adapter bên cạnh CLI và App Server. Protocol không thay thế workflow persistence, sandbox hoặc acceptance contract. MCP phục vụ công cụ/ngữ cảnh; ACP phục vụ quan hệ client–coding-agent. License đã xem: **Apache-2.0**. Cần conformance test và kiểm tra capability của từng engine trước khi bật.

## 9. LangGraph và Temporal: phục hồi đúng nghĩa

**LangGraph:** đã đọc [fault tolerance](https://docs.langchain.com/oss/javascript/langgraph/fault-tolerance), [checkpoint README](https://github.com/langchain-ai/langgraph/blob/3e3dbd42c5329dd404669ccd923c005c814bee3a/libs/checkpoint/README.md), [JS license](https://github.com/langchain-ai/langgraphjs/blob/main/LICENSE), [checkpoint license](https://github.com/langchain-ai/langgraph/blob/3e3dbd42c5329dd404669ccd923c005c814bee3a/libs/checkpoint/LICENSE). Các license được xem ghi **MIT**.

Retry chạy lại node; external side effect không tự xảy ra đúng một lần. Key chống lặp phải được lưu bền trước tác động, và hệ thống đích phải thực sự hỗ trợ deduplication. Mất acknowledgement cần trạng thái chưa xác định và đối chiếu bên ngoài trước khi làm tiếp.

**Temporal:** đã đọc [workflow definition](https://docs.temporal.io/workflow-definition), [activity definition](https://docs.temporal.io/activity-definition), [server README](https://github.com/temporalio/temporal), [license](https://github.com/temporalio/temporal/blob/main/LICENSE). License server: **MIT**. Workflow cần deterministic để replay; I/O và LLM nằm ở Activity. Activity có thể thực thi lại khi kết quả chưa được ghi nhận.

Docs hiện có Rust examples; chưa đánh giá maturity SDK. Hoãn Temporal ở MVP vì phạm vi vận hành, không vì giả định thiếu Rust. Với state machine tự xây, cần version workflow, journal, operation ID, reconciliation và fault injection; một file checkpoint chưa đủ chứng minh crash safety.

## 10. Ánh xạ vào 12 lựa chọn dự án

| Yêu cầu | Quyết định từ khảo sát |
|---|---|
| 1. Xuyên suốt SDLC | Task, acceptance và release là domain riêng, tách session engine |
| 2. Windows/Linux/macOS | Execution capability theo OS; không đồng nhất sandbox chỉ vì code biên dịch được |
| 3. TUI/Web/API/MCP | Một application API; giao diện là adapter |
| 4. Commit đến deploy theo policy | External operation có intent bền, authorization và reconciliation |
| 5. Nhiều agent, routing, failover | Engine capability; ownership workspace; handoff chuẩn hóa |
| 6. Nhiều nguồn công việc | Intake có provenance và deduplication trước dispatch |
| 7. Nhiều repo, nhiều lĩnh vực | Project chứa repository graph; verification provider theo loại dự án |
| 8. Nghiệm thu bằng bằng chứng | Gate độc lập coding runtime; kết quả gắn candidate và contract |
| 9. Session và memory | Engine session là optimization; task history và project memory thuộc Harness |
| 10. Policy, sandbox, credentials | Control plane khác execution plane; policy chỉ hữu hiệu khi có enforcement |
| 11. Model, quota, chi phí | Model/provider khác engine; usage có thể unknown, không tự điền bằng 0 |
| 12. MVP tới distributed | Local daemon trước; thiết kế port để thêm worker sau khi contract ổn định |

## 11. SOLID và tiêu chí chọn dependency

SOLID nên thể hiện bằng các boundary kiểm chứng được. Domain không phụ thuộc database, CLI vendor hoặc web framework. Application định nghĩa port hẹp; adapter triển khai port; composition root lắp chúng. Không tạo một trait lớn bắt mọi engine có tính năng không hỗ trợ.

Tách crate khi có ranh giới dependency, ownership hoặc khả năng sử dụng độc lập thực tế. Không nhân bản hai mươi crate rỗng để mô phỏng sơ đồ kiến trúc. Thay engine cần contract test; thay storage cần kiểm tra transaction/recovery; thay sandbox cần test enforcement trên OS tương ứng.

Trước khi thêm dependency: chốt nhu cầu, đối chiếu license của phiên bản cụ thể, kiểm tra API, maintenance và platform, thử failure path, ghi ADR. Với source được lấy lại, giữ attribution theo license. Với thiết kế chỉ tham khảo, ghi nguồn và lý do để người triển khai hiểu quyết định.

## 12. Công việc khảo sát tiếp theo

1. Pin phiên bản CLI và ghi fixture giao thức thực tế cho Codex, Claude Code, `agy`.
2. Kiểm tra resume, cancel, quota và permission denial trên từng môi trường hỗ trợ.
3. Thực nghiệm cùng task cho single agent, deterministic gates và multi-agent; đo chi phí trên task được nghiệm thu.
4. Chạy crash injection quanh process spawn, candidate freeze, push/PR và ghi kết quả.
5. Chỉ đánh giá oi-kit/Temporal sâu khi nhu cầu API-native engine hoặc distributed worker xuất hiện.

Phần giá trị riêng phải tự xây là liên kết **yêu cầu → contract → candidate → verification → quyết định policy → tác động bên ngoài**. Các dự án tham khảo giúp thiết kế từng boundary; chúng chưa chứng minh toàn bộ chuỗi này đáp ứng tiêu chuẩn của người dùng.
