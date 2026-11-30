# Bàn giao kiến trúc và đề xuất cải tiến — Rust Agent Harness

**Ngày 30/11/2026 · v0.2.1 source candidate · ADR 056 implementation / ADR 057 documentation refresh.** Đánh giá dựa trên ZIP ADR 056 đã kiểm đủ 9.723 SHA-256, manifests, code và SQL được chỉ ra dưới đây, tài liệu nội bộ và receipts lưu trong `.audit/trusted-single-step/`. Các mục “đề xuất” chưa được thực hiện; không có Rust compiler trong môi trường rà soát, không phải độc lập authorized review hoặc penetration test. Nguồn upstream: [khảo sát cập nhật](RESEARCH_REFRESH_2026-11-30.md). Tiến độ, owner và gate: [bàn giao dự án](PROJECT_HANDOVER.md).

## 1. Kết luận kiến trúc

**Giữ modular monolith + Clean/Hexagonal boundaries + durable local control plane. Không rewrite kiến trúc.** Điểm mạnh nằm ở việc domain hóa quyền thực thi, provenance và acceptance; thiếu lớn nhất là integration giữa planning registry và execution pipeline. Các invariants ở Application, SQL và independent oracle đang tạo sức mạnh riêng của Harness; tuy nhiên càng có nhiều lớp biểu diễn càng cần kiểm chứng consistency và tránh workflow trùng lặp. Lần tiếp theo nên tập trung một lát native/engine thực tế, không thêm framework multi-agent.

- Phân vai theo Google hợp lý nhưng Planner/Builder/Evaluator không đồng nghĩa ba model khác nhau. Runtime giữ tool loop của engine; Harness điều phối attempt, không lặp tool loop bên ngoài.
- Trusted single-step là phạm vi tốt để chứng minh một luồng có authority; preflight nhiều step chưa phải scheduler. Approval hiện cố tình khóa legacy path; không sửa trigger bằng một exception dựa vào JSON caller.
- Năm crate là đủ; tách module theo ownership khi có pressure thực tế. Không tạo thêm `orchestrator`, `agents`, `router`, `worker` crate khi chưa có consumer thật.
- Production phải có compiled runtime, security containment, true workload và benchmark; không lấy số test hay sơ đồ thay bằng chứng.

## 2. As-is: cấu trúc, dependency và quy mô

Số liệu line count đọc trực tiếp tệp `.rs` trong `src/` và `tests/` của năm thành viên (bao gồm comment, dòng trắng, test nội bộ; không phải LOC executable hay độ phức tạp cyclomatic). Không tính audit, SQL, Python, deps hoặc build cache.

| Crate | Tệp Rust tổng | Dòng Rust tổng | Tệp / dòng `src` | Phụ thuộc nội bộ trực tiếp |
|---|---:|---:|---:|---|
| `harness-domain` | 10 | 3.094 | 9 / 1.860 | Không |
| `harness-application` | 17 | 3.231 | 16 / 3.014 | domain |
| `harness-adapters` | 64 | 16.634 | 48 / 9.903 | domain, application |
| `harness-protocol` | 1 | 32 | 1 / 32 | Không |
| `harness-cli` | 4 | 1.492 | 3 / 1.279 | Cả bốn crate trên |
| **Tổng** | **96** | **24.483** | **77 / 16.088** | 5 crate; acyclic by declared edges |

Nguồn: `Cargo.toml`, `crates/*/Cargo.toml`, `apps/harness-cli/Cargo.toml`. Domain không có dependencies ngoài std; Application chỉ phụ thuộc Domain; Protocol dùng serde; Adapters dùng serde/JSON/Tokio/rusqlite (bundled, backup)/sha2, rustix trên Linux; CLI dùng Clap/JSON/Tokio để wiring. `unsafe_code = forbid` trong workspace lints. Kiểm tra declared graph và textual guards có giá trị nhưng không là chứng nhận memory safety của dependency/native C, semantic correctness hoặc compiler conformance.

```mermaid
flowchart TB
  CLI["harness-cli: composition root"] --> APP["harness-application: use cases / ports"]
  CLI --> P["harness-protocol: public DTO"]
  CLI --> AD["harness-adapters: concrete implementations"]
  CLI --> D["harness-domain: typed rules"]
  AD --> APP
  AD --> D
  APP --> D
  AD --> DB[("SQLite / WAL")]
  AD --> OS["Linux process / Git / vendor CLI"]
  Oracle["Python independent oracle"] -. "read-only" .-> DB
  Oracle -. "hash actual bytes" .-> FS["Frozen candidate"]
  OS --> FS
```

Các crate lớn nhất về `src` là adapters; lý do chủ yếu IO, SQLite, protocol và OS-specific runtime. File đáng review theo cohesion (không áp giới hạn dòng cứng): `domain/task.rs` 740 dòng, `sqlite/verification.rs` 606, `native_control/linux.rs` 604, `application/persistence.rs` 521, `native_controller.rs` 514, `live_codex.rs` 500, `native_process/linux.rs` 481, `native_fixture.rs` 458. Một file dài có thể là một cohesive invariant; chỉ tách nếu làm rõ owner/reason-to-change và giảm coupling qua tests.

### Module ownership hiện tại

| Vùng | Nguồn chính | Trách nhiệm / đánh giá |
|---|---|---|
| Domain | `task.rs`, `scope.rs`, `ownership.rs`, `acceptance.rs`, `evidence.rs`, `failure.rs`, `policy.rs` | Typed Task/Run/Step/Attempt, revision/fence, candidate/criterion/provenance và decision; không IO |
| Authorization | `application/authorization.rs:24–40,67–141` | Load trusted policy, owner/engine allowlist/boundary/token cap, `AuthorizedAttempt` move-only; chưa role-route binding |
| Planning | `application/planning.rs:9–175` | `RoleRoutes`, `PlanProposal`, `CheckedPlan` topological order, criterion coverage, lexical relative paths; không execution authority |
| Lifecycle | `application/persistence.rs:240–375`, `run_executor.rs:129+`, `native_run.rs:68+` | Ports hẹp, synthetic/native use cases; chưa unified plan-aware workflow |
| Journal | `application/native_journal.rs:59–129,247+`, `native_run/driver.rs`, `native_recovery.rs` | Durable intent/claim/observations, capability split; unknown reconcile, continuation chưa successor execution |
| SQLite | `sqlite/{mod,connection,schema,dispatch,verification,native,plan_registry}.rs` | Authority recheck và transactional mutation; WAL/FULL; admission 64 theo store/clones, không global across handles |
| Process | `native_process/{mod,linux,io,sandbox}.rs`, `guardian.py`, `bounded_command.rs` | Supervisor/receipt, bounded probe, Linux identity, deadline và cancellation; restricted chưa đạt |
| Engine | `live_codex.rs`, `engine_protocol/{mod,codex,claude,agy,accounting,fixture}.rs` | Probe/launch plan/strict decoder + offline fixture; không live runner đã chứng nhận |
| Workspace/evidence | `git_snapshot.rs`, `native_fixture.rs`, `checker.rs`, `process_receipt.rs` | Raw pinned Git export, freeze manifest, separate checker; scope fixture cố định |
| Control/API | `apps/harness-cli/src/{main,native,native_controller}.rs`, `native_control/linux.rs` | CLI, typed AF_UNIX controller, local owner, HMAC/peer auth; không HTTP/TUI/MCP |
| Independent QA | `scripts/verify_native_run.py`, `scripts/test_native_oracle.py`, `scripts/run_native_fault_matrix.py` | Read-only DB+bytes oracle, exact fixture identity, fault/negative cases; không generic plan acceptance |

Paths rút gọn trong bảng tương ứng `crates/harness-domain/src`, `crates/harness-application/src`, `crates/harness-adapters/src`. Line refs là của ADR 056, không phải số dòng sau một future refactor.

## 3. Phân tích luồng thực thi và ranh giới giao dịch hiện có

### 3.1. Native controlled fixture (as-is source)

`NativeRunExecutor::run_once` (`application/native_run.rs:68+`) kiểm scope, authorize qua `Authorizer`, capability available/containment, đăng ký run, reserve attempt; `NativeExecutionDriver` prepare intent và claim trước `ProcessSupervisor::start`. SQL `begin_attempt_tx` (`adapters/sqlite/dispatch.rs:8–114`) dùng IMMEDIATE, compare `view.scope`, revision, fence, state, current policy, owner, cap; START_RUN/START_STEP/INSERT_ATTEMPT, authorization, reservation và append event trong một transaction. SQL `prepare_native` / `claim_native` (`sqlite/native.rs:16–80`) kiểm principal, policy/role/scope/owner/boundary và meter, ghi `native_operations` rồi claim duy nhất. `NativeDispatchPermit::claim` (`application/native_journal.rs:76–105`) lấy committed record, không serialize/clone hoặc cấp từ read-only snapshot.

```mermaid
sequenceDiagram
  participant C as Controller
  participant DB as SQLite authority
  participant S as Supervisor
  participant B as Builder process
  participant V as Independent checker
  C->>DB: authorize + reserve (short tx)
  C->>DB: prepare native intent (commit)
  C->>DB: claim (commit, move-only permit)
  C->>S: start bound request
  S->>B: spawn
  B-->>S: exit/output
  S-->>C: receipt and teardown proof
  C->>DB: append observations, effect, usage
  C->>DB: freeze candidate (verified terminal only)
  C->>DB: reserve QA, prepare/claim independent operation
  C->>V: checker on frozen bytes
  V-->>C: report (untrusted input)
  C->>DB: evidence + decision + settlement (tx)
  Note over C,DB: No transaction held over subprocess I/O
```

Terminal không chỉ là process exit. `sqlite/native/observations.rs:194+::assert_native_terminal` yêu cầu `state='terminal'`, teardown confirmed, effect digest, usage complete, no quarantine và matching current policy/fence/revision. Reservation không release khi evidence còn unknown. QA tách verification owner và claim; engine self-report không tạo `VerifiedEvidence`. `verify_native_run.py:781+` độc lập đối chiếu migration digest, task scope, events, operation lifecycle, budget, candidate bytes và decision. Phạm vi cố định native fixture, không chứng minh mọi workload hoặc hostile filesystem snapshot.

### 3.2. State and authority

- `AttemptLease`/`VerificationLease` hydrate owner và scope, không thay dispatch permit. `AuthorizedAttempt` chỉ là in-process grant cần transaction recheck. Authority không nằm trong JSON output, engine session hay CLI flag.
- Durable run/step/attempt có revision và fence; một claim chỉ được dùng một lần. Operation `prepared` có thể abandon theo authority chưa claim; claimed/unknown cần reconciliation; không tuyên bố exactly-once external effect. Process identity đủ boot/namespace/start ticks để giảm PID reuse, không phải distributed identity.
- `SqliteStore::perform` dùng blocking worker, semaphore theo store; không giữ connection mutex qua OS process. Multiple opens/processes dựa trên SQLite writer lock + guards, không dựa vào semaphore global. SQLite local WAL không phải network-shared DB hay distributed scheduler.
- Schema `schema.rs:5–18,39–78` pin cả 9 migration, current schema query reject stale, migration explicit trong `migrate`. `status`, `native inspect`, `inspect-plan-step` read-only; SQLite có thể dùng WAL shared-memory sidecar, không hứa không tạo bất kỳ OS file nào. `demo`/`serve`/command open writer có thể migrate theo tài liệu; backup source không tự migrate.

### 3.3. Trusted registry ADR 056 (as-is source)

`plan_input.rs` decode bounded local JSON; `planning.rs::check` yêu cầu exact digests, 1–64 steps, dependency chỉ về trước, no duplicate ID/path/criterion, cover full required criteria. `proposed_paths` mới là lexical proposal. `sqlite/plan_registry.rs:18–58` load existing run/task/version, current policy và canonical contract. `approve_plan_existing:63–132` decode plan/routes, hash raw bytes, IMMEDIATE, check owner, one step, current head/replay, bind route file once per policy digest, insert append-only. `inspect_plan_step:135+` read-only head and digest; luôn `dependencies_satisfied=null`, `execution_authorized=false`, blocker explicit. CLI `main.rs:183–206` cung cấp local principal cố định `local-owner`, không có remote authentication.

`migrations/0009_trusted_plan_registry.sql`:

- `policy_role_routes`: immutable `(policy_digest, project_id, routes_digest, exact JSON)`, route per policy; thay bytes/format của JSON tạo digest khác, cần policy revision mới nếu muốn đổi routes.
- `approved_plans`: PK `(project_id, task_id, task_version, plan_revision)`, FK task contract và policy route, consecutive head, owner/current active task, run ready and no execution across task version. Immutable triggers.
- BEFORE UPDATE `runs.state='running'` và BEFORE INSERT `attempts` reject nếu task version có bất kỳ approval. Không exemption. Dù caller có plan_digest đúng, vẫn không dispatch.

```mermaid
flowchart LR
  A["AI proposal JSON"] --> V["planning-context/check-plan: preflight"]
  V --> O["Trusted local operator approve"]
  O --> DB[("V9 plan + routes")]
  DB --> I["inspect-plan-step: descriptive"]
  DB --> X["Legacy run/attempt guard: REJECT"]
  I -. "missing implementation" .-> F["Future plan-aware admission"]
```

Phạm vi approval là task version, `run_id` chỉ là selector, chưa immutable plan-to-run/step binding. Approval mới trigger kiểm ready across runs; replay exact head đọc current scope và return receipt cũ, **không** cấp quyền mới. SQL FK/immutability có ích nhưng SQLite không tự xác thực actor hoặc compute digest; người có arbitrary write/control-state access nằm ngoài trust model. Không coi đây là multi-tenant authorization hoàn chỉnh. `verify_native_run.py:781–813` yêu cầu V9 mặc định và rõ ràng reject task có approved plan: đúng hiện trạng, nhưng phải xây proof riêng trước mở dispatch. V8 historical replay chỉ qua API opt-in.

## 4. Findings: thực chứng source, rủi ro, và backlog đề xuất

Ký hiệu **S** = xác nhận hiện trạng bằng source (không nhất thiết bug); **R** = risk/hypothesis cần test; **E** = gap evidence. Không gọi source observation là runtime failure đã tái hiện. P0 chặn milestone tương ứng; P1 chặn mở rộng hoặc release, P2 hoãn.

| ID / mức | Loại và bằng chứng | Hậu quả nếu không xử lý | Đề xuất & exit test |
|---|---|---|---|
| A01 P0 | E: compiler absent; Rust changes ADR 054–056 chưa chạy | Chưa biết build/type/lifetime/import/fmt regressions | Pinned build + all tests, then 32 named current faults; không thêm runtime feature trước baseline |
| A02 P0 | S: `0009` legacy guards + `inspect_plan_step` false | Approved task không chạy được; operator dễ tự unlock | Keep guard, dedicated binding & atomic admission in existing owner path; plan-backed attempt succeeds only with verified binding; legacy rejection remains |
| A03 P0 | S: `RoleRoutes::check` chỉ project engine allowlist; `Authorizer` grant lưu engine, không full route model/effort/profile | Runtime route mismatch, credential/profile privilege if naive integration | Resolve trusted role selection from head in tx; exact typed route digest and selection at reserve/prepare/claim; negative forged model/profile/role/engine |
| A04 P0 | S: registry key task/version/revision, run selector not bound to actual step | Wrong run/step/attempt can consume approval if mapping not explicit | New immutable identity binding to existing run+step; reject cross-run/task/version/plan; one active attempt; replays return state, not permit |
| A05 P0 | S: `run_once` creates/registers run; approval requires existing ready registered task | No single public CLI flow intake → approved task → execute | Reuse RunRegistrationStore via trusted disposable command; split registration vs execute-existing in Application as warranted; never approve synthetic demo that already ran |
| A06 P0 | S: `verify_native_run.py` rejects plan-backed run, fixed task/value fixture | Old oracle cannot verify new path; disabling guard would fake acceptance | Add explicit new oracle contract validating PlanRevision/run/step/route/claim/evidence, preserve old fixture checks; mutate each identity in negative cases |
| A07 P0 | S: `live_codex.rs:116–134,267+` always includes auth/egress/live blockers | No real engine; flags alone can't make safe | Authorized host and brokered auth/egress, pinned binary/protocol, negative containment/secret tests; actual terminal usage and provider outcome; fail closed until all met |
| A08 P0 when remote | S: `main.rs:190` static local owner, `inspect_plan_step` no principal argument, trusted paths | Multi-user API must not reuse local assumption | Private trusted DB and paths now; before remote API add real principal binding and read scope, separate controller commands, test unauthorized read/approve/dispatch |
| A09 P0 runtime | R: `bounded_command.rs:41–84` reaps once both pipes drained; descendant that closes both pipes but continues may remain; non-Linux readers blocking | Need determine contract for successful short probe vs descendant lifecycle | Test real Rust child with closed pipes/late effect and deadline; audit ownership cleanup & signal preconditions; no claim of reproduced Rust bug here; no reuse for hostile agent execution |
| A10 P1 | R: `plan_registry.rs:63+` separate `spawn_blocking` connection does not use `SqliteStore::perform` admission semaphore | A future remote caller could create unbounded blocking work; current local command bounded by operator | Keep local only; if server exposure, route via shared admission / bounded worker; contention/load tests; don't add queue prematurely |
| A11 P1 | S: `planning.rs:164+` portable paths are lexical only | AI may propose valid but unauthorized path; symlinks/renames | Runtime enforce resolved root allowlist/mounts and forbidden control-state paths; path escaping tests, no path string as authority |
| A12 P1 | S: `RunExecutor::run_once`, `NativeRunExecutor::run_once`, domain `begin_repair` but no live loop | Duplicate state transitions if new independent orchestrator | One sequential coordinator using existing state/ownership; classify retry reason, finite attempt/budget, freeze prior candidate, progress detection; stop on Unknown |
| A13 P1 | S: `ContinuationStore` issue/claim only, no actual successor process/accounting transfer | Resume grants are speculative capability | Maintain history, either real authorized caller/test or reviewed decommission. No new continuation abstraction without need |
| A14 P1 | E: compiled regression historical >3%, no current profile | Release cannot meet SLA; optimize guesswork dangerous | Same-host paired release comparator, profile SQLite startup/serialization/spawn/hashing; show before/after each metric |
| A15 P1 | S: `native_control/linux.rs`, `native_fixture.rs`, `native_controller.rs` substantial responsibilities | Harder review auth/framing vs process provisioning; six debt items open | Trace data flow, split only concrete responsibilities with compiled/behavior proof; don't create one trait per function |
| A16 P1 | S/E: old docs multiple "current" checkpoints, source-bound receipts include ADR/architecture text | False status or stale receipt use; misleading operator runbook | ADR 057 docs refresh, explicit status/history, hash scope; fresh CI after docs; do not relabel historical results |
| A17 P2 | S: TOML workflow/engine profiles are target specs not runtime; CLI public DTO tiny | Config assumed effective, UI duplicates control plane | Explicit docs; later wire only verified fields with tests; postpone UI/API/distributed and multi-provider |

Additional security review focus: check current-schema validation and trusted path ownership across backup/approval/query, prevent journal-mode or file replacement surprises on nontrusted local paths; actual filesystem race defenses and signed evidence are beyond existing fixture assumptions. Do not expose DB to Builder, mount ambient HOME or credential directory, or trust a policy/route file supplied by the model. `--sandbox` vendor flag alone is not proof of external containment. These are threat-model items, not claims of exploited vulnerabilities.

## 5. Thiết kế đề xuất: minimal atomic single-step slice

### 5.1. Use case và ownership

Mục tiêu đầu tiên không cần live model: registered task → approved one-step → controlled native Builder → candidate → QA → full contract decision. Chỉ sau khi lát này hoạt động mới thay builder fixture bằng restricted Codex. `PlanProposal`/`CheckedPlan` vẫn là pure proposal validation; registry adapter giữ storage, Application sở hữu admission contract, Domain sở hữu các invariant thực sự độc lập IO. Không để CLI tự insert attempt hoặc sửa states. Không biến `ExecutionScope` thành bag of nullable fields nếu binding có thể được gắn theo quan hệ rõ ràng.

Một binding logic (tên trường minh họa, không phải DTO/schema hiện hành):

```
(project_id, task_id, task_version, plan_revision, plan_digest,
 policy_digest, routes_digest, contract_digest, run_id, step_id,
 base_workspace_digest, selected_role, engine_id, model, effort, profile_ref)
```

Ràng buộc với registered Run/Step, current owner epoch/revision/fence và `attempt_id` khi reserve. `profile_ref` là reference, không bao giờ secret value. Không yêu cầu lưu provider's native context token trong Domain. Dùng stable IDs và exact digests, normalize only with explicitly versioned canonical encoding. Raw JSON exact bytes hiện là quyết định ADR 056; không đổi silently sang canonical hash.

### 5.2. Atomic admission & claim

1. Composition root nhận authenticated operator request, resolve registered run; đọc-only inspection không có authority. Load approved head + typed trusted routes, verify canonical policy/contract, actual path/workspace scope và engine capability. Prepare bounded request, không spawn.
2. Application dùng existing `Authorizer` (mở rộng narrowly khi có caller) để tạo scope bound grant. **Trong IMMEDIATE reservation transaction** đọc lại current task/plan/policy/routes/contract, head identity, active ownership, state, revision/fence, exact selected role/model/profile, dependency (single step: none), unresolved operation guard, attempt limit and budget. Nếu bất kỳ mismatch → rollback, no effect.
3. Insert immutable binding trước transition và reuse existing START_RUN/START_STEP/INSERT_ATTEMPT/authorization/reservation. Nếu cần 0010, thiết kế schema guard kiểm relational binding to current head chứ không caller boolean; giữ 0001–0009 nguyên byte. Chưa đề xuất commit migration khi compiler gate thiếu.
4. Prepare native intent với exact request/workspace digest. Claim trong transaction kiểm binding, owner/revision/fence/current policy, route, request digest và unique claim. Commit → move-only `NativeDispatchPermit`. Không mint permit từ inspect hoặc replay ACK. No DB lock over execution.
5. Lost ACK trước commit → transaction rollback; sau reserve/intent → đọc state, reconcile; sau claim → không tự spawn lại khi không biết effect. Nếu chưa claim và current owner/policy cho phép abandon thì dùng existing abandonment path, giải phóng reservation đúng evidence. Policy rotation sau claim: stop/quarantine according to lifecycle, không force accept.
6. Terminal receipt, teardown/effect/usage proof trước freeze; checker/evaluator separate identity and read-only candidate, trusted collector verify digest. Acceptance full contract, settlement atomically, delivery patch from accepted frozen bytes.

```mermaid
sequenceDiagram
  participant O as Trusted operator
  participant A as Application admission
  participant D as SQLite
  participant P as Native supervisor
  participant Q as Independent QA
  O->>A: run approved head (identity only)
  A->>D: read registered scope + approved routes
  A->>D: IMMEDIATE recheck + bind + reserve
  D-->>A: lease (not permit)
  A->>D: prepare intent, commit
  A->>D: recheck + claim, commit
  D-->>A: committed claim record
  A->>P: move-only permit, exact request
  P-->>A: receipt/effect/usage or unknown
  A->>D: observations + freeze only if terminal
  A->>Q: separate verification on same candidate
  Q-->>A: findings and deterministic evidence
  A->>D: verify binding and full contract, settle
  A-->>O: patch + evidence (or blocked/rejected)
```

**Candidate change after verification** invalidates evidence; no delivery if head/base changed. **Budget** charge all future model roles when actually introduced; unknown usage reserve remains held. **No parallel scheduler** or retry engine in this slice.

### 5.3. Minimum acceptance matrix for the new slice

| Test | Required result |
|---|---|
| Valid plan one step, existing registered task, exact trusted route, controlled fixture | Committed binding, one claim, matching candidate and full-contract proof, expected patch bytes |
| Missing/wrong project/task/run/step/revision/digest/contract/route | Rejected before reserve or transaction rollback, no spawn |
| Plan stale or current policy rotated between preflight/approval/admission/claim | Reject stale; no new effect; no reuse of obsolete permit |
| Role/engine/model/effort/profile changed by untrusted caller | Reject; route resolution trusted, secrets absent in handoff |
| Path allowed lexically but outside authorized root/symlink to control state | Reject, no access beyond scope |
| Legacy execution attempt for approved task version; direct synthetic claim | Remains blocked; no bypass exception |
| Two controllers race approval/admission or same/different claim | At most one current ownership/claim per intent; budget consistent |
| Crash at transaction before/after commit, lost reserve/claim ACK | No blind retry, durable state consistent; rollback or reconcile, preserve failed receipt |
| Incomplete operation/usage, process gone but receipt missing | Block freeze/retry/settlement, quarantine as required |
| Wrong independent evidence, zero tests, skip/malformed/modified candidate | Reject or blocked; no accepted false positive |
| Same revision exact replay vs different bytes | Read existing approval, conflict on mismatch; never duplicate attempt |
| Current V9+ schema, missing migration/tampered digest | Fail closed, do not migrate query or trust older fixture receipt |

For each verify DB tables and actual effects, not only returned status. Test actual binary on pinned host; Python SQL probes supplement, never replace. New plan oracle must reconstruct immutable plan and selected routes from source-bound bytes, connect to actual attempt/claim/candidate/decision and detect coherent mismatches. Preserve historical oracle scope, introduce explicit version/fixture for new path. Review remaining migration compatibility and restore.

## 6. Sequential multi-step, evaluator/repair and delivery — after single-step

- Separate `Attempt succeeded` (execution done) vs `Step accepted` (criteria on step candidate) vs `Run accepted` (full final contract). Existing Run-level decision is not step proof. Extend existing state model only when first multi-step caller exists; dependency references an accepted predecessor with candidate digest, not `exit=0`.
- Parent candidate lineage: pin base commit/tree; each step derives new candidate from last accepted state in separate writable workspace, freeze new manifest and parent digest. Sequential initially; no shared writable worktree across agents. Re-run earlier impacted checks and full contract at final acceptance. Planner revision changes do not rewrite old attempts or retroactively accept.
- Evaluator: separate role and session; no access to Builder's secret/tool state, no writes to candidate/DB; findings typed by location, criterion, severity, evidence refs. Same model permissible under independent role/permissions; different model is not proof of independence. Deterministic verifier uses trusted command/checker revisions and actual output discovery, not Builder-provided report. Evaluator cannot self-accept.
- Repair controller classifies `failure`/effect certainty, checks current policy, max attempts, wall clock/tokens, repeats same candidate or no progress; uses existing `NeedsRepair` transition & new attempt, no blind retry on lost ACK/quota/unknown, auth/security fail terminal or operator action. No nested unbounded agent loop.
- Delivery first patch only (not applied to user repo): bind base commit, accepted manifest, file scope, diff digest, evidence, metadata; verify patch apply on fresh base yields expected candidate bytes. Commit/push/PR/merge/deploy separate approved external operations with idempotency/reconciliation; not implicit from code acceptance. No production credential mount into Builder.

## 7. Security threat model and engine integration

| Trust zone | Allowed | Prohibited / test |
|---|---|---|
| Control plane (trusted Rust, SQLite, policy/route registry) | State and permissions, exact grant, evidence collector | Agent read/write control DB, fake policy or lease; same-user private local boundary today |
| Planner/Reviewer model | Input scope/plan, read selected artifacts, structured proposals/findings | Change trusted routes, criteria, credentials; reviewer write or acceptance authority |
| Builder workspace | Approved files, tool calls with explicit sandbox | Modify DB, host secrets, hidden network/exec, unrelated worktrees, hooks outside boundary |
| Verifier | Trusted commands, frozen candidate, separate process/authority | User repo changing runner/config to self-accept, report spoof, skip/zero checks |
| Brokered provider network | Allowlisted provider endpoint, scoped auth, usage capture | Ambient HOME/auth mount, arbitrary egress, copying keys to logs/arguments, provider fallback without policy |
| Delivery | Explicit patch export or separately approved effect | Push/deploy by model output, unknown external effect retried blindly |

Guardian `native_process/guardian.py` uses Linux subreaper, signal mask and process group cleanup; component tests verify controlled cases. Process groups cannot contain all hostile descendants (e.g. group escape); subreaper does not survive own SIGKILL as guarantee. `restricted-sandbox` capability must prove both control-state protection and descendant containment; current code denies if not verified. Windows/macOS unsupported for native, core portability not runtime conformance. Add backend only with real platform tests, and keep identity codecs versioned so historical Linux receipts stay interpretable.

Codex first: probe pinned executable SHA/version/help, generate argv/explicit config for verified version, prompt stdin, no project auto trust/MCP/extensions, scoped auth reference not secret, bounded event frames, terminal event+usage matched to launched request/operation/session, deadline/cancel cleanup. Verify permission denied, malformed/conflicting/partial JSON, cumulative counters, quota/auth failures and missing terminal usage. Only then activate `into_spawn_request`; don't delete blockers. Claude/Gemini are not dependencies of MVP. See [engine spec](ENGINE_SPEC.md) and [conformance](ENGINE_CONFORMANCE.md). Google provider interaction ID belongs to adapter, not authority; TTL/retention and caching do not replace durable journal. No provider-specific model names in Domain.

## 8. Architecture debt and 11 principles

Existing AD-01–06 remain open (see [strengthening report](ARCHITECTURE_STRENGTHENING_REPORT.md)). Proposals in §4 are backlog, not rubric promotions. ADR 056 scored 10 PASS / 6 PARTIAL / 17 UNVERIFIED; 4.1364–9.0455 interval; score null. No confirmed failure or active cap in existing assessment does not prove no latent defect. This review is implementation/author-side, not independent approval.

| Debt | Concrete next review | Exit evidence |
|---|---|---|
| AD-01 receipt/transport | `process_receipt`, driver encoding, unmetered usage repeated encoding; profile first | Golden bytes/digest parity, compiled test, reduced measured duplication without semantic change |
| AD-02 continuation | `native_journal::ContinuationStore`, `sqlite/native/continuation` | Real successor/accounting-owner transfer conformance or reviewed narrow decommission preserving history |
| AD-03 presentation orchestration | `native.rs`, `native_controller.rs`, `main.rs` | CLI wiring only; shared concrete use case handles domain transitions; no duplicate registration; tests |
| AD-04 native transport/fixture | `native_control/linux.rs`, auth/framing + fixture responsibilities | Actual conformance and negative framing/auth tests; split cohesion where needed |
| AD-05 Builder/Checker composition | `NativeFixture` implements distinct stage/codec ports but shared fixture type | Prove production independent checker permissions/provenance; no wrapper just for count |
| AD-06 OS-specific process identity | `application/native_process/identity.rs`, Linux supervisor | Versioned exact identity codec and backend conformance; no generic portability claim before second real backend |

| Principle | Current qualitative assessment | Improvement focus |
|---|---|---|
| KISS | Five crates, no graph engine; complexity of durable state necessary but many overlapping paths | One vertical slice, avoid more guards unless evidence gap |
| YAGNI | Static routes; no live multi-model; continuation debt | Close/decommission speculative surface, no early plugins/UI |
| Rule of Three | Shared recipe/codec/validators for actual callers | Share real invariant, not superficial code similarity; avoid generic router |
| SoC | Core/adapter dependencies clean; plan registry directly on concrete adapter | When execution caller exists, move use-case authority to Application, keep SQL storage-specific |
| SRP | Split process driver, query/command, transaction modules; large transport/fixture | Profile responsibilities and split only with compiled behavior tests |
| High Cohesion/Low Coupling | Narrow ports; raw SQL constraints tied to state model intentionally | Keep one transactional authority, avoid extra state machine, document schema contract |
| Composition | Explicit composition root/ports | Ensure actual independent review and checker wiring, not nominal types |
| DIP | Domain std-only, Application independent of Tokio/SQLite | OS identity/provider semantics at boundary; verified adapter substitution |
| CQS | Read-only status/inspect/oracle; exclusive receipt output | Test no hidden migration and input mutation across current Rust paths |
| Fail Fast | Fail-closed live/legacy approved, typed errors | Runtime mismatch checks at reserve and claim, unknown recovery; no flag bypass |
| POLA | ACK not acceptance, unknown not zero, explicit migrate | Make plan lock and allowed scope prominent; idempotent inspect/replay, correct CLI status |

Keep rubric anchors, weights and thresholds exactly as current `configs/architecture_rubric.json`. If a planned improvement needs a port or migration change, record ADR, update precise guard only after review, demonstrate negative and positive tests. No cosmetic points or treating this document as authorized approval.

## 9. Performance and reliability

Local concurrency bound exists per SqliteStore, not machine/global. V9 approval uses separate short writer transactions; test contention and saturation before remote exposure. Do not hold lock over subprocess, LLM, network or benchmark. Fsync and artifact snapshot: DB backup is not external artifact backup; restore same DB + bytes + migration chain, verify independently before resume. SQLite transaction atomicity is not guarantee of power-loss durability across all storage devices.

Historical compiled comparator (1/4 workers) failed >3% on throughput/latency. New source has unmeasured extra validation/hashing and V9 guards, cannot infer improvement. Rebuild pinned G0 and candidate same host, pair AB/BA with raw trials, required coverage and RSS; compare each metric using correct direction, p50/p95/p99 and throughput. Benchmark script verifies report/identity but does not prove hardware comparability or independent execution. Profile startup/history, SQLite writer wait, serialization/hashes, process spawn and output polling. No weakening invariant for speed. Separate native fixture benchmark from CLI synthetic baseline, and future live workloads including provider latency/cost. See [release runbook](RELEASE_CLOSURE_RUNBOOK.md), `scripts/benchmark_compare_cli.py:231–248+`, `scripts/benchmark_native.py:71,204+`.

## 10. Alternatives and evolution decisions

| Alternative | Decision now | Reconsider if |
|---|---|---|
| Rewrite as Python 20-line multi-model loop | Reject as replacement; use minimal loop as comparison | Only prototype experiments, not durable authority |
| Use Codex CLI/App Server | Choose CLI for first live; App Server later | interactive approvals/session transport need confirmed |
| Use OpenHands/Goose SDK | Learn boundary, defer dependency | API-native agent/tool-loop requirement and measured reuse benefit |
| LangGraph/AutoGen | Defer, no second orchestration state machine | Dynamic graph needs beyond sequential proven, compatibility assessed |
| Temporal/distributed workers | Defer; SQLite local adequate for MVP | Multi-host failure model or queue scale requires service, cost justified |
| ACP/MCP | Later adapters, not authority | Multiple engine clients/API required, conformance and permission model |
| New crate per concern | Reject for current 5-crate repo | Actual independent ownership/deploy/dependency pressure |

## 11. Implementation/review handoff

Priority H00–H05 in [PROJECT_HANDOVER](PROJECT_HANDOVER.md): compile, stabilize native V9, define approved existing-run admission, prove controlled one-step. Do not add migration/engine/parallel features until compiler works. For source review use exact diff and test logs; independent review after genuine integration. Deliver artifacts (source, schema chain, raw receipts, benchmark, manifests) and checklist on same commit. Keep public commands/read-only behavior and explicit unsupported capabilities. After H05: restricted host and live Codex, independent reviewer+verifier and patch delivery; then multi-step and multi-model optimization. At no point should this source review be labeled production sign-off.
