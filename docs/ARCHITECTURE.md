# Kiến trúc Rust Agent Harness

> **Cập nhật ADR 057 — 30/11/2026.** Implementation baseline is ADR 056, schema v9; ADR 057 is a documentation refresh only. The current as-is/target separation, source findings and transaction design are in [ARCHITECTURE_HANDOVER](ARCHITECTURE_HANDOVER.md). The historic checkpoints below are not current executable evidence. Approval locks legacy dispatch; no plan-aware execution. Five crates remain authoritative.

**Checkpoint ADR 056 (candidate):** trusted local single-step approval bound to registered task, current policy, routes and full acceptance contract; append-only schema v9. Approval locks the legacy dispatch path. No plan-aware admission, engine or per-step acceptance yet. Compiler and native integration pending. See [Trusted Single-Step](TRUSTED_SINGLE_STEP.md).

**Checkpoint lịch sử — Architecture Excellence continuation / ADR 045–046.** `native_fixture::{policy, run_command}` sở hữu recipe cố định; CLI và controller tạo request typed trước effect, dùng cùng scope/contract/budget, vẫn tự wiring ports và principal. Controller client kiểm semantics của reply, không đồng nhất transport success với command success. Evidence gates kiểm đúng boolean/containment, named test cases, exact binary identity và RSS từng trial. Chưa biên dịch Rust; giữ BLOCKED. [Báo cáo](ARCHITECTURE_CONTINUATION_REPORT.md).

**Checkpoint lịch sử — Architecture Excellence candidate / ADR 043–044.** Generic process receipt thuộc module `process_receipt`; driver encode digest/bytes một lần. `native backup` dùng explicit read-only snapshot không migrate nguồn. CI receipt v2 và benchmark verifier gia cố source/binary/log binding. Năm crate và tám migration không đổi. Rust integration, full benchmark và independent approval còn pending. Xem [báo cáo](ARCHITECTURE_EXCELLENCE_REPORT.md).

**Historical foundation strengthening candidate / ADR 042:** `NativeWorkflowStore` composes seven workflow methods; `BuilderAbandonmentStore` excludes synthetic settlement. Status/native inspect use read-only current-schema store; explicit `harness migrate` handles old schema. SQLite native receipt, metering and observation transaction are distinct modules. `NativeReconciler` owns restart quarantine; CLI composes. See [rubric](ARCHITECTURE_RUBRIC.md). Rust compilation and behavioral conformance pending; do not treat this candidate as accepted.


**Checkpoint lịch sử — architecture foundation refactor candidate.** Xem [quy chuẩn kỹ thuật bắt buộc](ENGINEERING_PRINCIPLES.md), [báo cáo refactor](ARCHITECTURE_REFACTOR_REPORT.md) và ADR 040. Năm crate, schema v8, Cargo.lock và CLI contract giữ nguyên; phân tách capability, CQS inventory, execution driver và SQLite startup/projection. Source mới chưa được nghiệm thu Rust/native/benchmark; không mở capability mới.

**Checkpoint lịch sử — Independent review repair candidate:** migration 0008, guardian controlled Linux, parser `/proc` dạng bytes, fault plan QA và tối ưu migration-history query đã sửa source. **18 gate đạt / 8 unavailable / 0 failed; 212 Python/SQLite tests đạt; 20/20 historical v7 database copies upgrade + oracle pass.** Không có Rust/Cargo để biên dịch lại, 32 actual native fault cases và benchmark mới chưa chạy. Production và Round 2 vẫn BLOCKED. Các số 199 Rust, 214 Python, 20 fault cases phía dưới là **lịch sử của source v7 trước sửa**, không là nghiệm thu source hiện tại. Xem [báo cáo sửa độc lập](INDEPENDENT_REVIEW_REPAIR_REPORT.md) và [receipt mới](../.audit/independent-review-fix/final-ci/results.json).


**Historical: native E2E implementation candidate 0.2.1, 28/11/2026 (Asia/Bangkok).** Năm crate và hướng dependency được giữ nguyên. Native fixture đã có process thật, durable journal, snapshot, checker và decision; live engine, sandbox được attestation và remote CI vẫn là gate chưa nghiệm thu. [Báo cáo thực thi](NATIVE_E2E_IMPLEMENTATION_REPORT.md) là nguồn trạng thái của checkpoint đó; sơ đồ daemon/TUI/intake/delivery phía dưới vẫn mô tả đích M1+ khi chưa được đánh dấu implemented.

## Luồng native đã hiện thực ở source (current binary chưa kiểm chứng)

```mermaid
flowchart TB
  C["CLI / local controller"] --> A["NativeRunExecutor"]
  A --> O["Domain owners"]
  A --> J["NativeJournal / SQLite"]
  A --> P["ProcessSupervisor"]
  P --> B["Builder fixture"]
  B --> S["Git snapshot collector"]
  S --> V["Checker riêng"]
  V --> E["Trusted evidence collector"]
  E --> A
  A --> D["Atomic decision / accounting"]
  J --> R["Read-only independent oracle"]
  S --> R
  D --> R
```

`AttemptLease`/`VerificationLease` dùng để hydrate aggregate và kiểm scope/epoch/revision/fence; hydration không mint quyền spawn. `NativeDispatchPermit` chỉ được tạo khi SQLite commit claim mới, không Clone/Deserialize và không thể khôi phục từ snapshot đọc. Cùng một DB authority bảo vệ Builder và QA, còn authority của hai role được tách riêng.

`NativeBuilderStage`, `NativeCheckerStage` và `ProcessReceiptCodec` là ba contract riêng. `NativeExecutionDriver` giữ claim, spawn và receipt/effect/usage; coordinator giữ workflow. `ProcessSupervisor` chỉ quản lý process, `ProcessInventory` chỉ quan sát. `NativeDispatchJournal`, `NativeOperationReader`, `NativeObservationWriter` và `ContinuationStore` phân tách quyền. `NativeInventoryReader` chỉ đọc; `NativeReconciler` ghi reconciliation theo evidence. Không giữ transaction hoặc DB mutex qua subprocess. Các adapter native được chia theo process, IO, isolation, controller, snapshot, checker và từng transaction SQLite.

Collector export raw blob của commit/tree đã pin vào thư mục mới không có `.git`; không dùng shared writable checkout hoặc chạy hook/filter của repository. Frozen manifest được đối chiếu với bytes thật trước checker. Quyền read-only bằng filesystem là defense in depth của fixture; strong isolation cần restricted mount mà môi trường này chưa hỗ trợ.

Local controller có singleton file lock trước mở DB, typed command allowlist và same-user authenticated channel. Job thuộc controller, không thuộc kết nối client; ACK chỉ sau durable intent. Khi controller crash, claim không được replay. Khôi phục effect/usage còn thiếu và continuation thành process mới chưa được bật tự động.

## 1. Quyết định tổng thể

Xây dựng một nền tảng điều phối phát triển phần mềm xuyên suốt SDLC, với **Rust là ngôn ngữ của domain, điều phối, persistence, process supervision, policy, API và TUI**. Chọn modular monolith có ports/adapters, một daemon cục bộ làm chủ trạng thái, nhiều giao diện dùng chung application services. Tách execution worker theo process từ khi chạy code thật; phân tán worker qua máy khác là bước sau.

TUI, Web Dashboard, REST và MCP cùng quan sát một lịch sử thực thi. Đóng TUI không hủy công việc đang chạy trong daemon. Coding engine giữ vòng model/tool riêng; Harness quản lý task, môi trường, bằng chứng và quyền giao sản phẩm. Agent có thể đề xuất kế hoạch, sửa code và phân tích; việc đổi trạng thái có thẩm quyền do code Rust quyết định.

Kiến trúc giữ toàn bộ lựa chọn của chủ dự án và triển khai theo các milestone có gate. S1 đã thay coordinator đồng bộ/memory-only của S0 bằng aggregate riêng, async ports, authorization từ policy được lưu, typed evidence và SQLite transactional store. Engine execution/checker trong demo vẫn synthetic; sự tồn tại của database thật không biến demo thành kiểm chứng repository thật. Xem [trạng thái hiện thực](../IMPLEMENTATION_STATUS.md), [lộ trình](ROADMAP.md) và [khảo sát nguồn mở](RESEARCH.md).

## 2. Từ 12 lựa chọn đến trách nhiệm hệ thống

| Yêu cầu | Cơ chế kiến trúc |
|---|---|
| Xuyên suốt SDLC | Intake → plan → contract → implement → verify → integrate → release → observe; từng bước có artifact, quyền và điều kiện dừng |
| Windows/Linux/macOS | Core portable; ProcessSupervisor và ExecutionBackend riêng theo OS; support matrix dựa trên test thật |
| TUI/Web/REST/MCP | Một daemon, public protocol có version, các client không ghi database trực tiếp |
| Tự động đến deploy | EffectExecutor và approval theo policy; quality decision và delivery decision tách biệt |
| Nhiều engine và agent | Role assignment, capability routing, task DAG, worktree riêng, review độc lập, bounded failover |
| Nhiều nguồn công việc | Intake adapters biến prompt/Markdown/Issues/PR/Projects/repo discovery thành WorkItem có provenance |
| Nhiều repo/loại dự án | ProjectManifest, dependency graph, capability-based verification profiles và candidate đa repo |
| Nghiệm thu bằng evidence | Contract versioned, checker identity, artifact digest và candidate identity; gate bắt buộc dùng AND |
| Context và memory | EngineSession riêng, durable RunState, ProjectMemory có nguồn gốc, handoff, retrieval khi cần |
| Quyền và bảo mật | EffectivePolicy, xác minh isolation, credential scope, trusted-state boundary, scoped approval |
| Model/tài khoản/quota/chi phí | EngineProfile, ModelSelection, capability snapshot, usage ledger, budget reservation, unknown được giữ nguyên |
| MVP và mở rộng | 5 crate nền tảng có test; module trước, tách crate khi có lý do; plugin protocol và workers về sau |

## 3. Kiến trúc triển khai mục tiêu

```mermaid
flowchart TB
  subgraph clients["Giao diện và tích hợp"]
    T["TUI / CLI"]
    W["Web Dashboard"]
    M["MCP gateway"]
  end
  subgraph control["Daemon Rust có thẩm quyền"]
    A["Command API / event stream"]
    C["Workflow / scheduler"]
    P["Policy / approval"]
    D["State / journal / budgets"]
    G["Git / release executor"]
  end
  subgraph workers["Môi trường thực thi giới hạn quyền"]
    X["Process supervisor"]
    E["Codex / Claude / agy"]
    R["Workspace và candidate"]
    V["Build / tests / evaluator"]
  end
  T --> A
  W --> A
  M --> A
  A --> C
  C --> P
  C --> D
  C --> G
  C --> X
  X --> E
  E --> R
  C --> V
  R --> V
  V -->|"Evidence đã xác minh"| C
  P --> G
```

Sơ đồ trên là **kiến trúc mục tiêu**, không phải danh sách service đã chạy trong S1. MVP sẽ có một coordinator local; S1 cung cấp các boundary và persistence dùng để xây coordinator đó. Build, test, dependency install và ứng dụng do agent sửa phải chạy trong execution boundary phù hợp. Trusted collector nhận output như dữ liệu chưa tin cậy, kiểm bytes/provenance rồi mới ghi quyết định. Giao diện và engine không được có quyền tự đặt `accepted=true`.

## 4. Bounded contexts và Rust Workspace

### Năm crate được tạo ngay

| Crate | Sở hữu | Phụ thuộc được phép |
|---|---|---|
| `harness-domain` | Task/WorkflowRun/StepExecution/Attempt, contract/checker/coverage, VerifiedEvidence, gate, cause/certainty | `std`, không network/filesystem/database/runtime |
| `harness-application` | Authorizer, AuthorizedAttempt, async EngineProbe/EngineRunner/ExecutionSession, RunReader, RunRegistrationStore, BuilderStore, VerificationStore, RetryStore, AccountingStore, MaintenanceStore, native journal capabilities, ProcessSupervisor, ProcessInventory, stage/receipt contracts, VerificationCommit | Domain và `std`; không phụ thuộc Tokio/SQLite |
| `harness-adapters` | SqliteStore, canonical serialization/SHA-256, stored policy, native process/controller/snapshot/checker, synthetic execution và protocol decoders offline | Application/domain; Tokio, rusqlite, serialization/hash |
| `harness-protocol` | DTO có version cho boundary ngoài | Serialization; không serialize trực tiếp domain aggregates |
| `harness-cli` | Composition root, demo lưu bền và các command kiểm tra hiện có | Application/adapters/protocol/domain để dựng input hợp lệ |

Async ports S1 dùng `BoxFuture`, event stream có giới hạn, deadline và cancellation signal; engine completion khác acceptance. SQLite adapter dùng một connection được tái sử dụng cho mỗi store. Semaphore dùng chung giữa các clone giới hạn mặc định 64 operation đang chạy/chờ trước `tokio::task::spawn_blocking`; hết capacity trả `StoreError::Busy`. Permit sống trong blocking closure đến khi operation kết thúc. Không giữ transaction qua engine/network I/O. Bỏ future đang chờ không chứng minh transaction đã bị hủy: caller phải đọc lại run sau khi mất response. S1 chưa có process supervisor, daemon hoặc scheduler thực thi engine thật.

`StateStore` hiện chỉ là composition trait không khai báo method dành cho hai fresh-run coordinators. `RunReader` tách query; `RunRegistrationStore`, `BuilderStore`, `VerificationStore` và `RetryStore` sở hữu các command theo nghiệp vụ. Không còn `save(Task)` thay nguyên aggregate. Mỗi command mutation ghi state và journal liên quan trong cùng transaction; verification commit còn ghi artifact/invocation/evidence/decision, còn start attempt giữ budget trước execution. SQL có composite foreign keys, CAS/fence preconditions, immutable records và guards; Rust vẫn phải xác thực policy, provenance và hash bytes. Các bảng operation/outbox/approval/lease là nền schema cho tác động ngoài về sau, chưa có broker phát hành hoạt động.

### Ownership và accounting đã được làm rõ trong vòng hiện hành

`WorkflowRun::start()` mở workflow nhưng chưa gán một attempt làm owner. `bind_attempt(&attempt, expected_epoch)` chỉ nhận Prepared attempt, kiểm run scope, epoch và lịch sử ID, rồi trả `ExecutionOwner`. `await_verification` và `record_failure` yêu cầu owner này. Repair giữ epoch và các ID cũ. Token là domain identity, không phải quyền spawn; domain aggregate chưa được hydrate trực tiếp bởi RunExecutor/SQLite. QA ownership trong runtime tiếp tục do durable verification claim bảo vệ; chưa có VerificationOwner domain riêng.

`AccountingStore` nhận scoped sample và bảo đảm event identity, baseline, observed budget và journal commit cùng nhau. Types nằm ở application; các đường import cũ được reexport để giữ compatibility. Counter thiếu giữ Unknown. Một sample ACK hoặc tổng counter hiện có không chứng minh provider đã gửi toàn bộ usage cuối phiên.

Migration 0006 kiểm exact arithmetic của delta/cumulative, baseline không được tiến độc lập khỏi event, không đổi owner session khi chưa có continuation authority, và chặn integer overflow. AFTER INSERT cập nhật baseline/budget cùng statement; lỗi journal trong transaction của adapter rollback cả ba. Preflight từ chối dữ liệu v5 không nhất quán thay vì sửa lịch sử. Native settlement/reconciliation vẫn cần receipt và authority riêng.

Mở một database đã ở schema hiện hành là đường đọc: version, toàn bộ migration digests và foreign keys được kiểm trong cùng DEFERRED snapshot. Nếu cần nâng schema, store đóng snapshot, lấy IMMEDIATE transaction rồi đọc lại version/history dưới writer lock trước DDL. Không dùng version đọc trước đó để quyết định ghi. Startup tests kiểm current reader cùng writer chưa commit và hai starter nâng một file hiện hữu; chưa chứng nhận race giữa hai opener cùng tạo file mới và cùng chuyển WAL.

### Thành phần bổ sung theo nhu cầu

| Milestone | Thành phần | Khi nào tách thành crate |
|---|---|---|
| M1 | `harnessd`, process supervisor, workspace thật, nối SQLite store S1 với execution và artifact lifecycle | Daemon là binary riêng; adapter hạ tầng ban đầu là module |
| M2 | `harness-tui`, HTTP/IPC client, ba engine adapters thật dùng decoder S1 | TUI không kéo SQLite hoặc engine internals vào dependency tree |
| M3 | Verification profiles, scheduler, integration queue | Tách verification khi cần runners/dependency độc lập |
| M4 | REST handlers, MCP gateway, Web Dashboard | MCP có binary riêng nếu stdio lifecycle khác daemon |
| M6 | Worker protocol, plugin host, remote executor | Version/network/deployment boundary độc lập |

Không có crate `common` chứa mọi thứ. Không tách mỗi role thành một service. Cùng một engine có thể thực hiện các role khác nhau bằng session/workspace/policy khác nhau.

### SOLID cụ thể

**SRP:** domain giữ invariant; supervisor quản lý tiến trình; decoder hiểu provider stream; gate quyết định chất lượng. **OCP:** thêm engine hoặc verification profile qua port, không sửa `match engine_name` khắp workflow. **LSP:** cùng adapter conformance suite; capability không có phải trả unsupported, không im lặng bỏ yêu cầu. **ISP:** tách probe, launch, session, usage, snapshot, verification, effect execution; tránh một trait có hàng chục phương thức optional. **DIP:** application định nghĩa port, adapters phụ thuộc vào port; domain không import rusqlite, Axum hoặc Ratatui.

Enum phù hợp cho trạng thái hữu hạn; trait dùng cho boundary có thể thay thế. Dùng generic hoặc enum trong hot path, `dyn Trait` tại runtime composition khi cần. Tránh một `Arc<Mutex<AppState>>` toàn cục; giữ owner theo run và channel có giới hạn. Không giữ lock hoặc transaction database qua lệnh CLI/network dài.

## 5. Domain model và invariant

| Entity/value | Ý nghĩa |
|---|---|
| `Project` / `Repository` | Nhóm repo, hướng dẫn, dependency và profile kiểm chứng |
| `WorkItem` / `PlanRevision` | Yêu cầu gốc, provenance, phạm vi và DAG đã được duyệt theo policy |
| `Task` | Định nghĩa yêu cầu có version và lifecycle Draft/Active/Archived; sửa định nghĩa tạo revision mới |
| `WorkflowRun` | Một lần workflow trên task revision đóng băng; giữ candidate và acceptance decision riêng |
| `StepExecution` | Một bước trong run, có identity, lifecycle và lịch sử attempt riêng |
| `Attempt` | Một lần engine thực thi, gắn budget, role, workspace và capability snapshot |
| `EngineProfile` / `SessionRef` | Engine + phiên bản + tài khoản/profile + model; session được namespace |
| `AcceptanceContract` | Tiêu chí, authorized checker, expected coverage, evidence rules, version/digest |
| `CandidateManifest` | Tập nội dung thực tế của tất cả repo và môi trường được kiểm |
| `RawEvidence` / `VerifiedEvidence` / `AcceptanceDecision` | Report đầu vào → dữ liệu đã ingest đúng scope/invocation/artifact → quyết định bất biến |
| `OperationIntent` / `Approval` | Side effect có target, payload digest, scope và outcome |
| `UsageObservation` / `BudgetReservation` | Số đã dùng, cách đo, phần đã giữ trước khi dispatch |

Invariant bắt buộc:

1. Một candidate/run không được accepted nếu thiếu bất kỳ criterion bắt buộc nào.
2. Evidence phải khớp contract, candidate, attempt, checker và invocation; cũ, skip hoặc blocked không thành pass.
3. Agent completion không tự đổi run thành accepted; accepted không có nghĩa integrated hoặc released.
4. Chỉ một writer hợp lệ cho resource tại một thời điểm; stale revision/lease không được commit state.
5. External action có durable intent trước khi dispatch; missing acknowledgement dẫn tới unknown.
6. Workflow resume không reset budget, số attempt, approval revocation hoặc giới hạn policy.
7. Engine switch không giảm isolation hoặc mượn session native của engine khác.
8. Thay đổi nội dung sau QA làm mất hiệu lực evidence liên quan; cleanup cũng là một thay đổi.

S1 hiện thực các invariant về scope/contract/checker/invocation, metadata và artifact bytes, stored-policy authorization, state+event+decision transaction, budget xuyên reopen và CAS/fence preconditions. Các tests gồm negative fixtures và SQLite file thật; xem mức kiểm chứng chính xác trong status. Fencing ở đây ngăn stale database writes, chưa dừng được process cũ hoặc bảo vệ filesystem. Recovery engine/process thật, external-operation reconciliation và OS isolation vẫn phải đạt gate M1/M5.

Acceptance contract S1 có criterion description, pinned checker ID/version/digest, expected result nhỏ (`ExitCode`, `Boolean`, `ExactText`) và tập coverage có tên. Canonical definition được hash bằng SHA-256. `VerifiedEvidence` chỉ được tạo qua validation và re-ingest ở transaction boundary; artifact digest được đối chiếu bytes. Synthetic checker vẫn có provenance synthetic, không chứng minh build/test của sản phẩm thật. Expected coverage là nghĩa vụ phải quan sát, không phải phần trăm do Builder tự khai để bù lỗi khác.

Authorization S1 bắt đầu từ principal do trusted composition root thiết lập và policy registry của project. Client DTO không chứa effective policy; grant nội bộ có constructor private, và store kiểm lại policy hiện hành trước reservation. Policy snapshot ban đầu của run được giữ bất biến. Grant cũ bị từ chối khi policy thay đổi; attempt mới phải được cấp quyền theo policy hiện hành và claim dispatch phải khớp policy đó. Multi-user authentication, secret broker và OS enforcement của daemon là bước sau, chưa được chứng minh bởi type boundary nội bộ.

## 6. Workflow, review độc lập và song song

Thiết kế mục tiêu M1+ có workflow versioned và task DAG; vòng repair và replan có giới hạn. DAG không cho cycle ẩn; vòng lặp được mô tả bằng primitive bounded loop. Mỗi run pin workflow version, policy snapshot và plan revision. Sửa workflow giữa một run cần migration rõ ràng hoặc bắt đầu run mới. Các trường workflow version/plan revision và scheduler DAG chưa có trong persisted runtime hiện hành; hiện run giữ task/contract/policy và lifecycle tuần tự.

```mermaid
stateDiagram-v2
  [*] --> Ready
  Ready --> Running: grant và reservation
  Running --> AwaitingVerification: snapshot được đóng băng
  AwaitingVerification --> NeedsRepair: deterministic result mismatch
  AwaitingVerification --> Blocked: thiếu hoặc lỗi verification
  NeedsRepair --> Running: explicit repair và attempt mới
  AwaitingVerification --> Accepted: mọi gate bắt buộc đạt
  Running --> Blocked: auth quota protocol
  Running --> OutcomeUnknown: effect unknown hoặc partial
  AwaitingVerification --> OutcomeUnknown: không xác định tác động
  Accepted --> [*]
```

Biểu đồ mô tả run và gate của S1. Error cause và effect certainty là hai trục riêng: mismatch sản phẩm có thể cần repair; evidence thiếu, skipped, checker error hoặc coverage/scope lỗi dẫn tới blocked. Unknown/partial cần đối soát; S1 chưa có API tự retry/reconcile chúng. `Accepted` và `Cancelled` không mở lại. Quality decision bị từ chối vẫn bất biến; repair hợp lệ tạo attempt/candidate/decision mới và giữ lịch sử cũ.

SQL lưu projection của state machine qua command hẹp, không serialize toàn bộ aggregate Rust. S1 dùng một step row cho lát implementation/verification: build thành công đóng attempt; verdict sản phẩm bị từ chối có thể đưa step sang retryable bằng quyết định đúng scope. Prepared/cancel-request là trạng thái domain/execution contract; persisted intent là running trước dispatch. Sự khác nhau này phải giữ rõ khi mở rộng scheduler. Integrated/Released thuộc delivery aggregate tương lai; không nối chúng thành trạng thái của WorkflowRun hiện tại.

Multi-agent phân tích có thể dùng nhiều phiên read-only độc lập trên cùng snapshot. Reviewer nhận spec, contract, diff và evidence trước khi xem kết luận của reviewer khác; findings có severity, vị trí, bằng chứng và mức tin cậy. Một adjudication step giải quyết bất đồng. Không dùng majority vote để bỏ qua lỗi test hoặc vấn đề nghiêm trọng.

Multi-agent implementation dùng worktree riêng cho từng attempt, không ghi chung thư mục. Scheduler dựa trên dependency, resource locks, ngân sách và concurrency theo account. Integration queue áp patch theo thứ tự xác định; conflicts thành integration task, không tự ghi đè. Sau tích hợp phải dựng candidate mới và chạy affected/full suite theo contract.

Đối với nhiều repo, candidate là một manifest chứa tất cả revision liên quan. Các PR/merge ở nhiều repo không có tính nguyên tử mặc định. Release manifest pin artifact từng repo; theo dõi partial success và recovery/roll-forward. Không dùng trạng thái “project complete” khi chỉ repo đầu đã merge.

## 7. Nguồn công việc và quản lý scope

Prompt, Master Prompt, Markdown, Issues, PR và Projects đều đi qua `IntakeAdapter` để tạo WorkItem chuẩn. Lưu nguồn, revision, author, thời điểm lấy, liên kết và trust level. Repo discovery tạo đề xuất với bằng chứng, không tự cấp quyền mở rộng phạm vi. GitHub webhook phải verify signature và dedupe delivery ID; polling có cursor và conditional requests.

Planner xuất PlanRevision, tasks, dependencies, acceptance proposal, estimates và rủi ro. Controller kiểm schema và policy rồi đóng băng contract. Một agent không được sửa contract nhằm làm test pass. Thay requirement cần revision mới và quyết định ai có quyền duyệt; evidence trước đó được đánh giá lại.

`AGENTS.md`, `CLAUDE.md`, Issue body và nội dung repo là nguồn hướng dẫn/ngữ cảnh, không phải authority thay đổi host policy. Master Prompt là artifact có digest; không cần nhét cả project vào mọi lần gọi model.

## 8. Engine routing, quota và failover

Tách **role**, **coding engine**, **model**, **account profile** và **worker**. Engine đã có model/tool loop; API key chỉ là cách xác thực. Một model API thuần không tự trở thành coding agent: muốn hỗ trợ phải có `ApiAgentEngine` riêng, tools, loop và conformance suite.

Router lọc trước các điều kiện cứng: pin engine của người dùng, model capability, OS/backend, quyền, dữ liệu được phép gửi, auth, isolation, budget và concurrency. Sau đó chấm điểm bằng chất lượng đã quan sát trên task tương tự, thời gian, quota và chi phí có dữ liệu. Trọng số là cấu hình; không cứng hóa “model hãng A tốt nhất”. Nếu người dùng pin tuyệt đối thì auto-route không ghi đè; nếu cho fallback mới chọn ứng viên kế tiếp.

No-progress dựa trên failure signature lặp, diff hữu ích, acceptance coverage và hoạt động tools; im lặng không đủ chứng minh treo. Có backoff, cooldown, circuit breaker và max switches. Failover tạo attempt mới sau khi dừng/quarantine writer cũ, đối soát workspace và effects, tạo handoff. Usage ledger giữ chi phí cũ.

Quota/cost không biết được giữ `Unknown`, không biến thành 0. Subscription và API billing khác nhau. Reservation giữ ngân sách trước dispatch để agent chạy song song không cùng tiêu một hạn mức. Số đo cộng dồn được dedupe và chuyển thành delta theo session/sequence, không cộng lại khi resume. Xem [ENGINE_SPEC.md](ENGINE_SPEC.md).

## 9. Memory và context

Tách bốn loại dữ liệu:

| Loại | Authority và retention |
|---|---|
| Durable workflow state | Nguồn sự thật, transaction và audit; không được nén bằng LLM |
| Native engine session | Opaque reference, chỉ tái sử dụng khi profile/role/workspace phù hợp |
| Project memory | Facts/decisions/constraints có source, revision, confidence, visibility; facts và hypotheses tách riêng |
| Derived retrieval index | Cache có thể tái tạo, gắn repo revision; không authoritative |

Handoff có goal, plan revision, contract, candidate, thay đổi đã làm, checks đã chạy, lỗi còn, operation unknown, budget còn và bước tiếp theo. Summary phải dẫn source và giữ unresolved questions. Các claim không được biến thành fact chỉ vì được nhắc nhiều lần.

MVP dùng lookup theo path/symbol và full-text/lexical trước. Semantic retrieval chỉ thêm khi benchmark chứng minh lợi ích. Index phải tôn trọng project boundary, deletion, secrets exclusion và stale revision. Gửi code tới embedding provider cần policy dữ liệu tương ứng.

## 10. Kiểm chứng theo loại dự án

Verification là tập provider có capability, không phải một Playwright global. Profile Web dùng browser+API+DB và identity của server đang test. Mobile cần Android emulator hoặc macOS/iOS worker đúng capability; Rust controller chạy trên ba OS không có nghĩa mọi workload chạy được ở mọi OS. Backend/CLI dùng integration và contract tests. ML dùng dataset/model/environment version, seed, leakage checks và baselines. Nghiên cứu khoa học dùng tolerance, đơn vị, benchmark tham chiếu, validation vật lý và reproducibility; software tests đạt không chứng minh kết luận khoa học đúng.

Build/test runner trong execution boundary tạo JUnit/JSON/report; trusted parser kiểm số test được discover/run/skipped, expected test IDs, exit code, schema và artifact. AI evaluator bổ sung findings có dẫn chứng, không thay thế deterministic gate. Security/performance/architecture checks được bật theo profile và risk class để tránh mọi task nhỏ phải chạy tất cả suite đắt tiền.

Candidate manifest cần repo IDs, base/current refs, dirty/untracked bytes được bao gồm, dependency locks, relevant config, toolchain/image digest, fixtures, checker version và contract digest. Artifact gắn invocation ID; candidate server trả nonce/build ID để tránh kiểm nhầm app cũ. Hash phát hiện thay đổi; quyền ghi collector và chain of custody mới tạo provenance đáng tin.

## 11. Stack mục tiêu và build-vs-reuse

| Nhu cầu | Lựa chọn đề xuất | Lý do / giới hạn |
|---|---|---|
| Core | Rust enums, structs, traits, typed errors | Không class hierarchy hay mutable global state |
| Async / process | Tokio + cancellation token, OS-specific supervisor | Process kill phải bao tree; `kill_on_drop` chưa là recovery |
| CLI / TUI | clap / Ratatui + crossterm | Client mỏng, event stream có reconnect |
| HTTP / DTO | Axum, serde, JSON Schema/OpenAPI | API versioned; DTO không là database entity |
| MCP | Official Rust SDK `rmcp` | MCP transport riêng, cùng auth/policy/use cases |
| Persistence | S1: SQLite + rusqlite qua blocking worker; artifact BLOB theo digest trong transaction | Một host, một authority; artifact directory/retention quy mô lớn đánh giá tại M1/M3 |
| Logs | tracing, structured JSON; OTel khi cần | Redaction, bounded logs, correlated IDs |
| Git | Git subprocess có argv, controlled environment và broker-owned metadata/config | Kiểm hooks/filters/helpers/transport; không chạy config của candidate với delivery credentials |
| Browser QA | Playwright runner qua adapter | Không viết lại browser automation bằng Rust |
| Config | Canonical contract và stored policy đã có; TOML project/workflow là target | Không coi mẫu config target là parser/runtime S1 |
| Plugins | Versioned subprocess JSON-RPC trước; WASM xét sau | Không bắt ecosystem phụ thuộc Rust dynamic ABI |

S1 dùng clap/serde/serde_json, Tokio, rusqlite, SHA-256 và dependency test trong `Cargo.lock`; bản resolve thực tế là nguồn sự thật. Axum/Ratatui/MCP SDK, process sandbox, Git runner và Playwright runner vẫn là mục tiêu. Governance kiểm dependency mọi scope, nguồn/giấy phép/advisory và pin toolchain; kết quả local không thay CI ba OS. Xem [DEPENDENCY_GOVERNANCE.md](DEPENDENCY_GOVERNANCE.md).

### Plugin và distributed evolution

Plugin khai báo manifest version, capabilities, permissions và supported protocol; handshake conformance trước activation. Custom workflow không được phát sinh arbitrary host commands ngoài policy. Process plugin tách address space nhưng vẫn cần OS confinement khi plugin không đáng tin.

Remote workers đăng ký capability, nhận lease có expiry/fencing, xác minh candidate/contract và upload artifact theo digest. Coordinator duy nhất giữ approval và release credentials. Worker mất kết nối không tự lấy task mới. Không chia sẻ SQLite qua network filesystem; cân nhắc Postgres khi có nhu cầu nhiều coordinator. Chỉ đánh giá Temporal khi durable scheduling/HA/distributed complexity đủ lớn để bù chi phí vận hành.

## 12. Các quyết định chưa cố định

License code mới đã chốt **Apache-2.0**. Chưa chốt tên sản phẩm, framework Web, provider deploy, backend sandbox production trên từng OS hoặc mục tiêu GPU/mobile worker cụ thể. Đây không ngăn việc xây core. Chọn bằng ADR và spike ở thời điểm cần, không tạo dependency và tầng abstraction khi chưa có use case.

**Nguồn:** [RESEARCH.md](RESEARCH.md) ghi chi tiết module OSS đã đọc; [ENGINE_SPEC.md](ENGINE_SPEC.md) dẫn tài liệu CLI; [SECURITY_RECOVERY.md](SECURITY_RECOVERY.md) dẫn nguồn cho sandbox và retry. Các boundary, workflow và stack trong tài liệu này là đề xuất thiết kế, không phải kết quả benchmark sản phẩm.



## ADR 055 — Offline planning preflight slice (source only, uncompiled)

The new `harness-application::planning` validates operator role routes and structured plan proposals; `harness-adapters::plan_input` decodes local JSON and computes digests; `harness-cli` exposes `planning-context` and `check-plan`. The proposal has no durable authority, no session handover, no accepted evidence and no readiness implication. Existing five-crate dependency direction, policy registry and acceptance owner are unchanged. See [workflow](ROLE_ORCHESTRATION.md) and ADR 055.
