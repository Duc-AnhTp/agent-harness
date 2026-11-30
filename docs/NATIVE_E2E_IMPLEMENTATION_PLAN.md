# Kế hoạch thực thi Native End-to-End — Rust Agent Harness

**Baseline:** S1.1 v0.2.1 Round 1 compiled maintenance candidate, 28/11/2026 (Asia/Bangkok).  
**Trạng thái hiện hành:** đã triển khai controlled native fixture và các boundary cốt lõi; **toàn bộ native/live plan chưa được nghiệm thu**. Xem [báo cáo thực thi](NATIVE_E2E_IMPLEMENTATION_REPORT.md) và work items cho bằng chứng local, blocker và phạm vi chưa hoàn tất. Các acceptance criterion dưới đây được giữ nguyên.  
**Nguồn trạng thái:** [Audit loop](../.audit/REFACTOR_LOOP_STATE.md) · [Báo cáo thực thi](NATIVE_E2E_IMPLEMENTATION_REPORT.md) · [Work items kiểm chứng bằng máy](../planning/native_e2e_work_items.json).  
**Nguyên tắc:** Không nâng điểm hoặc gỡ hard-cap chỉ vì tài liệu đã hoàn thành. Mọi bước phải có source SHA, lệnh thực thi, output, expected/actual, reviewer và rollback.

## 1. Mục tiêu, phạm vi, chống scope creep

### Năng lực tối thiểu phải đạt

Trên **một repository fixture an toàn**, **một controller local**, **một engine thực** (ưu tiên Codex nếu live probe tương thích), **một worktree cô lập** và **một checker thực độc lập**, hệ thống phải:

1. Xác thực principal/policy, scope, budget và phép toán trước khi ghi state; từ chối là zero-side-effect.
2. Persist intent, revision/epoch/fence, reservation và claim hợp lệ **trước** khi tạo process.
3. Supervisor spawn bằng argv và cwd cố định, giới hạn tài nguyên, thu/giới hạn stdout-stderr, quản lý cây process, timeout/cancel, đóng handle; không cho child đọc credential/control DB.
4. Tạo candidate từ Git snapshot bất biến; ghi digest/manifest do trusted collector tự tính. Đầu ra Builder chưa đáng tin.
5. Chạy checker không cùng authority/credential/worktree ghi với Builder; lập evidence có invocation identity, checker/version/environment, contract/candidate digest.
6. Chỉ `Accepted` khi toàn bộ mandatory checks hoàn tất, không skip, không stale, không có conflict; terminal usage có receipt có nguồn; không lấy câu "DONE" hay exit 0 làm bằng chứng nghiệm thu.
7. Sau kill/restart/mất ACK, **không spawn lại mù**. Đối soát process/effect/usage/permit; nếu chưa chứng minh được thì giữ `OutcomeUnknown / NeedsReview`, cô lập tài nguyên và ngăn retry.
8. Chạy 1-worker/4-worker benchmark bằng release binary native, đo latency, throughput, RSS/allocator, budget, lỗi và false completion; không dùng synthetic benchmark làm proxy cho kết quả production.

### Ngoài phạm vi lát M1 đầu tiên

Không thêm TUI/Web/REST/MCP, remote worker, multi-engine routing, tự push/merge/deploy, full LLM benchmark, API key broker hoặc nâng lên distributed orchestration ở lát này. Giữ engine còn lại ở chế độ offline conformance cho tới khi profile đầu tiên có chứng cứ vận hành. Không tự cho phép toàn bộ OS chỉ vì Linux pass. Không tự cài toolchain, engine hoặc cấp credential trên máy người dùng.

## 2. Hiện trạng đúng từ source

- Năm crate: `harness-domain` không IO; `harness-application` sở hữu port; `harness-adapters` sở hữu SQLite và offline engine; `harness-protocol` là DTO; `harness-cli` là composition root. **Không tách crate thứ sáu chỉ để có tên đẹp.**
- `crates/harness-application/src/run_executor.rs::RunExecutor::run_once` là luồng sequential, dùng `ImplementationStage` và `VerificationStage` synthetic; chưa có native stage.
- Domain đã có `ExecutionOwner` scope+epoch; DB có current owner/revision/fence và Builder/QA claim. Chưa hydrate aggregate từ persisted state, chưa có domain `VerificationOwner` riêng.
- `crates/harness-adapters/src/sqlite/{registration,dispatch,verification,recovery,accounting,maintenance,store}.rs` đã chia transaction theo hành vi; `StateStore` vẫn tương đối rộng, còn một số trách nhiệm chỉ nên nhìn thấy qua use-case hẹp.
- `0006_accounting_invariants.sql` kiểm invariant tại SQLite; `AccountingStore` đã ở application; chưa nối terminal receipt live engine.
- `SqliteStore` giới hạn 64 operation/instance và clone, không phải global multi-process admission; không dùng nhiều process như nhiều controller cạnh tranh DB để thay daemon.
- CLI synthetic, Rust/Python local và scoped release benchmark đạt ở vòng trước. **Chưa có remote CI run của đúng phiên bản này, chưa có native E2E, crash reconciliation hoặc hệ thống production.**

## 3. Kiến trúc đích: modular monolith + process isolation

```mermaid
flowchart TB
  CLI[CLI / tương lai TUI-Web] --> APP[Application command handler]
  APP --> AUTH[Policy/authorization]
  APP --> OWN[Owner/epoch/attempt + use-case coordinator]
  APP --> ST[(Durable Sqlite journal / claims / usage)]
  OWN --> ST
  OWN --> SUP[ProcessSupervisor port]
  SUP --> OS[OS adapter: Linux / Windows / macOS]
  OS --> ENG[Engine process trong workspace cô lập]
  ENG --> SNAP[Candidate collector: Git/tree + bytes hash]
  SNAP --> VER[Verification coordinator]
  VER --> CHECK[Independent checker process, read-only candidate]
  CHECK --> EVD[Trusted evidence collector]
  EVD --> ST
  ENG --> USG[Terminal usage decoder + accounting port]
  USG --> ST
  ST --> REC[Recovery reconciler / manual-review queue]
  REC --> OWN
```

Các node là **ranh giới trách nhiệm mục tiêu**, không phải service đã triển khai. Một controller là authority duy nhất đối với SQLite và dispatch; worker/CLI không được mở DB trực tiếp khi daemon được bật. Process supervisor thuộc adapter OS, không phải domain. Mọi external side effect chạy **ngoài transaction**, nhưng có durable intent trước I/O.

### 3.1. Bản đồ sở hữu thay đổi, không tăng crate

| Crate/module | Trách nhiệm cần thêm/sửa | Giới hạn phụ thuộc |
|---|---|---|
| `harness-domain/src/task.rs`, `scope.rs`, `identifiers.rs` | `ExecutionOwner` sau hydration, `VerificationOwner`, typed attempt/verification/effect identity; tập invariant thuần | Không Tokio, filesystem, rusqlite, command spawn |
| `harness-application/src/execution.rs` | `ProcessSupervisor` port, request/receipt/event/cancellation; `DispatchPermit` move-only | Domain + `std`, BoxFuture; không gọi `std::process::Command` tại application |
| `harness-application/src/run_executor.rs` | Tách use cases: prepare, dispatch, collect, finalize, reconcile. Điều phối **không** mượn DB transaction trong khi chờ engine | Chỉ gọi port cần thiết theo tình huống |
| `harness-application/src/persistence.rs` | Tiến dần từ `StateStore` rộng sang `RunReader`, `DispatchJournal`, `VerificationJournal`, `RecoveryJournal`; có adapter tương thích giai đoạn chuyển tiếp | Không đổi toàn bộ public API một lần |
| `harness-application/src/accounting.rs` | Typed usage observation/terminal receipt/continuation grant, không tự chứng nhận đủ hóa đơn | Không chấp nhận `None` như `0` |
| `harness-adapters/src/sqlite/*` + migrations | Forward-only operation intents, observations, claims, CAS, settlement và reconcile receipt | Atomic short transactions; không DB lock qua engine |
| `harness-adapters/src/native/*` (mới, trong crate hiện có) | OS ProcessSupervisor, process group/job object, output pipe bounds, isolation conformance | OS-specific code/tính năng gate riêng |
| `harness-adapters/src/engine_protocol/*` | Live decoder/version probe, terminal event semantics, cancellation/quota | Input từ child không tin cậy |
| `harness-adapters/src/git/*` (mới) | Snapshot, detached worktree, content hash, safe candidate collector; chặn hooks/filters trong trusted context | Builder không quản lý credential của broker |
| `harness-adapters/src/checker/*` (mới) | Checker process ở read-only snapshot, bounded evidence collector | Không dùng claim/credential của builder |
| `harness-cli` | `native probe`, `native run` chỉ bật theo capability; `status`, `reconcile` fail-closed | Không cho CLI tự mint principal và effect authority từ input không tin |
| `harness-protocol` | DTO versioned cho identity, receipt, reconcile; tránh serialize thẳng aggregate | Đảm bảo backward compatibility hoặc migration rõ ràng |

**Quy tắc refactor:** tạo interface khi ít nhất một behavior/test chứng minh ranh giới thực; không triển khai DI container/phần mềm workflow mới. Không tự đổi SQLite sang PostgreSQL/Temporal; đánh giá sau khi single-controller profile đạt và có benchmark. Không dọn code cũ nếu chưa chứng minh dead/unreferenced và không phá bất biến đã kiểm.

### 3.2. Durable authority model

`OwnerToken = (project_id, run_id, step_id, attempt_id | verification_id, epoch, revision, fence, policy_digest, scope_digest)`. Đây là **bản mô tả**, không phải cấu trúc đã có đủ trường. Không tin token tự tạo từ payload. Token được mint từ transaction kiểm current owner; application không sử dụng một lease reloadable làm quyền spawn. `VerificationOwner` mang candidate/contract/checker profile và claim identity riêng. Đối với mỗi logical operation, tối đa một durable claim hợp lệ; **không suy ra tối đa một OS side effect trong mọi crash**.

Trong SQLite: `BEGIN IMMEDIATE`; CAS expected revision/fence/current policy/attempt, reserve budget và append intent; commit; transaction thứ hai claim nếu permit hợp lệ; chỉ sau claim mới spawn. Nếu ACK về claim bị mất thì đọc durable operation state trước, **không chạy lại** vì caller không nhận được permit. Stale owner không được ghi observation/settlement. Stale process cũng không được giữ quyền ghi filesystem/control-state thông qua cơ chế isolation ngoài DB.

### 3.3. Trạng thái operation và crash transition

| Trạng thái bền | Ý nghĩa | Hành động hợp lệ |
|---|---|---|
| `Prepared` | Intent/reservation đã commit, chưa claim | Claim dưới CAS hoặc cancel có chứng minh zero effect |
| `Claimed` | Một owner được trao quyền dispatch, không chắc child đã spawn | Spawn một lần; sau crash cần kiểm inventory, không tự replay |
| `RunningObserved` | Process identity và môi trường được quan sát/ghi nhận | Heartbeat, bounded output, cancel/timeout hoặc collect |
| `ExitedObserved` | Exit code đã biết, effect/usage vẫn có thể chưa biết | Collect workspace snapshot, usage, checker; không coi exit 0 là accepted |
| `EffectConfirmed` | Digest/candidate/provider receipt xác minh từ nguồn đáng tin | Finalize/settle sau CAS hiện hành |
| `OutcomeUnknown` | Không chứng minh được đã/không có side effect | Quarantine, reconcile bằng chứng độc lập hoặc `NeedsReview`; không retry mù |
| `TerminalConfirmed` | Outcome, ledger và journal đạt invariant | Chỉ read/observe/reopen, không tự dispatch lại |

Lưu các observation bất biến (timestamp, process/session/worktree identities, policy/owner, attempt/candidate, digest, resource/usage, collector identity). Vừa spawn xong nhưng controller chết trước khi persist PID là **vùng bất định**: dùng OS-owned group/job + workspace quarantine để điều tra. PID riêng lẻ dễ tái sử dụng, không là chứng cứ ownership đủ mạnh; thêm process start marker/OS handle/lifetime và scoped process group khi được nền tảng hỗ trợ.

### 3.4. Supervisor contract / isolation

Input `SpawnRequest`: durable claim ID, owner, approved `EngineProfile`, exact absolute executable path/version/digest (nếu hỗ trợ), argv array, cwd under isolated worktree, filtered env, deadlines, stdout/stderr byte ceilings, policy/capability ID. Output: `SpawnReceipt` (operation identity, OS process identity, profile/attestation), event stream bounded, `ExitObserved`, `CancelAck/TeardownObservation` hoặc `OutcomeUnknown`. Không chứa credential plaintext trong receipt.

- Linux: process group/session, signal escalation TERM→KILL, descendants, inherited file descriptors, resource/network/fs controls theo profile có kiểm chứng; không gắn nhãn sandbox nếu chỉ dùng cwd và env.
- Windows: Job Objects với kill-on-close/process tree nếu phù hợp, handle inheritance đóng, path/ACL/credential boundary; thử child/grandchild và launcher thoát sớm.
- macOS: process-group cleanup/containment mechanism phù hợp và kiểm chứng; nếu không đạt attestation thì capability từ chối, không giả đồng nhất với Linux.
- stdout/stderr luôn bounded; backpressure và log redaction; không chặn blocking pool bằng pipe writer; không giữ DB lock qua `wait()`; timeout/cancellation chỉ hoàn tất khi thu được teardown observation hoặc để trạng thái unknown/quarantine.

## 4. Accounting: bất biến và tiếp diễn

- **Ledger:** `Total(n) = Baseline + Σ Delta(i)` theo identity/sequence đã xác minh, dùng arithmetic checked. Không âm, không wrap/truncate, không nhận replay trùng event. DB kiểm đúng như v6 (nâng schema forward-only khi cần).
- **Reservation:** quyền chi tiêu được reserve *trước* dispatch; observed actual vượt estimate vẫn được ghi đúng (không cắt xuống limit để “trông hợp lệ”), sau đó chính sách chặn dispatch mới.
- **Terminal completeness:** provider receipt có engine version/session/turn ID, sequence hoặc dấu hiệu terminal, provenance, chi phí/token nếu nguồn hỗ trợ. Log stream chưa terminal = partial/pending; missing terminal receipt = unknown, không suy ra `0`.
- **Continuation:** grant riêng ràng buộc engine/model/profile, session ID, project/run/attempt scope, worktree snapshot digest, policy/revision/epoch/expiry; không chuyển quyền hoặc reset budget khi retry/restore.
- **Reconciliation:** tách effect evidence khỏi usage evidence. Effect known nhưng usage unknown không được tự quyết toán như đủ. Synthetic trusted maintenance chỉ giữ cho synthetic, tuyệt đối không áp lên native/claimed unknown.

## 5. Checker độc lập và candidate provenance

1. Thu source từ base commit/tree cố định và tạo working worktree disposable. Không tin artifact path do engine cung cấp; trusted collector tự duyệt diff/tree trong root cho phép, kiểm symlink, mount/path traversal và digest bytes.
2. Builder chỉ nhận write permission của worktree. Không cấp quyền sửa test oracle/acceptance contract, DB, checker config hoặc delivery credential. Nếu nguồn dự án có test do builder sửa, checker phải sử dụng *policy-owned* oracle và ghi rõ test scope.
3. Freeze candidate (tree/content SHA và manifest) trước khi checker chạy. Sau freeze không cho mutate candidate; hash lại trước/sau. Nếu checker cần build output, dùng working copy riêng, không biến verified snapshot.
4. Checker chạy quy trình kiểm tra độc lập (ví dụ `cargo test --locked` cho fixture Rust) trong process/sandbox khác. Tất cả expected requirement IDs phải có observation của đúng checker/version/contract/candidate. Skip/timeout/error/incomplete/malformed => **không Accepted**.
5. Collector ghi immutable `EvidenceReceipt` kèm config/environment/process/exit/output artifact digest, chỉ có trusted coordinator mới commit decision. Nếu checker có khả năng đọc trực tiếp DB/credential của Builder thì chưa đạt độc lập.
6. No-claim hoặc mismatched revision/replayed verifier ID/candidate-policy đổi/contract stale => deny trước process spawn và không làm biến đổi business state.

**Acceptance oracle:** đối chiếu độc lập DB transaction/log, process/effect trace, source snapshots và số attempt; engine không tự grade kết quả của nó. Một test "pass" nhờ mock checker không đóng gate này.

## 6. Các gate, trình tự và công việc song song

Manifest chính thức gồm 23 work item (`planning/native_e2e_work_items.json`), trong đó **21 item native/follow-up còn planned**, `Q-02` đã `verified` ở phạm vi validator local và `Q-01` mới `implemented_local` (chờ CI remote). Tất cả các item phải có acceptance và rollback; checker từ chối thiếu ID, cycle, prerequisite hoặc scope conflict ở cặp song song đã công bố.

| Cổng | Hạng mục theo thứ tự triển khai | Bằng chứng phải có / điều kiện qua |
|---|---|---|
| **G0 — baseline + thiết kế quyền** | `Q-01` CI receipts, `Q-02` plan guard, `G0-01` baseline, `G0-02` ADR, `Q-03` fresh-DB race, `Q-04` backup/restore | Source/toolchain/fixture pinned, test cũ xanh, ADR rõ unknown, backup không mất dữ liệu |
| **G1 — durable ownership** | `G1-01` hydrate Builder owner, `G1-02` VerificationOwner, `G1-03` migration native intent/claim | Stale epoch/fence/scope deny, rollback atomic, migration forward không rewrite 0001–0006 |
| **G2 — native supervision** | `G2-01` port, `G2-02` Linux lifecycle, `G2-03` isolation, `G2-04` one-engine live conformance | Claim trước spawn, cleanup descendants, path/secret deny, malformed engine fail closed |
| **G3 — recovery + usage** | `G3-01` typed reconciliation, `G3-02` terminal usage/ledger, `G3-03` continuation | Crash/lost ACK không duplicate; partial usage không biến thành complete; no session hijack |
| **G4 — real verification** | `G4-01` immutable Git, `G4-02` checker process, `G4-03` one native E2E | Run thực hoàn tất mà independent oracle có thể kiểm từ bytes/journal; không mock để pass |
| **G5 — system gate** | `G5-01` fault matrix, `G5-02` native 3 OS/daemon, `G5-03` benchmark, `G5-04` release decision | Zero hard blocker, 3 OS CI cùng commit, performance/allocator/provenance + human review; profile rõ phạm vi |

### Các luồng có thể làm song song sau khi prerequisite đã verified

- `Q-01` (workflow artifacts) // `Q-02` (manifest/validator): không chung write scope.
- `Q-03` (fresh DB startup) // `Q-04` (backup restore): test file khác nhau. Có thể bắt đầu sau `G0-01`.
- `G1-01` (domain hydration) // `G1-03` (SQLite intent schema): không sửa cùng module; xác nhận signature chung qua ADR trước khi ghép.
- `G2-03` (sandbox) // `G2-04` (engine live adapter): sau Linux supervisor API ổn định.
- `G3-01` (reconciliation) // `G3-02` (accounting): phân module/tables tách biệt; phần settlement tích hợp chạy sau khi hai nhánh ổn.
- `G4-01` (Git source snapshot) // `G1-03` (intent migration): kết nối interface sau khi có contract.
- `G5-01` (fault suite) // `G5-03` (performance benchmark): cùng candidate binary được đóng băng; không cùng sửa code runtime đang đo.

**Đồng bộ bắt buộc:** mỗi nhánh chỉ có một owner theo module; đưa tới PR riêng, compile/lint/unit/negative tests trước merge; rebase + chạy lại integration/CI sau mỗi merge; không cộng gộp "đều xanh riêng" thành hệ thống xanh. `parallel_pairs` dùng logical write scopes, **không thay thế kiểm tra xung đột dòng code hoặc tài nguyên trên CI**. Các cặp không được khai báo song song mặc định là tuần tự.

### Bó PR triển khai để tránh big-bang refactor

| PR | Scope | Không thực hiện trong PR | Exit gate |
|---|---|---|---|
| PR-00 | CI receipts + plan manifest/validator/doc | Không native runtime | Python plan guard, CI workflow check |
| PR-01 | Baseline, ADR + fresh DB/backup tests | Không sửa migration cũ | G0 receipts |
| PR-02 | Domain hydration + VerificationOwner | Không spawn | G1 domain negative + Rust tests |
| PR-03 | 0007 intents/claims & transactional journal | Không bật engine | Rust SQLite crash/CAS/rollback |
| PR-04 | ProcessSupervisor port + Linux implementation | Không mở sandboxless profile | Child/grandchild cleanup tests |
| PR-05 | Isolation + Codex live probe | Không kích hoạt engine khác | Secrets/path/IO/live version tests |
| PR-06 | Claim/effect reconciliation | Không tự retry unknown | Durable crash matrix |
| PR-07 | Live accounting + continuation grant | Không dùng synthetic receipt cho native | Token replay/overflow/terminal/reopen |
| PR-08 | Git snapshot + checker real | Không push/merge/deploy | Real candidate/evidence oracle |
| PR-09 | Orchestrator E2E feature flag | Không bỏ kiểm soát deny | Deterministic run/reopen acceptance |
| PR-10 | Fault, three OS, daemon boundary, benchmark | Không hứa production đa engine | G5 toàn bộ hard gates |

## 7. Fault injection matrix (phải có actual observations)

| Fault | Expected invariant / oracle |
|---|---|
| Denied authorization / budget insufficient | Không có run/claim/native process/output mutation |
| Two controllers or clients tranh claim | Không có hai durable active claims, không ai tự spawn bằng stale permit |
| Crash trước intent commit | Không có effect, không có leaked reservation |
| Crash sau intent, trước claim | Safe abandonment có zero-effect proof; không phá attempt counter |
| Crash sau claim, trước spawn receipt | Unknown/quarantine; kiểm OS inventory/workspace, không blind retry |
| Crash sau spawn, trước persist process identity | Unknown; orphan controlled/quarantined, không orphan tiếp tục ghi trusted state |
| Lost ACK sau claim hoặc sau terminal | Reload durable state, không gọi lại engine/charge lần nữa |
| Parent timeout nhưng grandchild sống | Gate fail, không gọi cancel completed |
| Child exit 0 nhưng không có candidate/evidence | Không Accepted |
| Engine phát error rồi completed | Error sticky, không overwrite terminal failure |
| Invalid framing, quota, unauthorized CLI login | Fail closed, redact secret, không Accepted |
| Partial terminal usage, duplicate event, integer overflow | Pending/unknown hoặc reject; ledger/budget không sai |
| Policy/contract/owner/worktree/engine đổi giữa dispatch và ACK | Reject stale, quarantine/result không tự bind lại |
| Checker timeout, skip, malformed JSON hoặc bị builder sửa | Không Accepted, giữ source/candidate/evidence để đối soát |
| Symlink/path traversal/git hooks/filters đọc credential | Isolation/allowlist deny; secrets không vào log/artifact |
| SQLite busy/disk full/kill giữa transaction | Atomic commit/rollback; no fabricated success |
| Backup khi WAL có writer | Restore snapshot nhất quán và FK/digest/ledger valid |
| Two new-database starters / migration conflict | Một history hợp lệ; WAL/FULL, digest/FK; không deadlock |
| Windows Job Object / macOS process cleanup failure | Capability unsupported/blocked, không báo green |
| Production telemetry partial failure | Không ảnh hưởng correctness; still retain local journal; alert nếu evidence thiếu |

## 8. Nghiệm thu định lượng và quy tắc chứng cứ

**Mechanical:** `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets --locked -- -D warnings`; `cargo test --workspace --locked`; `cargo build --release --workspace --locked`; Python SQL/plan negatives; `python scripts/ci.py --output-dir <fresh> --with-supply-chain` trên Rust 1.100.0. Không hạ assertion, sửa snapshot để tránh lỗi hoặc xóa test failing. Rust toolchain và OS bắt buộc ghi trong receipt.

**Ownership:** no unauthorized execution; no stale authoritative writes; exactly one durable claim per operation. **Không tuyên bố exactly-once external effect** khi không có remote idempotency.

**Recovery:** mỗi kill point được fault-inject lặp theo plan tiền đăng ký; mỗi trường hợp có state trước/sau, process inventory, effect/ledger evidence và không blind retry. Thời gian phục hồi inventory mục tiêu `<30s` chỉ là target cho fixture chuẩn, chưa xác nhận.

**Verification:** độc lập thật, đầy đủ mandatory requirement coverage và provenance; false acceptance mục tiêu 0 *quan sát* trong toàn bộ fault suite, đồng thời báo số case và confidence interval, không suy diễn xác suất tuyệt đối bằng 0.

**Performance:** so sánh paired AB/BA dưới workload native đã khóa, ghi mọi trial kể cả fail, multi-run trên phần cứng được nêu; user rubric yêu cầu ≤3% degradation trên metrics then chốt. Ghi riêng throughput, p50/p95/p99, total process RSS, Rust allocator, spawn latency, SQLite lock waits, tokens, terminal delay, success/error/quarantine rate. Định nghĩa phép non-inferiority/CI trước khi đo; pass point estimate không đủ suy rộng toàn OS.

**Security:** không child nào đọc `trusted.db`, credentials, control socket hoặc release broker; no secrets in receipts; thông tin trên stdout phải được coi là untrusted. Chứng cứ OS-specific, không ghi “sandboxed” nếu chưa có test chặn truy cập thật.

**Remote CI:** commit SHA thống nhất trên Ubuntu/Windows/macOS, artifact receipt cho mọi matrix job; supply-chain advisory thực (phân biệt cached snapshot với fresh). Không coi workflow file tồn tại là CI đã chạy.

**Release:** `G5-04` mới được kết luận nếu tất cả prerequisite đã `verified`, mỗi receipt tồn tại, rubric hard caps được giải tỏa bằng evidence, reviewer nhận xét cụ thể theo OS/engine/version/profile. M1 có thể release theo profile hẹp; không hứa M5 deployment.

## 9. Cách theo dõi và tiếp tục công việc

1. Mỗi vòng đọc `.audit/REFACTOR_LOOP_STATE.md`, source fingerprint, `planning/native_e2e_work_items.json`; xác định prerequisite chưa verified.
2. Một Builder branch chỉ sửa `write_scopes` được phân, tạo test dương/âm, chạy local CI và lưu raw receipts; không nâng status bằng cách sửa JSON thủ công mà thiếu file bằng chứng.
3. Reviewer kiểm domain invariants, crash/lost ACK, side effects, auth, security, performance và dependency contract trên đúng diff; chặn khi missing evidence.
4. Merge sequential ở integration branch; xây lại release binary, chạy regression tests, remeasure những số chịu ảnh hưởng, đối chiếu nguồn sau CI. Không dùng receipt của source cũ để chấp nhận source mới.
5. Nếu gate fail: lưu log, rollback slice có thể rollback, giữ forward-only migration, đánh dấu `blocked` với root-cause, không loại test để tạo xanh.
6. Khi toàn bộ gate đạt, cập nhật implementation status/audit, source SHA, compiler, OS, CI run, security attestation, benchmark. Dọn file tạm do task tạo, không xóa dữ liệu người dùng.

### Ghi chú về bản thay đổi kèm kế hoạch này

Các thay đổi **đã được viết ở local source**: `scripts/check_native_plan.py`, `scripts/test_native_plan.py`, `planning/native_e2e_work_items.json`, CI bổ sung hai plan gates và source fingerprint gắn execution instructions/plan, GitHub Actions upload per-OS/supply-chain logs `if: always()`, tài liệu này và cập nhật roadmap/status. Đây là **tooling/hardening**; native runtime và chương trình migration mới **chưa được sửa** trong lượt này. Không được hiểu trạng thái `implemented_local` của `Q-01` hoặc `verified` local của `Q-02` là remote CI pass hay M1 đã xong.

**Toolchain exception của lượt này:** môi trường thao tác bản source không có Cargo/rustc và không truy cập được Rust distribution DNS. Do đó không thể chạy full Rust/Clippy/remote CI; tiếp tục ở vòng G0 chứ không tự chuyển G1. Các Python/structure/SQL tests đã chạy được được ghi riêng, có đường dẫn log; mọi Rust trước đó là **bằng chứng lịch sử từ candidate nguồn cũ**.
