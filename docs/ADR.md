# Sổ quyết định kiến trúc

**S1.1 compiled continuation:** giữ năm crate; `AttemptLease` + DB current owner/epoch; dispatch claim once + move-only grant/permit; QA lifecycle và budget riêng; migration tiến và immutable history; application-owned accounting; một `RunExecutor`. Build/test/lint Linux đã được thực thi. Xem [review hiện hành](ROUND1_COMPILED_REVIEW.md) và giới hạn native/production.


Ngày cập nhật: **28/11/2026 — S1 Foundation Hardening**. Các quyết định là baseline của dự án; mức code và validation thực tế nằm trong [IMPLEMENTATION_STATUS](../IMPLEMENTATION_STATUS.md). Các mục daemon/UI/delivery/distributed còn là target, không vì có ADR mà trở thành tính năng đã chạy.

| ADR | Quyết định | Lý do | Điều kiện xem lại |
|---|---|---|---|
| 001 | Rust modular monolith, ports/adapters | Ranh giới mạnh, local vận hành đơn giản | Scale hoặc isolation cần deployment riêng |
| 002 | Daemon sở hữu state, client mỏng | TUI/Web/MCP không tạo 3 workflow độc lập | Không thay đổi trừ use case embedded đặc biệt |
| 003 | 5 crate nền, module trước | Dễ quản lý, tránh 20 crate rỗng | Dependency/release/ownership độc lập rõ ràng |
| 004 | Tích hợp CLI trước, protocol nâng cao sau | Tận dụng runtime và login sẵn | Cần approvals/cancel bidirectional; App Server/ACP pass conformance |
| 005 | Role/engine/model/profile/worker tách biệt | Routing/failover không hardcode vendor | Không thay đổi |
| 006 | Snapshotter/Verifier tách Engine | Builder không tự xác nhận sản phẩm | Không thay đổi |
| 007 | SQLite một host, state+journal/outbox | Durable MVP nhẹ | Multi-coordinator/HA; xét Postgres/Temporal |
| 008 | Accepted tách Integrated/Released | Gate chất lượng khác external effects | Không thay đổi |
| 009 | Scoped policy/approval và broker effects | Tự động hóa có target/preconditions cụ thể | Chỉ nới qua config được phép |
| 010 | Lexical retrieval trước semantic | Tránh hệ RAG trước khi có nhu cầu đo được | Benchmark thể hiện cải thiện |
| 011 | Plugins qua versioned subprocess protocol | Rust ABI/dependency không là API ecosystem | Cần WASM/capability sandbox với benchmark |
| 012 | Tách engine API auth khỏi raw model runtime | API key không tạo coding loop | Xây API-native engine riêng khi có use case |
| 013 | Scientific profile có validation riêng | Test phần mềm không chứng minh mô hình khoa học | Thêm profile chuyên ngành được chuyên gia duyệt |
| 014 | Production theo release gates | Từ “production-ready” cần bằng chứng | Mỗi release bổ sung metrics/SLO |
| 015 | Pin nguồn tham khảo, ưu tiên Symphony cho outer harness | Có source mapping và build-vs-reuse có thể kiểm; không dùng `main` trôi làm provenance | Upstream thay capability hoặc ADR yêu cầu lấy code/dependency thật |
| 016 | Task/WorkflowRun/StepExecution/Attempt là identity/lifecycle riêng | Một run mới không reset lịch sử task; một retry không thay ID của attempt cũ | Thêm workflow loops/multi-repository cần schema revision rõ |
| 017 | Contract canonical, checker version/digest, expected result và named coverage | Gate có nghĩa kiểm chứng cụ thể; không chỉ criterion label/verifier name | Thêm loại expected result khi profile thật chứng minh cần; không tạo DSL tổng quát trước |
| 018 | Effective policy lấy từ trusted registry; grant không là client DTO | Client không tự giảm isolation/budget hoặc nâng quyền; store kiểm lại trước reservation | Thêm daemon authentication/multi-user principal, giữ authority boundary |
| 019 | RawEvidence → trusted ingest → VerifiedEvidence → immutable decision | Scope, invocation, artifact bytes và contract được đối chiếu độc lập Builder | Remote collector cần identity/attestation và artifact transport riêng |
| 020 | Transactional current state + append-only journal, chưa dùng full event sourcing | Invariant và recovery tối thiểu rõ, không bắt mọi aggregate phải replay toàn bộ event log | Cần replay nghiệp vụ/versioning có benchmark và migration strategy |
| 021 | Async ports trung lập runtime; rusqlite trong blocking worker | Domain/application không import Tokio; database command không giữ transaction qua engine I/O | Throughput/DB size vượt giới hạn đã đo; cân nhắc backend khác |
| 022 | Cause và effect certainty tách biệt; repair chỉ cho lỗi sản phẩm được xác định | Auth/quota/protocol/verification lỗi không dẫn tới Builder sửa code mù; unknown cần đối soát | Thêm recovery use case có evidence và bounded retry |
| 023 | Budget reservation là foundation S1 trước live dispatch | Restart không khôi phục budget đã dùng; unknown usage không trở thành zero | Mở rộng account/currency/provider limits; giữ lịch sử và dedupe |
| 024 | Code mới Apache-2.0, dependency governance và notices theo phân phối thực tế | Phân biệt license scaffold với upstream/engine và declared metadata với release compliance | Tái sử dụng source hoặc đóng gói native libraries/binaries mới |
| 025 | Offline conformance khác live capability | Parser/fixture pass không chứng minh CLI đã cài, credential, quota hoặc OS process control | Live probe có version/OS/provenance đạt suite trước activation |
| 026 | SQL là projection của aggregate và command boundary | Không serialize nguyên private Rust aggregates; schema bảo vệ integrity, Rust xác thực nghĩa và quyền | Mở rộng step DAG, verifier attempt hoặc process recovery cần migration |
| 027 | Domain Builder owner gắn exact scope + epoch; giữ mọi AttemptId | Chặn stale failure/freeze và reuse attempt qua reconstructed step | Hydration từ durable state và VerificationOwner phải giữ đồng bộ invariant |
| 028 | AccountingStore/types thuộc application; SQL bảo vệ arithmetic và projections | Engine protocol và SQLite cùng triển khai một contract; lỗi writer không được làm thiếu charge | Native terminal completeness, billing và continuation cần authority/receipt riêng |
| 029 | Bounded admission trước blocking pool, permit sống đến khi operation kết thúc | Tránh queue không giới hạn; lost ACK không đồng nghĩa transaction bị hủy | Daemon workload đo được mới thay default 64 hoặc chuyển actor/backend |
| 030 | Release benchmark ghép cặp AB/BA, pin source/binary và giữ mọi receipt | So sánh có oracle acceptance/reopen; không chọn lại mẫu để che regression | Live-engine/native workload và allocator profile là gate riêng |
| 031 | Mở schema hiện hành bằng snapshot đọc; migration lấy writer lock và đọc lại history | Tránh status reader tranh writer reservation; vẫn giữ digest/FK và concurrent-upgrade safety | Thay migration protocol hoặc persistence backend cần conformance mới |
| 032 (proposed) | Một controller local, durable claim trước effect, OS-specific ProcessSupervisor trong adapters, immutable candidate/checker khác quyền, typed reconciliation | Gắn DB authority với side effect thật; không tuyên bố exactly-once hoặc sandbox chỉ bằng trait | Chỉ chấp nhận sau G0/G1 ADR review và native fault gates; xem [M1 plan](NATIVE_E2E_IMPLEMENTATION_PLAN.md) |

| 042 (candidate) | Status/inspect mở existing current-schema read-only sau validate ID; migrate explicit; NativeWorkflowStore bảy method, abandonment riêng; reconcile transition ở application; receipt/metering tách khỏi observation transaction; rubric v1 | CQS, Fail Fast, POLA và capability tối thiểu, giữ SQL, schema và five-crate graph. Thay port pins có chủ đích; native begin_verification vẫn nhận VerificationStart::Claim, không tuyên bố tuyệt đối tách quyền claim theo kiểu. | Phải build/test/benchmark trên source mới; không tự approve rubric hoặc repository protections. |

Mỗi thay đổi lớn cần ADR riêng ghi context, phương án đã so, lý do, tác động migration và test cần đạt. Không mở lại quyết định chỉ vì một framework mới xuất hiện.

## Chi tiết quyết định S1

### Nguồn mở và quyền sở hữu implementation

[Symphony](https://github.com/openai/symphony/blob/be10a1b79df723d6d7612b5651c8522704dafb2e/SPEC.md) cung cấp baseline scheduler/runner/workspace/reconciliation phù hợp outer harness. S1 tự xây invariant bằng Rust và giữ transactional evidence/budget store; không embed reference runtime Elixir. Source pin/license/file digest, phạm vi đã đọc và `built=false` nằm trong [reference lock](../references/upstream-lock.json). [RESEARCH](RESEARCH.md) giải thích khác biệt và quyết định build-vs-reuse; code được khảo sát không tự trở thành dependency hoặc source đã sao chép.

### State, journal và persistence

`StateStore` thay toàn bộ việc `save(Task)` bằng các command có semantic scope. Start attempt lưu run/step/attempt/reservation/event atomically; verification commit lưu artifact/invocation/evidence/decision/run/budget/event atomically. Đây là current-state model có journal kiểm toán, chưa phải hệ thống replay event để dựng mọi state. Không có yêu cầu giữ database transaction mở khi engine/build/test chạy.

S1 chọn rusqlite với SQLite WAL trên filesystem local và `spawn_blocking` để giữ application ports async. Mỗi connection bật foreign keys và recursive triggers; trigger immutable cần cả hai khi thao tác low-level dùng `INSERT OR REPLACE`. Schema digest có kiểm khi mở lại; khác schema cần migration rõ, không sửa âm thầm database hiện có. SQL không chứng minh hash/provenance, authentication hoặc whole-process termination; trusted Rust services chịu các nghĩa vụ đó. Bỏ future đang chờ DB không phải rollback acknowledgement: phải đọc lại state khi không biết commit outcome.

Schema của operations/outbox/approval/lease được chuẩn bị cho tác động ngoài. S1 chưa có dispatcher/reconciler phát hành và không bảo đảm exactly-once external effects chỉ từ unique idempotency key.

### Repair, blocked và lịch sử không bị ghi đè

Decision accepted là terminal đối với candidate/run đã xét. Decision rejected không bị sửa để trở thành accepted; repair tạo attempt/candidate/decision mới. Gate chỉ khuyến nghị Repair khi lỗi là deterministic expected-result mismatch. Evidence thiếu, skipped, checker error, scope/checker mismatch hoặc thiếu coverage dẫn tới Blocked. Cause với effect partial/unknown cần reconcile; không chuyển engine hoặc retry ngay để che trạng thái cũ.

S1 có một step projection cho lát implementation/verification. Attempt của Builder hoàn tất khi snapshot được freeze; lỗi verifier không đổi một builder attempt đã succeeded thành failed. Nếu verdict sản phẩm bị từ chối, `StepExecution::request_repair` yêu cầu đúng decision/candidate/run/attempt để chuyển step sang retryable; SQL cũng giữ lifecycle guard tương ứng. `Prepared` và `CancelRequested` ở domain/execution contract không được hiểu là persisted process checkpoint: S1 chưa có OS process execution. Mở rộng verifier attempt/worker sẽ cần schema/command riêng.

### Bằng chứng đạt foundation và giới hạn nghiệm thu

Tests kiểm quan hệ/scope, policy, ingest, transaction rollback/reopen, budget và protocol fixtures. Architecture guard duyệt dependency normal/dev/build, target-specific, alias và workspace inheritance, kể cả cách viết underscore còn được Cargo edition 2021 chấp nhận. Guard đó không phải bộ phân tích toàn bộ ngữ nghĩa Rust hoặc vulnerability scanner.

Quyết định dùng Apache-2.0 và automated dependency gates không thay việc kiểm advisory snapshot hoặc third-party notices của binary phát hành. CI YAML ba OS, offline fixture pass và local Linux pass có trạng thái riêng. Engine thật, sandbox, daemon crash recovery, remote CI và production evidence vẫn phải theo các gate trong [ROADMAP](ROADMAP.md).



## ADR 033–037 — Native implementation candidate (28/11/2026)

### 033. Một authority lưu bền, hai loại owner, permit chỉ từ claim mới

Giữ năm crate; không tạo generic engine framework hoặc distributed queue. Hydrate Builder/Verification owner từ persisted scope/epoch/revision/fence và history. Hydration cấp quyền transition có điều kiện, không cấp quyền spawn. NativeJournal ghi intent rồi claim trước effect; request digest bao gồm authority và spawn configuration. Lost ACK hoặc reload không tạo permit thứ hai. Trường hợp crash giữa claim và đăng ký process phải giữ Unknown; hệ thống không tuyên bố exactly-once external effects.

### 034. Process identity và exit proof là dữ liệu bền, inventory không thay receipt

Linux identity gồm boot, PID namespace inode, PID/start ticks/group. Kiểm namespace trước khi đọc PID; tránh nhận nhầm process ở các namespace có cùng PID. Supervised teardown phân biệt owned group với isolated PID namespace. Receipt redacted/canonical ≤64 KiB được hash và lưu bytes trong artifacts, cùng observation/projection/event trong một transaction. Terminal cần exit preimage + teardown + effect + complete usage, đồng thời không quarantine. ReconciledStopped chỉ gỡ uncertainty về process; không tự suy exit/effect/usage đã mất. Migrations 0001–0006 bất biến; 0007 forward-only sau khi phát hành. Các DB v7 tạm từ development có digest khác được giữ làm lịch sử, không tự recertify.

### 035. Raw Git export và checker có provenance độc lập

Dùng pinned commit/tree và raw blob thay linked worktree vì shared Git metadata/config/hooks/filters tăng trusted surface. Export/freeze có giới hạn file/bytes/entries/depth, từ chối symlink/submodule/hardlink/special files và path không an toàn. Candidate manifest chỉ hợp lệ khi serialized identity và bytes thật khớp. Checker script tin cậy nằm ngoài builder tree, không import code dự án; coverage/actual hash/exit/receipt được collector đối chiếu. Read-only chmod của fixture không được gọi là isolation cho mã ác ý.

### 036. Controller sở hữu job; authenticated local protocol tối thiểu

Controller lock private được lấy trước mở DB. Unix transport dùng SO_PEERCRED cùng euid, HMAC-SHA256 challenge một lần, nonce mới và request/response binding; token 0600, directory 0700, path không symlink/hardlink. Chỉ nhận typed commands capabilities/status/inventory/run-fixture; client không chọn principal/argv/model. Default read-only; run-fixture cần opt-in explicit. ACK sau durable intent không phải verdict. Disconnect client không hủy job; restart controller không replay claim. AF_UNIX unavailable ở host kiểm chứng làm conformance gate unavailable, không nới transport sang TCP không xác thực.

### 037. Evidence có scope, capability thiếu không là success

Core CI, fixture oracle, fault matrix, controller transport, isolation và live conformance là gate riêng. Script CI chỉ diễn giải exit125 của named capability probe có schema/status đúng là unavailable; vẫn trả nonzero cho gate bắt buộc. Retain mọi trial, source/binary digest trước/sau và failed receipt. Native benchmark quan sát fixture không có comparator lịch sử hoặc provider cost; không dùng nó để thông qua yêu cầu ≤3%/allocator/live. Kế hoạch gốc và các hard cap vẫn giữ nguyên đến khi có đầy đủ bằng chứng.


## ADR 038 — Native workflow/operation lifecycle coupling (repair candidate)

Migration 0008 is forward-only; v1–v7 bytes remain unchanged. Same-run unresolved native operations block workflow and reservation transitions and replacement admissions/claims. Only current-owner durable no-claim abandonment may close a Prepared historical-policy intent; it does not grant a spawn or authorize a stale observation. Existing stranded claimed histories remain blocked. This does not claim workspace-global mutual exclusion.

## ADR 039 — Controlled fixture guardian and role-specific fault evidence

An embedded fixed Python guardian owns the Linux process group and retains monitoring through controller death; only trusted controlled fixtures use it. Independent component tests are not integrated Rust or hostile sandbox evidence. Process receipt identity is group leader; missing receipt stays unknown. QA faults must select explicit role and phase. Compiled non-regression requires a fresh paired measurement; batch migration-history lookup never omits digest or FK checks. See [repair report](INDEPENDENT_REVIEW_REPAIR_REPORT.md).


## ADR 040 — Capability composition và quy chuẩn phát triển bền vững (architecture refactor candidate)

**Context:** `StateStore`/`NativeJournal`/`NativeStages` rộng hơn nhu cầu caller, recovery nhận quyền spawn, native coordinator giữ cả lifecycle driver và SQLite facade giữ nhiều trách nhiệm. User yêu cầu KISS, YAGNI, Rule of Three, SoC, SRP, cohesion/coupling, composition, DIP, CQS, Fail Fast và POLA.

**Decision:** giữ năm crate, không thêm dependency/migration. Tách 17 StateStore methods thành 5 capability ports; `StateStore` là fresh-run composition không có method và không bao gồm retry. Tách native journal, Builder/Checker/receipt codec, ProcessSupervisor/ProcessInventory; read-only inventory không sở hữu observation writer. Driver và SQLite module decomposition di chuyển implementation hiện có, không đổi transaction ordering. Linux identity encoder/decoder ở cùng module; không khẳng định OS-neutral identity. Quy chuẩn duy nhất tại [ENGINEERING_PRINCIPLES](ENGINEERING_PRINCIPLES.md) được liên kết từ AGENTS/CLAUDE và source binding; CI có negative guards cho capability membership.

**Alternative rejected:** big-bang rewrite, thêm crate/service, full CQRS, abstract factory cho engine/OS chưa có, thay SQLite, wrapper chuyển tiếp nhiều tầng; không có nhu cầu hoặc evidence để biện minh. Các tổ hợp capability hiện tại có caller thực; không chia một trait cho mỗi method bằng máy móc.

**Compatibility:** CLI/DTO/schema/migrations/receipt bytes không chủ đích thay đổi; Rust trait import/implementation và NativeRunExecutor/NativeReconciler composition thay đổi trong candidate 0.2.1. Giữ identity_text re-export để giảm breakage. Khôi phục bằng đúng input ZIP, không downgrade DB hoặc rewrite history. Không được dùng guard textual làm chứng minh semantics; compiler, Rust tests, 32 native fault cases và benchmark phải chạy lại trên source cuối. Các native/cross-platform/live/security gates vẫn blocked. Xem [báo cáo](ARCHITECTURE_REFACTOR_REPORT.md).


## ADR 041 — Guard chống architecture drift và review độc lập

**Context:** audit riêng trên architecture foundation candidate tái hiện 6 mutation lọt qua guard cũ (method cùng dòng, query return permit, field writer cùng dòng, caller StateStore mới, direct std I/O, sửa migration lịch sử). Manifest dependency không chứng minh purity; source fingerprint cũ không theo dõi `.cargo` và một số build/governance inputs.

**Decision:** gia cố guard hiện có thay vì tạo framework phân tích Rust: pin 14 contract bodies đã review, khóa composition, scan direct std I/O và caller, pin migration bytes + LF checkout; bổ sung PR template 11 nguyên tắc và job architecture chạy trước core; CI và oracle cùng mở rộng input set độc lập. Không sửa runtime Rust, Cargo manifests hoặc migration. Guard textual không chứng minh semantics; không được tự cập nhật pin để hợp thức hóa drift. Bắt buộc review độc lập và repository protection bên ngoài repo, chưa được cấu hình/kiểm chứng trong candidate này.

**Acceptance:** regression probes, toàn bộ available core tests, source unchanged, same-commit remote required checks và reviewer sau khi có compiler. CQS startup migration, Linux contract, fixture coupling và các gate live/performance còn mở. Không nâng trạng thái production. Xem [quy chuẩn](ENGINEERING_PRINCIPLES.md).


## ADR 042 — Query-only database access, minimal workflow capability and review rubric v1 (candidate)

**Decision:** Status/native inspect validate typed IDs before opening an existing current-schema DB using SQLite READ_ONLY and query_only. Return only read-port opaque type, with compile-fail regression. Old schemas require explicit `harness migrate --database <path>`; explicit command startup still may migrate (including demo, serve and reconcile). SQLite may maintain WAL sidecars. Separate inspect/reconcile and move the restart quarantine transition to NativeReconciler. Daemon query functions depend on readers; serve still owns writer. NativeWorkflowStore composes seven used methods; synthetic-only settlement is no longer in native abandonment port. Split receipt payload/validation and metering transaction helpers from observations without changing SQL or owner transaction. Pin rubric v1 (11 equally weighted principles, 33 anchored checks, five hard caps, source-bound evidence and required gates).

**Trade-off:** Narrowing Rust trait imports is an intentional source-level break in unpublished candidate; public DTO/migration bytes unchanged. Query errors for old/missing DB are intentional, not a silent upgrade. `VerificationStart::Claim` remains reachable by shared verification reservation contract; native passes ReserveOnly and storage enforces authority. No claim of total compile-time effect isolation. Linux semantics, continuation, shared fixture composition and transport responsibilities remain bounded debt. No generalized backend abstraction without a second backend. `migrate_existing` does not create missing DB; explicit commands still use existing startup semantics where documented.

**Acceptance/rollback:** Build/format/clippy/tests + native fault matrix + benchmark <=3%, independent rubric review and protected CI required. If incompatible, revert this candidate to exact input source (schema unchanged), preserve audit receipts. No rollback by altering migration history. No new crate or dependency. See ARCHITECTURE_RUBRIC.md.


## ADR 043 — Single receipt encoding and explicit read-only backup (candidate)

**Decision:** ProcessReceiptCodec exposes one encode_receipt operation returning the digest and exact serialized bytes together. Move the canonical process metadata and unmetered fixture usage helpers from checker to process_receipt; preserve existing checker helper re-exports and v1 JSON fields. The internal port signature changes deliberately; the golden-preimage Rust test is required before acceptance. Other callers may still encode independently. Reuse backup_snapshot for explicit backup_existing, opening a known existing schema read-only, including v7, without upgrading the source. Destination creation remains exclusive and validation remains mandatory. This supports backup before explicit migration; WAL sidecar behavior is not a promise of directory immutability.

**Rationale:** one encoding eliminates a potential mismatch of independently produced digest/bytes; separation keeps generic process evidence outside Checker. Backup must not hide schema mutation. No new crate, dependency, schema or framework. Roll back source to the verified input archive if integration fails; never rewrite migrations. Independent review and Rust tests remain pending.

## ADR 044 — Source-bound evidence v2 and fail-closed benchmark (candidate)

**Decision:** CI receipts bind exact per-gate log bytes, requested inventory and source snapshots. Fresh output directories are exclusive. Native gates require a successful Cargo build and matching executable artifact hash in the same run; stale binaries cannot count as evidence. Supply-chain CI uses the same runner. Benchmark build identity includes embedded assets, and report review recomputes paired trial metrics and rejects missing critical RSS, malformed trials, stale candidate source or wrong threshold. Keep rubric v1 weights, anchors, thresholds and hard caps unchanged. Old receipts are historical, not current eligibility evidence.

**Limits:** hashes detect inconsistent bytes, not forged execution or reviewer identity. The scorer cannot prove comparator legitimacy, binary build provenance, statistical non-inferiority, protected branch policy or independent approval; these remain external review requirements. A failed or absent benchmark blocks eligibility. All failed receipts are retained; no resampling to green.


## ADR 045 — One concrete fixture recipe; command result distinct from transport success (candidate)

**Decision:** Keep fixed fixture request construction and default policy in the existing `native_fixture` adapter. Both CLI and daemon call the same concrete functions; validate all typed identifiers and contract before fixture IO or job admission. Controller still owns the principal, durable ACK, admission and process wiring; its 128-byte input limit remains unchanged. No shared engine factory, DI framework or authority minted by the recipe. Existing v1 JSON fields, identity suffixes, titles and budgets stay unchanged.

**Compatibility:** `native client` exit 0 now requires a valid positive command response: query result bound to request or durable submission ACK (not acceptance). Explicit error, rejection, unknown ACK or mismatched response returns 2; transport/JSON decoding failure remains 3 through the CLI error path. A client must poll durable status on unknown ACK, not resubmit based on a nonzero exit. This deliberate CLI behavioral change requires compiled regression and socket conformance; it is not an accepted release yet.

**Rationale:** Same fixture invariant should not drift between two trusted entry points; the Rule of Three exception is narrowly justified by shared scope/budget/contract invariants. Pure recipe and response contract are covered by four new Rust unit tests, not run here. Rollback to exact input source if compiler/integration rejects. No DB schema or dependency changes.

## ADR 046 — Strict capability and measurement observations (candidate)

**Decision:** Require schema v1 and actual JSON booleans for native capability; restricted success requires both containment flags. Controller conformance must include the five reviewed named cases and a consistent nonzero Rust test summary, not just cargo exit 0. Require the same resolved native executable path and digest before/after each native gate. Reject invalid RSS at each trial before aggregation, including noninteger and nonpositive values; explicit missing resources still block the critical metric gate. Preserve prior receipts and the rubric thresholds. These checks validate observed shape/consistency, not authenticity or security containment by themselves. Full native binary, live and remote conformance remain required. Rollback only with review of the regression evidence, not by ignoring failed gates.


## ADR 047 — Guardian reaping and pinned-toolchain evidence (candidate)

**Decision:** The existing trusted Linux guardian resets inherited SIGCHLD to default and requires PR_SET_CHILD_SUBREAPER before spawning the fixed worker. After Popen has collected the direct worker's exit status, the guardian collects adopted descendants with nonblocking waitpid and checks remaining group members before clean exit. A refused capability prevents spawn. Parent loss, deadline, forced group termination and signal exit retain the existing conservative receipt policy. This is not a security sandbox or a promise to reap descendants after the guardian itself is killed; a subreaper outside that group may still be necessary. No PID from persisted history is signalled by this change.

**Evidence:** CI reads the exact release channel from rust-toolchain.toml; missing tools block Rust-dependent gates, wrong versions fail before executing those gates. Completed scoring receipts with a passed Rust-dependent gate must record matching rustc/cargo versions and channel. Record the active gate before invocation, preserve captured timeout output, and do not treat interrupted receipts as complete. No scoring weights, hard caps, gate list or migration changed. Version strings and local hashes are consistency evidence, not signed build provenance.

**Rollback/acceptance:** Revert this slice if compiled integration or independent review rejects it. Preserve historical failures and original schema bytes. Controlled guardian component tests do not replace the Rust supervisor, 32-case native matrix, sandbox, live or benchmark gates.


## ADR 048 — Separate CI gate planning from process ownership (candidate)

**Context:** A controlled Linux regression reproduced a late filesystem effect by an ordinary descendant after the old runner returned timeout 124. The direct-child `subprocess.run` timeout is not group termination. Gate planning was embedded in the effectful CLI path, which made mode/OS equivalence difficult to test. Invalid toolchain pin validation happened after creating the receipt directory.

**Decision:** Keep one CI runner and one gate inventory; extract the concrete, side-effect-free planning function (`plan_gates`) and use it from the CLI entrypoint. Do not change gate ordering, command arguments, platform selection, rubric, gate thresholds or receipt schema. Validate the exact toolchain pin before creating the output directory. Own POSIX gate subprocesses in a new session/group and signal only the unreaped direct child's owned group when communication times out or normal interruption unwinds the runner. Reap the direct child and close the pipe without a second unbounded communicate. Preserve timeout 124 and partial output; explicitly record unconfirmed cleanup. A normal SIGTERM of the CLI unwinds the active gate. Normalize SIGCHLD only at the CLI entrypoint; reject library invocation with non-default SIGCHLD before spawn, preserving ownership of exit status. The old runner also reproduced false success (worker exit 7 observed as 0) with inherited SIGCHLD ignore. Non-POSIX subprocess behavior remains unchanged.

**Rationale and limits:** SoC/SRP (plan, execute, record), KISS (two concrete functions, no new framework or dependency), Fail Fast/POLA (validate before writing, no implicit success on timeout). This is trusted CI cleanup for same-group descendants, not hostile containment, native supervisor changes, or a guarantee after SIGKILL/host death. Detached process groups, signal arrival during process startup, and Windows process-tree cleanup are not certified. Receipt incomplete on interruption; no cause established for historical CI interruptions. Test actual Linux processes, simulate gate planning for three platforms, preserve prior failed/incomplete receipts. Restore input archive if regression; no schema or Rust source change. Mandatory compiled/native/benchmark and external review remain blocked.

## ADR 049 — Native benchmark evidence contract (candidate)

**Context:** The native measurement harness used process exit codes as its final verification predicate. A synthetic reproduction with both codes zero but no accepted declarations and incorrect accounting passed. A copied historical fixture upgraded to v8 was independently accepted with a modified migration digest when the optional source root was omitted. These are measurement-contract defects, not proof of new Rust execution failures.

**Decision:** Keep measurement, cross-report assessment and aggregate decision separate within the existing concrete Python harness. Pass the actual oracle source root; require matching run/database, controlled fixture profile, explicit acceptance and native completion, independent verified outcome, migration-source verification and unmetered charge agreement. Treat ambiguous/malformed reports and timeouts as invalid, including a timeout followed by exit zero. Use one `operation_verified` predicate for measured error counts, warmup failures and the full sample gate. Keep logs and hashes for both reports, including partial timeout evidence; record unconfirmed direct-child cleanup. Mark the native benchmark plan schema v2 because the meaning of verified operation changes. No new crate, dependency, migration, runtime abstraction, or rubric threshold.

**Limits and compatibility:** Historical native measurements retain their original scope and bytes; do not retroactively certify or invalidate them as current execution. New v2 readers must distinguish reported acceptance from independently corroborated completion. The benchmark still measures a controlled fixture, has no native comparator and is not production certification. Direct-child timeout cleanup is bounded, not containment or a guarantee against detached descendants. Rust build/behavior/benchmark gates remain blocked until tested on the pinned toolchain. Roll back by exact input archive or source patch, preserving receipts.

## ADR 050 — Bounded independent snapshot scan and change detection (candidate)

**Context:** The previous independent fixture oracle combined canonical manifest validation and descriptor-relative tree IO. A deterministic fault injection substituted a FIFO after `stat` and before `open`; the reader did not finish within the two-second probe limit. A separate injection renamed the candidate root after hashing the expected bytes and replaced the public path with a different tree; the previous reader returned an accepted byte observation for the retired root. These are component-level reproductions, not a claim that the fixed trusted Builder performed these actions in production.

**Decision:** Preserve the manifest, hash and result schemas, byte/depth/file/entry limits and independent oracle. Separate pure `candidate_manifest`, concrete `scan_candidate` and `snapshot_bytes` coordination. Require nonblocking, no-follow file open and validate descriptor identity, file type, size, link count, mode and nanosecond mtime/ctime before/after reading. Bound file count and aggregate bytes before opening the next file. Bind opened directories to their lstat metadata and compare directory stamps on exit. On a byte match, repeat the bounded walk in metadata-only mode and compare paths and stamps, including the root path. Do not hash bytes twice. Reuse the same walk for both scans so bounds and entry validation cannot diverge. The existing `benchmark_oracles` gate composes the benchmark-contract and Linux snapshot-component test suites; the mandatory gate inventory and rubric v1 are unchanged. Other OSes explicitly skip the Linux-specific component tests; that is not native-platform certification.

**Rationale and limits:** KISS/Rule of Three (concrete shared invariant, no new library/framework), SoC/SRP (manifest validation separate from IO), CQS (read-only observation), Fail Fast/POLA (reject an observed change or unsupported operation). An extra O(entries) metadata scan is a deliberate correctness cost; no compiled performance claim. This is not an atomic filesystem snapshot, hostile-device-open protection or an isolation boundary. A frozen, trusted candidate is still required, and metadata checks cannot prevent all changes after observation. Independent oracle reports retain their shape and add a limitation statement. Full Rust/native/fault/benchmark and external-review acceptance remain blocked. Rollback by restoring the input ZIP or reversing the source patch; keep every historical receipt and migration unchanged.

## ADR 051 — Replay native observation state and isolate receipt output (candidate)

**Context:** Isolated historical fixture copies reproduced an accepted run with a forged observation event state, incomplete runs with incorrect state or quarantine projections, and an accepted result with a changed migration digest when the caller omitted `--source-root`. A JSON array in an event caused an uncaught AttributeError. Separately, the CLI could overwrite its own input database with an error receipt using `--output`.

**Decision:** Keep the existing independent fixture oracle and validate the full per-event native state projection after receipt/causal pairing. Replay the controlled fixture's claim, observation, quarantine and teardown semantics; require the recorded event state and final projection to agree. A stopped inventory never supplies an exit receipt. Reject non-object business events before projection. Always check migration digests against the explicitly supplied source root or the oracle's repository root by default. The optional report destination must be a new file outside the frozen candidate and cannot be a database or SQLite sidecar. Use exclusive creation even after preflight. Preserve the existing success report shape; explicit output collision fails without claiming success.

**Rationale and limits:** SoC/SRP (pure history replay separate from IO), KISS (one concrete fixture-specific projection, no generic state-machine framework), CQS/Fail Fast/POLA (read-only verification; explicit, non-overwriting receipt creation; malformed or contradictory evidence is rejected). Replay is independent of Rust and does not confer process authority or prove actual OS execution, sandbox isolation, or an atomic filesystem snapshot. This is not an oracle for retry/abandon/resume workflows. Path preflight is not protection against a hostile concurrent parent-directory replacement. Existing caller-selected source roots remain trusted inputs; the default now fails closed if migration source is missing. Do not modify historical migrations or old receipts. The existing benchmark-oracles gate runs the component regressions; binary-dependent tests remain required. Rollback with the exact input archive or inverse patch. No score or release upgrade without all gates and independent review.

## ADR 052 - Release closure, database restore evidence and host handoff

Status: implemented test coverage; current Rust integration unverified. Do not
add a second backup implementation or a generic release orchestrator. Use the
existing native backup command for a new restore destination, validate the
independent oracle with preserved frozen candidate bytes, and explicitly
migrate only the restored copy. The native oracle suite now exercises backup,
restore, refusal to overwrite/corrupt source, and legacy-schema migration.
A historical v7 SQLite online-backup/restore/migration rehearsal on archived
fixture copies is useful component evidence, but does not prove Rust command
behavior, recovery authority, live execution, or an atomic cross-resource
snapshot. Keep unknown state quarantined; never replay archived identities.
The operator runbook specifies the exact host and benchmark commands and
retains every existing acceptance threshold. This ADR adds no crate,
dependency, migration, live capability or architecture abstraction.


## ADR 053 — Controlled runtime cancellation and component integration (candidate)

**Context:** Real Linux probes reproduced three defects in the embedded fixture guardian: TERM delivered before worker spawn was ignored and an effect occurred; a worker trapping TERM and returning zero yielded guardian exit zero; and a blocked inherited TERM mask reached the worker. The controller's separate stop-cause classification is still required and was not compiled in this environment.

**Decision:** Latch TERM during admission and worker execution; refuse an already-observed cancellation before spawn; unblock TERM and CHLD before launching the worker; relay direct TERM to the owned group and bound escalation by the existing grace/deadline. If the worker exits zero after observed cancellation, terminate the guardian by TERM rather than returning successful completion. Preserve the worker's actual signal termination even if that signal was blocked in the guardian. Normal post-exit cleanup retains its existing semantics: the guardian's own group TERM is not a fresh cancellation. The Rust supervisor remains the authority for stop cause, including external cancellation during post-exit cleanup. The check before spawn cannot atomically exclude a cancellation racing with the spawn call; cancellation does not undo an effect. No signal addresses a persisted PID or an unowned group. These are controlled same-group Linux fixture guarantees, not hostile descendant containment or a security sandbox.

**Integration evidence:** Execute exact embedded Builder and Checker script bytes from the source, on a test-owned pinned Git commit with a dirty checkout, through separate real guardians. A test-supplied export and manifest (not the Rust snapshot collector) are checked by the independent oracle. Pass/fail/missing/malformed output and post-check mutation are exercised. A second test-owned controller uses migrated SQLite, commits a durable claim, spawns the guardian, and exits abruptly before an original exit/effect receipt. Both committed and uncommitted running observations are tested across reopen; the effect occurred once, the ordinary worker stopped, the claim and held reservation remain, and schema guards reject failure/revision advancement or unknown settlement. This does not execute the Rust controller, Rust transaction logic, reconciliation commands or live engine. Do not infer provider accounting or exactly-once effects.

**Acceptance/rollback:** No new crate, dependency, migration, gate, rubric weight, live capability or policy authority. Keep exact source/build tests and all failed/incomplete receipts. Current Rust/native/32-fault/benchmark gates require the pinned compiler and authorized host, and independent review remains mandatory. Revert the slice if compiled integration finds incompatible behavior. No production acceptance.

## ADR 054 — Bound read-only probe pipe completion (uncompiled repair candidate)

**Context:** `bounded_command::capture` is shared by actual Git object export and installed Codex version/help probes. The previous leader `try_wait`/kill-and-wait loop was followed by unconditional joins of blocking pipe readers. A descendant retaining a pipe can prevent those joins from finishing even after the leader exits; the advertised probe deadline therefore does not bound caller completion. A controlled OS mechanism experiment with a disposable process group demonstrates this failure mode, not execution of the old or new Rust binary.

**Decision:** Use the same absolute deadline for child completion and both bounded pipe drains. Collect the two bounded reader results through one-slot channels rather than unbounded joins; only reap the leader on the normal path after both drains complete. On Linux make read ends nonblocking with the existing rustix dependency so a reader can observe the deadline even if another process retains a writer. Spawn the read-only tool in a new group and, on error, check waitable child ownership using waitid with WNOWAIT before attempting group termination; do not signal an unowned or previously reaped numerical group. Attempt bounded leader reaping after failure and explicitly report unconfirmed cleanup. No new public port, dependency, crate, migration, or live execution authority. The existing ten-second probe budget remains, followed by at most a one-second reaping attempt in the ordinary error path. Process creation and OS scheduling are not a hard real-time bound.

**Scope and acceptance:** Linux same-group error cleanup is not containment of escaped descendants, a security sandbox, or guaranteed descendant reaping. The caller no longer joins indefinitely on other platforms, but blocking reader threads may remain until their writers close; group cleanup outside Linux is not implemented or verified. Exclusive ownership of the child (no concurrent external reaper) remains a precondition. Four Rust regression cases exercise normal byte/exit status, both output caps, a leader exiting while a child retains a pipe, and a running leader that closes both pipes. They require the pinned Rust toolchain and are not marked executed here. The OS experiment and static boundary checks do not verify the repair. Rebuild, format, lint, execute the tests, rerun native faults/controller and paired benchmarks before closing any criterion. Roll back the slice against its exact input if compiled verification rejects it. Keep live Codex fail-closed.

## ADR 055 — Operator role routes and read-only structured plan proposals (uncompiled)

**Context:** The operator approved role-based routing, structured Planner output, provider-neutral handoff, bounded repair and later multi-model execution. ADR 005, 016–019 and 022–023 remain authoritative. The pinned compiler remains unavailable; live engine activation is not permitted. This first slice has concrete read-only CLI callers, not a second orchestration state machine.

**Decision:** `planning-context` validates three fixed operator route selections (Planner/Builder/Evaluator) against a supplied local policy file, reuses canonical policy/contract digests, and publishes criterion IDs and an exact route-file digest. `check-plan` accepts a schema-v1 proposal separately from the operator's routes, requires matching project, policy/contract/routes digests and positive task/plan revisions, a bounded topologically ordered list of logical steps, lexical relative path proposals and complete references to frozen criterion IDs. The Planner does not supply engine credentials, acceptance values, role routes or retry authority. `EngineSelection::validate` is shared with the existing request validator; this is syntax validation only. `--step` renders a provider-neutral *proposal* handoff, with unresolved prerequisite status and no authority, profile labels or native session IDs. Model/provider selection is static and no provider is mandatory. The new application module is pure; adapter owns JSON, digest computation and local inputs, CLI composes. No changes to effective policy repository, session/claim/permit, transaction or acceptance semantics; no new crate, external dependency or migration.

**Boundaries:** Supplied files are not the trusted runtime registry; hashes bind bytes, not provenance or approval. Route allowlisting is project-wide, not yet enforceable per-role runtime authorization. Path validation is lexical and intentionally portable ASCII; workspace authorization and isolation remain separate. Proposal task ID/version are not registered or compared to durable state. The handoff is not a continuation grant or proof of completed steps, reviewer independence or verified acceptance. Do not persist or dispatch on the basis of its JSON. No auth material should be placed in objectives or model labels. The two commands are intended for trusted local regular files, not adversarial filesystem concurrency. No provider call, repair loop, cost accounting extension, policy mutation, push or release is enabled.

**Verification/rollback:** New adapter and CLI tests require pinned Rust. The old component suites and boundary guards are retained; no rubric or gate adjustment. Read [operator workflow](ROLE_ORCHESTRATION.md). If compiled tests fail, fix this slice or revert it; do not expand live functionality without baseline Rust/native verification. A future execution slice must load routes/plan from a trusted registry, validate scope/revisions and actual workspace constraints, use existing durable claims/reservations and run deterministic checks. ADR 054 and AD-01–06 remain open.

## ADR 056 — Trusted single-step plan approval, deliberately closed dispatch

**Status:** candidate, author-reviewed only; Rust build and behavioral integration pending.

**Context:** ADR 055 local proposals are not authority. There is no independent step acceptance contract in the current run model. The interrupted prior work did not leave a recoverable complete source archive; this slice is reimplemented from the verified ADR 055 archive.

**Decision:** Reuse the registered active task version, current canonical policy, acceptance contract, existing local-owner composition-root principal, and existing SQLite writer serialization. A plan approval is an explicit administrative action on a ready task with no execution history across its runs. Accept exactly one step covering the frozen full contract. Store exact proposal bytes and SHA-256 in append-only revisions, starting at 1. Store exact operator role routes once per policy revision. Changing routes requires rotating policy. Exact replay of the current head under the current policy returns a receipt without a second insert; a different document or stale revision conflicts. Inspect uses an existing current-schema read-only connection and revalidates digests. No credential values or native session authority are emitted. The run ID in these commands locates the registered task; it is not yet a durable per-run step-execution binding.

**Authority:** migration 0009 adds two tables and relational guards. Approval and legacy reservation serialize under BEGIN IMMEDIATE. A task version with any approval cannot enter legacy running state or insert an attempt. Older unplanned tasks retain the existing path; new task versions require their own plan if using the new path. No exemption, permit, dependency satisfaction, live engine, final acceptance or delivery is implemented. Approval currently intentionally makes that task version non-executable; use disposable registered tasks only until plan-aware admission lands. No implicit migration. OS local-owner and trusted database remain the trust boundary; SQL cannot authenticate arbitrary DB writers or independently compute SHA-256. No remote API or auto task intake.

**Verification:** V9 component tests execute actual migration and adapter insert/start SQL, including competing writers, immutable rows, conflict, policy rotation and before/after commit process death. Six Rust integration tests cover exact replay, principal/plan checks, route conflict, legacy reservation refusal, stale approval and missing DB; not executed here. Native fixture oracle requires the exact V9 migration chain by default, permits V8 only through an explicit historical API argument, and refuses plan-backed execution. No previous migration bytes, Cargo, rubric or native work plan changes; new migration hash is appended to the existing guard. No new port or crate. See [Trusted Single-Step](TRUSTED_SINGLE_STEP.md).

**Next:** restore pinned compiler and run all Rust/migration/native gates; complete durable step/run/attempt binding and atomic plan-aware admission using existing authorization/reservation/claim; never lift the legacy guard based on untrusted JSON. Verify the single-step full-contract path before introducing per-step decisions or multiple engines. No release acceptance.


## ADR 057 — Documentation baseline reconciliation and handover

**Status:** documentation-only candidate refresh, not release or a new runtime capability. Implementation remains ADR 056 (schema V9).

**Context:** accumulated README/status banners used several historical checkpoints as current. Planning approval now intentionally blocks legacy admission. Source-bound receipts include architecture/ADR text; documentation changes therefore change the source fingerprint even with byte-identical runtime.

**Decision:** retain five crates, every migration 0001–0009, Cargo.lock, tooling, original 23-item plan and rubric unchanged. Consolidate README/status; preserve previous documents in `.audit/handover-refresh/original-docs/` and all historical reports/receipts intact. Add [project handover](PROJECT_HANDOVER.md), [architecture handover](ARCHITECTURE_HANDOVER.md), [research refresh](RESEARCH_REFRESH_2026-11-30.md) and [document index](INDEX.md). Mark future architecture explicitly proposed; no permit, migration or engine activation. Survey documented upstream contracts; no vendored source or dependency change.

**Next:** pinned compiler and current V9 integration first; minimal plan-to-run/step/attempt binding and transaction admission/claim in existing authority, explicit new oracle contract for plan-backed proof. One controlled step before live Codex, one real task before multiple steps/models. No additional framework or speculative crate. All original release conditions remain.

**Evidence/rollback:** preserve baseline archive manifest, byte comparison, docs inventory and observed fresh checks in `.audit/handover-refresh/`. Historical receipts are not attributed to the new source fingerprint; if current CI unavailable/incomplete, leave it blocked. Restore original docs from preserved bytes if needed; no DB rollback implied. No independent authorized approval or remote CI claimed.
