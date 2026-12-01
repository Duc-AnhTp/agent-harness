# Khảo sát cập nhật: Agent Harness, coding runtime và durable orchestration

**Ngày đối chiếu: 30/11/2026 (Asia/Bangkok).** Phạm vi: tài liệu chính thức và đặc tả repository công khai đọc trong lượt bàn giao; không clone/build/run các dự án ngoài, không so sánh benchmark thực nghiệm, không khẳng định các upstream đã qua security audit. Khảo sát pin commit trước đây vẫn nằm trong [RESEARCH](RESEARCH.md) và [upstream-lock](../references/upstream-lock.json); nguồn web dưới đây là snapshot tài liệu biến động, không thay thế pin đó. Không sao chép source hoặc bổ sung dependency.

## 1. Phân nhóm: không so sánh những sản phẩm khác lớp như cùng một loại

| Dự án / nguồn | Lớp hệ thống | Điều tài liệu công bố | Áp dụng cho Harness | Quyết định |
|---|---|---|---|---|
| [Symphony SPEC][S01] | Điều phối coding agent từ issue tracker | Poll, workspace theo issue, quyền sở hữu scheduler đơn nhất, retry/reconciliation, quan sát trạng thái; draft spec không yêu cầu DB scheduler bền hoặc sandbox mạnh | Giữ một coordinator, intake từ issue có provenance, retry có giới hạn; Harness cần durable claim và budget riêng | Học orchestration; chưa đưa tracker vào critical path MVP |
| [Codex exec][S02], [CLI reference][S03] | Coding runtime | Batch, JSONL lifecycle, structured output, explicit sandbox; config/trust/MCP ảnh hưởng quyền | Dùng runtime có sẵn thay vì viết lại tool loop; pin binary/help, decode terminal và usage, vô hiệu config/extension không tin cậy | Engine live đầu tiên sau compiler và isolation; không giả định flag chạy trên mọi version |
| [Claude Code headless][S04] | Coding runtime | `-p`, structured output, stream và permission options; CLI khác các SDK | Adapter riêng, test stream/permission/init/session; kiểm quyền dùng tài khoản và provider terms | Engine thứ hai khi Codex E2E ổn định |
| [Goose / oi-kit][S05], [provider contract][S06], [reference][S07] | Runtime/provider library | Provider tách model, ứng dụng sở hữu storage và tool set; oi-kit còn alpha | Phân biệt API model với coding runtime tự điều phối; tránh hai vòng tool loop | Không thêm oi-kit alpha lúc này; cân nhắc khi có API-native use case |
| [OpenHands SDK architecture][S08], [SDK repo][S09] | Agent SDK và execution server | Tách SDK, tools, workspace và agent server; local/remote workspace khác deployment mode | Giữ Application API chung; execution adapter tách khỏi UI; chọn local trước | Học workspace boundary, không nhúng Python SDK hoặc thêm distributed server |
| [mini-SWE-agent][S10] / [SWE-agent][S11] | Coding agent tối giản và thực nghiệm | mini dùng shell/tool loop nhỏ, nhiều môi trường; upstream tự công bố kết quả benchmark | Đo task thật và baseline ít thành phần; không mặc định agent phức tạp tốt hơn | Tạo comparator thực nghiệm nhỏ; không dùng tỷ lệ upstream làm kết quả Harness |
| [Gemini 4 Neon guide][S12] | Model API / cross-model orchestration | Neon lập kế hoạch/đánh giá; Hydrogen xử lý bước; chaining interaction và implicit caching | Static role routes, handoff chuẩn hóa, giữ cache/session là tối ưu adapter | Sau một engine; không phụ thuộc tên model/region; không coi chaining là dispatch permit |
| [LangGraph persistence][S13] | Graph/checkpoint framework | Checkpointer theo thread, store xuyên thread; memory-only không bền qua restart | Tách native session khỏi durable task/run; checkpoint không thay evidence | Học contract replay; chưa thêm graph framework |
| [Temporal durable execution][S14], [Activities][S15] | Workflow platform | Event history/replay, activity có thể retry; khuyến nghị activity idempotent | Giữ intent/claim/result và outcome unknown; external target phải hỗ trợ dedup/reconcile | Không thêm service Temporal khi single-host SQLite đáp ứng; đánh giá lại nếu có nhu cầu distributed |
| [AutoGen termination][S16] | Multi-agent conversation | Termination theo message/token/timeout, tổ hợp điều kiện | Dừng theo deterministic budget và policy, không tin câu DONE | Chưa cần team chat/swarm hoặc router AI |
| [ACP v1][S17] | Client–agent protocol | JSON-RPC, capability negotiation, prompt/updates/cancel; session load tùy capability | Transport tùy chọn sau CLI; cancel request khác proof teardown | Hoãn; không thay durable journal, MCP hay acceptance |

## 2. Những điểm thay đổi so với khảo sát trước

- **Symphony gần bài toán intake/scheduler nhất**, nhưng spec là engineering preview dành môi trường tin cậy. Tracker/filesystem recovery không tương đương transaction authority của Harness. Không bỏ SQLite để bắt chước scheduler của Symphony.
- **Codex**: tài liệu hiện hành mô tả `codex exec --json`, schema và cấu hình trust; `--full-auto` đã được mô tả là không còn hỗ trợ. Không tự sửa argv theo docs mới khi chưa có binary pin và test conformance. `--trust` có thể cho nạp project MCP; không tự cấp trust cho repository không tin cậy. Không dùng chế độ bỏ sandbox/approval để vượt live blocker.
- **Claude Code** và SDK không đồng nhất quyền truy cập. CLI là lựa chọn tích hợp Rust nhỏ hơn nhúng SDK; xác thực của phiên bản và điều khoản sử dụng phải được operator xác minh. Không chuyển token đăng nhập cá nhân giữa engine.
- **Goose/oi-kit** cho thấy việc lựa chọn provider/model, tool runtime, lưu session là các ownership khác nhau. Không bắt `EngineSelection` phải đại diện cho cả model API và coding runtime bằng một trait khổng lồ.
- **Google**: hướng multi-model đáng tiếp thu về phân vai. Tài liệu mô tả prefix caching từ 4.096 token và yêu cầu continuation riêng, hạn chế region/customer. Đây là khả năng của API, không bảo đảm giảm chi phí theo một tỷ lệ cố định. Chỉ dùng `previous_interaction_id` khi phạm vi context và provider hỗ trợ; không dùng nó làm RunId, không đưa session Planner sang Evaluator độc lập hoặc cấp quyền resume của attempt khác.
- **mini-SWE-agent** là lời nhắc KISS: tối giản tool loop và kiểm bằng task thực. Kích thước demo không đo được độ an toàn, durability hay correctness của control plane. Harness không cần sở hữu tool loop thứ hai bên cạnh CLI engine.

## 3. Build vs reuse, theo hiện trạng v9

| Thành phần | Hiện có | Quyết định tiếp |
|---|---|---|
| Task/plan/approval | ADR 055 preflight; ADR 056 registry một bước | Tự giữ invariant; bind Run/Step/Attempt vào transaction hiện hữu |
| Tool loop / coding | Codex/Claude/agy decoder và fixture; chưa live | Reuse Codex executable có version/probe đã xác minh |
| Execution isolation | Linux guardian và bubblewrap source; chưa restricted conformance | Đánh giá bwrap/runner thực; không lấy process group hay provider flag làm sandbox chứng minh |
| Evidence and acceptance | Contract/owners/SQLite/collector/oracle | Tự giữ authority; independent checker thật trên candidate |
| Repair | Domain transition và retry primitives | Bounded sequential loop, chỉ retry safe outcome; chưa graph engine |
| Context | SessionScope + handoff proposal | Dùng artifact refs/digest; canonical state ở DB; cache adapter-specific |
| Delivery | Mục tiêu, chưa thực hiện | Patch trước; Git side effects broker có quyền và reconciliation sau |
| Distributed/remote/UI | Đặc tả | Hoãn theo YAGNI |

## 4. Thực nghiệm so sánh cần triển khai (chưa chạy)

Tập nhiệm vụ pin commit, acceptance criteria, trusted tests, cùng môi trường/timeout và budget. Chọn tối thiểu 3 loại: bug nhỏ, refactor bảo toàn hành vi, test âm (code sai nhưng engine tự báo thành công). Sau đó thêm quota/cancel/crash, prompt injection từ repository và thay đổi candidate sau freeze. Lưu mọi attempt kể cả fail/unknown, tách chi phí model khỏi harness overhead.

| Arm | Thiết kế | Mục đích |
|---|---|---|
| A | Một coding runtime, người vận hành duyệt patch; trusted tests ngoài runtime | Baseline chức năng nhỏ nhất |
| B | Harness một Builder + deterministic verifier | Đo giá trị durable control plane |
| C | Planner + Builder + independent Evaluator + verifier, cùng provider/model | Đo giá trị phân vai, không lẫn hiệu ứng khác model |
| D | Role routes theo năng lực (ví dụ Neon/Hydrogen khi có quyền) | Đo thêm giá trị multi-model |

Định nghĩa success = task có evidence accepted, không phải engine exit 0; false acceptance = candidate bị trusted oracle xác định sai nhưng hệ thống accept. Báo success rate trên toàn bộ trial, cost per accepted task (unknown tách riêng), p50/p95 latency, số repair, can thiệp, recovery correctness, phạm vi kiểm thử. Không chạy đi chạy lại chỉ để chọn lần tốt. Không dùng benchmark task thành công thay gate compiled regression <=3% trên từng critical metric. Chi phí/token ghi theo dữ liệu provider, không suy unknown=0. Chưa có số liệu arm A–D.

## 5. Nguồn đọc lần này

Ngày truy cập: 30/11/2026. URL chính thức hoặc repository của dự án; không sử dụng xếp hạng sao, lời quảng cáo hoặc kết quả benchmark ngoài làm chứng cứ dự án. Bản cũ có nghiên cứu source pin commit; lần này xác minh tài liệu công bố, không tái-audit mọi dòng source upstream. Xem [architecture handover](ARCHITECTURE_HANDOVER.md) cho kết luận trên code Harness.

[S01]: https://github.com/openai/symphony/blob/main/SPEC.md
[S02]: https://learn.chatgpt.com/docs/non-interactive-mode
[S03]: https://learn.chatgpt.com/docs/cli/reference
[S04]: https://code.claude.com/docs/en/headless
[S05]: https://goose-docs.ai/docs/oi-kit/
[S06]: https://goose-docs.ai/docs/oi-kit/concepts/providers/
[S07]: https://goose-docs.ai/docs/gdk/reference/
[S08]: https://docs.openhands.dev/sdk/arch/overview
[S09]: https://github.com/OpenHands/software-agent-sdk/
[S10]: https://mini-swe-agent.com/
[S11]: https://github.com/SWE-agent/SWE-agent/blob/main/docs/index.md
[S12]: https://docs.cloud.google.com/gemini-enterprise-agent-platform/models/guides/gemini-4-neon?hl=en
[S13]: https://docs.langchain.com/oss/python/langgraph/persistence
[S14]: https://docs.temporal.io/durable-execution
[S15]: https://docs.temporal.io/activities
[S16]: https://microsoft.github.io/autogen/stable/user-guide/agentchat-user-guide/tutorial/termination.html
[S17]: https://agentclientprotocol.com/protocol/v1/overview

## 6. ECC / ECC2 — source-pinned follow-up (01/12/2026, Asia/Bangkok)

Repository [affaan-m/ECC](https://github.com/affaan-m/ECC/tree/4adeee6732a12d1540f49a4d50a38ce8c97f9a53), MIT; commit `4adeee6732a12d1540f49a4d50a38ce8c97f9a53`. Reviewed the tree, selected Rust and JavaScript implementation, schemas/manifests and design docs. No external execution, installation or benchmark, no upstream code copied. ECC's configuration/skills layer and ECC2's Rust control plane solve different problems; [ECC2 README](https://github.com/affaan-m/ECC/blob/4adeee6732a12d1540f49a4d50a38ce8c97f9a53/ecc2/README.md) explicitly calls the latter an alpha.

| Evidence at pinned commit | Observation | Harness decision |
|---|---|---|
| [lean context manifest](https://github.com/affaan-m/ECC/blob/4adeee6732a12d1540f49a4d50a38ce8c97f9a53/manifests/context-profiles/lean@1.json) | Proposed three eagerly loaded skills; other skills routed; 8,000-token blocking budget; manifest alone does not activate a runtime | H05/H07: small trusted context manifest with exact digest; retrieve task-specific context, no default load of whole catalog |
| [context-gate implementation](https://github.com/affaan-m/ECC/blob/4adeee6732a12d1540f49a4d50a38ce8c97f9a53/scripts/hooks/context-gate.js#L1-L67) | Advisory by default; optional 90/96% checkpoint prompts; explicitly not a tool blocker or durable handoff receipt | H08: bounded checkpoint/resume based on committed run, candidate and evidence; prompt guidance never permission |
| [session adapter contract](https://github.com/affaan-m/ECC/blob/4adeee6732a12d1540f49a4d50a38ce8c97f9a53/docs/architecture/session-adapter-contract.md), [normalizers](https://github.com/affaan-m/ECC/blob/4adeee6732a12d1540f49a4d50a38ce8c97f9a53/scripts/lib/session-adapters/canonical-session.js#L429-L648) | Versioned cross-harness session snapshots | H07/H12: normalize observed engine sessions, capabilities and provenance; keep RunId/AttemptId independent of vendor session |
| [session store](https://github.com/affaan-m/ECC/blob/4adeee6732a12d1540f49a4d50a38ce8c97f9a53/ecc2/src/session/store.rs#L31-L49), [ECC2 README](https://github.com/affaan-m/ECC/blob/4adeee6732a12d1540f49a4d50a38ce8c97f9a53/ecc2/README.md) | SQLite persisted output with cursor-based dashboard refresh | H10/H11: incremental read projections; no UI ownership of lifecycle |
| [session manager](https://github.com/affaan-m/ECC/blob/4adeee6732a12d1540f49a4d50a38ce8c97f9a53/ecc2/src/session/manager.rs#L87-L120) | Due schedules queue a session then record schedule outcome; crash between effects needs explicit reconciliation | H08/H09: do not copy scheduling sequence as proof of atomic dispatch; retain intent/claim/fence and single writer |
| [verified work items](https://github.com/affaan-m/ECC/blob/4adeee6732a12d1540f49a4d50a38ce8c97f9a53/docs/architecture/verified-work-item-outcomes.md) | Registered validator, immutable artifact contract, failed/unknown evidence retained, completion recheck; first validator is documentation consistency only | H05: retain full acceptance contract and independent native oracle; no arbitrary validator command supplied by Builder |
| [harness_eval](https://github.com/affaan-m/ECC/blob/4adeee6732a12d1540f49a4d50a38ce8c97f9a53/ecc2/src/harness_eval.rs#L185-L580), [promotion transaction](https://github.com/affaan-m/ECC/blob/4adeee6732a12d1540f49a4d50a38ce8c97f9a53/ecc2/src/session/store.rs#L5716-L5808) | Content-addressed candidate, paired unique seeds, threshold/delta/win-rate gates, rollback/audit; current recorded measurements are operator assertions | H10/H12: compare pinned prompt/model/profile candidates on paired tasks; require independently collected actual measurements; never promote security policy from model score |
| [continuous learning](https://github.com/affaan-m/ECC/blob/4adeee6732a12d1540f49a4d50a38ce8c97f9a53/skills/continuous-learning-v2/SKILL.md) | Project-scoped observation and confidence-scored instincts, reusable skill proposals | H12 only: opt-in, redacted, scoped observations; operator-reviewed proposed skill versions and regression validation before promotion; no automatic policy, prompt authority or secret import |
| [bounded hook input](https://github.com/affaan-m/ECC/blob/4adeee6732a12d1540f49a4d50a38ce8c97f9a53/scripts/hooks/hook-input-limits.js#L1-L20) | Input bound and limited context scan | H06/H07: reuse existing bounded protocol and process IO, treat external hooks/config as untrusted; no installing third-party hooks in trusted verifier |

**Critical path unchanged:** H03/H04 bind approved plan/step/role/route to existing reservation and claim; H05 proves controlled end-to-end; H06 isolation and H07 live task. Context optimization cannot replace a transaction, trust boundary, evidence or acceptance. No additional services, crates, dependencies or scheduler introduced for this research. ECC2 may offer operator UX and evaluation ideas, not a reason to replace the current five-crate core.

**Experiment E (after baseline A–D):** pair the same task, base SHA, contract, approved engine/model/profile, token cap, environment and explicit seeds across (1) minimal task context and (2) bounded/routed context plus verified checkpoint. Report success, false acceptance, failures/unknown, context tokens, measured provider cost, p50/p95 latency, manual intervention, crash/replay correctness and per-seed wins. Preserve every attempt, require deterministic evidence and independent review, and use confidence intervals or an appropriate paired test rather than interpreting mean delta/win rate alone as statistical significance. No evidence currently supports a numeric advantage. Do not alter the existing compiled regression limit or rubric.

