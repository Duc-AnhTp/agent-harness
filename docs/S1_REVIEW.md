# Review độc lập sau sửa — S1 Foundation Hardening

> Lịch sử S1 v0.2.0. Không phải kết quả kiểm chứng candidate S1.1.

Ngày: **28/11/2026**, Asia/Bangkok. Phạm vi: mã nguồn trong gói S1, schema, fixtures, workflow và bằng chứng local. Đây là review kỹ thuật có phạm vi, không phải chứng nhận production/security.

## 1. Kết luận

**Giữ Rust Workspace và modular monolith; S1 đủ cơ sở để bắt đầu M1 theo lát dọc có kiểm soát.** Những lỗ hổng nền tảng được chỉ ra ở S0 đã được sửa trong mã chạy được: identity/lifecycle, policy source, contract, evidence ingestion, transactional persistence, relational integrity, failure certainty và budget qua restart.

Không đánh đồng mọi dấu tick F-001–F-013 với bằng chứng production. F-011 đã có suite và đạt ở mức offline; F-012 đã có local gates và cấu hình matrix nhưng chưa có remote CI Windows/macOS. Runtime engine, sandbox, daemon recovery, repo snapshot/checker thật và external delivery vẫn chưa hiện thực.

Bốn file đầu vào AGENTS.md, CLAUDE.md, IMPLEMENTATION_STATUS.md và README.md được đối chiếu byte-for-byte và trùng bản S0. Lượt này vì vậy là một lần **thực hiện hardening rồi review lại**, không phải xác nhận một implementation mới chỉ từ checklist.

## 2. Ma trận F-001–F-013

| ID | Kết quả hiện thực S1 | Bằng chứng và giới hạn |
|---|---|---|
| F-001 | Task, WorkflowRun, StepExecution, Attempt tách identity/lifecycle; task definition theo revision; ExecutionScope đầy đủ | Domain tests; SQL records theo scope. Daemon hydration/replay scheduling đầy đủ còn M1 |
| F-002 | Client DTO không có policy/principal/role/accepted; Authorizer đọc trusted policy; private grant gắn scope/engine/budget; transaction kiểm policy lại | Authorization tests, stale-policy grant rejection, negative DTO tests. Chưa có HTTP/MCP auth hoặc policy theo mọi role/action |
| F-003 | Criterion có description, checker id/version/digest, expected result, coverage; contract canonical hash | Constructor/negative tests, strict v2 parser, stored contract revalidation. Expected vocabulary cố ý nhỏ |
| F-004 | RawEvidence → TrustedInvocation/ArtifactReceipt → VerifiedEvidence; scope, invocation, checker, artifact được kiểm | Forged/stale/wrong-scope cases; store tính lại SHA-256 bytes. Observations của demo vẫn synthetic |
| F-005 | Narrow transactional commands; state/event/artifact/invocation/evidence/decision/budget được commit nhất quán | Transaction fault injection, concurrent claim, reopen và subprocess crash cases |
| F-006 | Schema S1 dùng thật bởi Rust; composite FKs, JSON/digest constraints, lifecycle/immutability/fencing guards | Sáu regression cũ đều bị chặn; SQL suite có thêm history/policy/REPLACE guards |
| F-007 | Cause tách certainty; unknown/partial phải reconcile; missing/skipped/checker error không trigger product repair | Domain, persistence và independent-review regression tests; không có automatic retry loop |
| F-008 | Boxed Send futures, EngineProbe/Runner/Session, event stream, deadline/cancellation, bounded fixture runner | Async conformance tests. Chưa có process-tree supervisor hoặc OS cancellation |
| F-009 | Reservation trước execution intent; held/unknown giữ budget, actual settlement không xóa lịch sử | Reopen, crash-after-intent, overrun và repair-history tests. Native usage baseline chưa nối durable ledger |
| F-010 | Symphony source mapping, build-vs-reuse; pin 7 repo/24 source files, license, digest và phạm vi review | references/upstream-lock.json; tất cả built=false, không claim đã build upstream |
| F-011 | Ba decoder và offline conformance suite: protocol, denial, timeout/cancel, resume scope, quota/error, usage | 23 tests đạt. Live CLI conformance chưa đạt; fixtures live_capture=false |
| F-012 | Architecture guard mọi dependency scope + negative fixtures; cùng CI runner local/native matrix; Rust tests/clippy | Local Linux đạt. Workflow chưa chạy remote; Windows/macOS chưa xác nhận |
| F-013 | Apache-2.0, NOTICE, exact internal versions/Cargo.lock, cargo-deny, dependency inventory và governance | cargo-deny 0.22.1 đạt advisories/bans/licenses/sources. Binary SBOM/notices/provenance là release gate về sau |

## 3. Tại sao kiến trúc mới vững hơn

### 3.1 Task không còn gánh execution lifecycle

Task là định nghĩa công việc theo revision; WorkflowRun là một lần thực hiện. StepExecution giữ một bước của workflow, Attempt là một lần gọi engine cụ thể. Candidate và decision thuộc scope của lần thực hiện đó. Một retry dùng attempt identity mới; một task version cũ không thể bị thay contract chỉ bằng save lại cùng ID.

S1 có một bước implementation/verification trong demo. Khi builder thành công mà QA từ chối sản phẩm, builder Attempt vẫn Succeeded; Step chỉ trở lại Retryable qua rejected decision phù hợp. Điều này tránh viết lại lịch sử để làm state hiện tại thuận mắt.

### 3.2 Authority được giải quyết trước dispatch

Client có thể yêu cầu task/engine; authority đến từ policy repository và authenticated context do composition root cung cấp. AuthorizedAttempt không có public constructor hoặc Deserialize. Transaction kiểm lại policy digest/revision, owner, engine và budget, rồi mới ghi intent/reservation.

Một policy thay đổi giữa authorize và begin_attempt làm grant cũ bị từ chối. Một attempt đã dùng không thể được tiêu lại. Đây là bảo vệ application boundary và concurrency; không phải bảo đảm chống code tùy ý đã chạy trong control plane hoặc owner có quyền sửa database.

### 3.3 Contract mô tả điều phải kiểm

S0 chỉ ghép criterion với verifier. S1 còn cố định checker version/digest, expected result và coverage obligations. Coverage ở đây là tên nghĩa vụ như `unit:workspace`, không tự khẳng định line coverage hoặc test discovery. Checker profile thật phải định nghĩa và thực hiện nghĩa vụ đó.

Parser dùng schema v2 và canonical encoding có version. Criterion và coverage được sắp theo thứ tự xác định trước tính hash. Stored contract được đọc lại qua constructor/domain validation và so với canonical bytes. Không nhận một digest đúng hình thức làm bằng chứng nội dung contract đúng.

V1 experimental contract thiếu thông tin không được tự nâng cấp thành hợp đồng có quyền nghiệm thu. Người dùng cần bổ sung checker, expected result và coverage; không đoán các trường đó từ prose.

### 3.4 Engine completion không cấp acceptance

Engine decoder tạo normalized execution events/outcome. Nó không tạo VerifiedEvidence hoặc acceptance decision. Collector đối chiếu claim với recorded invocation, frozen candidate, checker và artifact receipt. Trước commit, store tính lại hash artifact, kiểm lại canonical contract và ingest scope.

Quyết định trong VerificationCommit trước khi store commit là **dự kiến**. CLI chỉ công bố accepted sau khi transaction thành công. Domain type barrier không chứng minh checker thật đã chạy; runtime trusted collector và isolation là M1 gate còn lại.

### 3.5 Persistence là command transaction, không phải generic overwrite

Các port chính là create_run, begin_attempt, freeze_candidate, commit_verification và record_failure. Không còn save toàn bộ Task theo revision rồi có thể vô tình thay contract/lịch sử.

SQLite write dùng BEGIN IMMEDIATE, CAS revision/fence và transaction ngắn. Foreign keys và recursive triggers được bật ở từng connection. Artifacts nằm trong SQLite ở S1 để tránh giả vờ có atomic transaction giữa database và filesystem object store.

Operation/outbox/approval tables có integrity constraints nhưng chưa có dispatcher. Không suy ra exactly-once effects, merge hoặc deploy an toàn từ việc các bảng đó tồn tại.

### 3.6 Budget không tự được trả lại khi trạng thái chưa rõ

Budget charged của một run là tổng actual đã settled cộng với `max(reserved, observed)` cho held/unknown attempts. Usage hoặc monetary cost chưa có không được đổi thành zero. Reservation và attempt identity giữ qua restart; attempt mới phải còn budget và trạng thái cho phép.

Nếu engine báo actual cao hơn reservation, store ghi số đã quan sát và chặn lần tiếp theo khi vượt giới hạn. Đây là accounting bảo thủ, chưa phải khả năng ngắt engine ngay thời điểm chạm hard quota. Live streaming usage/baseline/settlement phải được tích hợp vào M1 supervisor.

## 4. Những lỗi được tìm và sửa trong chính lượt review này

| Phát hiện | Hậu quả trước sửa | Cách sửa |
|---|---|---|
| Failure cause dùng Debug casing khác SQL vocabulary | record_failure rollback, mất failure journal | Stable lowercase encoding + regression |
| Freeze chỉ đối chiếu contract digest | Candidate id/version sai vẫn có thể vào awaiting verification rồi kẹt | So full frozen contract identity trước mutation |
| Mọi rejected gate đều đi tới repair | Thiếu/skipped/checker error kích hoạt agent sửa code mù | Gate recovery phân biệt deterministic product mismatch với incomplete verification |
| Domain step terminal và SQL repair chưa thống nhất | QA rejection không có guarded lifecycle chung | request_repair gắn đúng applied decision, run, current attempt/candidate |
| Generic Product failure sau freeze đi tới retryable khi chưa có decision | SQL chặn và rollback failure transaction | Generic verification failure → Blocked; actual product rejection phải qua evidence gate |
| Journal ghi suggested Repair nhưng state thực tế Blocked | Audit/dispatcher về sau có thể hiểu ngược hành vi | Ghi effective recovery; test kiểm event payload |
| Policy head có thể quay về revision cũ bằng low-level writer | Grant/policy history không đơn điệu | Guard head revision/latest, immutable scope và không delete reset |
| INSERT OR REPLACE có thể né delete-trigger khi recursive triggers tắt | Lịch sử immutable có thể bị thay | Bật recursive_triggers mỗi connection; replacement regression |
| Drop session thành công gửi cancel vào caller signal | Task khác có thể nhận cancel sai | Chỉ cancel unfinished session |
| Bỏ next_event future có thể làm mất terminal acknowledgement | Không finish/reconcile được session | Giữ receiver/join state qua await; cancellation-safety test |
| Chỉ đọc dependencies bỏ sót target/dev/build/alias/legacy spellings | Architectural rule có đường đi vòng | Kiểm mọi manifest scope, workspace inheritance và negative fixtures |
| Internal path dependencies chưa có version | cargo-deny wildcard gate thất bại | Pin `=0.2.0` cùng workspace; giữ gate, không thêm ignore |

Không còn finding P0 chưa sửa trong phạm vi source paths và local tests đã review. Điều đó không chứng minh không có lỗi ngoài phạm vi hoặc production runtime đã an toàn.

## 5. Bằng chứng kiểm chứng

Bản bàn giao ghi lệnh và kết quả thực ở [validation/results.json](../validation/s1-baseline/results.json). Số liệu chốt sau full validation:

| Nhóm | Kết quả |
|---|---:|
| Domain invariants | 23 tests |
| Authorization | 7 tests |
| Engine offline conformance | 23 tests |
| SQLite Rust integration | 13 tests |
| Abrupt subprocess crash | 2 parent tests |
| Independent review regression | 1 test |
| CLI/DTO integration | 4 tests |
| Compile-fail doctest | 1 test |
| **Tổng Rust test đã đạt** | **74** |
| SQLite schema Python | 25 tests |
| Architecture fixture Python | 22 tests |

Một subprocess helper test mang `ignored` trong top-level listing nhưng được hai parent crash tests gọi riêng bằng `--exact --ignored`; không phải test khả năng sản phẩm bị bỏ qua.

Format, Clippy warnings-as-errors, dependency graph/config/link checks, contract validator, notices consistency và cargo-deny đều nằm trong validation. Đây là kết quả Linux; workflow Windows/macOS chưa có remote run. Không có live LLM task, OS sandbox test, performance benchmark hoặc browser/API/database application acceptance.

Read-only executable probe trong môi trường review thấy Codex `0.172.0-alpha.2`; chỉ chạy `--version` và `exec --help`. Không tìm thấy Claude/agy trong PATH. Không truy cập credential hay chứng nhận login/quota từ probe này.

### Crash evidence chứng minh gì

Trước commit: subprocess ghi transaction rồi gọi process::exit mà không chạy destructors; khi mở lại, state/attempt/reservation/event chưa commit đều không xuất hiện.

Sau dispatch intent commit: run còn Running, reservation held 500, observed NULL, journal còn nguyên. Store từ chối attempt mới dù grant hợp lệ. Test này chứng minh không reset state/budget hoặc dispatch lại mù; chưa có daemon tự tìm process cũ, kill/quarantine hoặc đối soát provider.

## 6. Kết quả khảo sát nguồn mở

**Symphony được bổ sung làm tham chiếu chính cho outer harness.** SPEC Draft v1 mô tả scheduler/runner, tracker intake, per-issue workspace, bounded concurrency, retry và reconciliation. SPEC cũng nói restart dựa tracker/filesystem, không phục hồi toàn bộ in-memory scheduler state. Vì Harness yêu cầu evidence, acceptance decision và budget có lịch sử bền vững, không bỏ SQLite chỉ để giống Symphony.

Pin Symphony: `be10a1b79df723d6d7612b5651c8522704dafb2e`. Mapping cụ thể xem [RESEARCH](RESEARCH.md) và [reference lock](../references/upstream-lock.json).

| Nguồn | Tiếp thu | Quyết định S1 |
|---|---|---|
| Symphony | Outer orchestration, runner/workspace separation, reconciliation | Tự xây Rust control plane; không embed Elixir implementation |
| Codex | Rust separation, official CLI/App Server boundary | Adapter qua protocol; không phụ thuộc internal crates |
| Goose | Provider capability/session boundary | Reference; không kéo runtime alpha vào foundation |
| OpenHands SDK | Core/workspace/transport ownership | Reference local/remote separation; chưa embed Python stack |
| ACP | Session, negotiation, cancellation protocol | Candidate transport về sau; không thay Harness acceptance/policy |
| LangGraph | Checkpoint/retry/unknown acknowledgement semantics | Minimal state+journal implementation trong Rust; không đưa graph framework vào core |

Đã pin 7 repositories, 24 files; đây là source research với digests và license, không phải upstream build attestation. Không có code upstream được vendored vào scaffold.

## 7. Review SOLID và phạm vi mở rộng

Năm crate vẫn phù hợp. Domain không có IO/runtime/serde dependencies. Application sở hữu ports và không import Tokio/rusqlite/vendor JSON. Adapters triển khai boundaries; protocol không serialize thẳng aggregate; CLI là composition root cho demo.

Điểm mạnh của cấu trúc mới là thay đổi engine không chạm gate, thay persistence không đổi domain, và thêm UI không cần tạo orchestrator thứ hai. ISP được thể hiện qua probe, runner, session, policy repository, state commands; không có trait engine khổng lồ chứa mọi feature.

Không nên tách microservices hoặc thêm plugin ABI ở thời điểm này. Cũng chưa cần semantic vector search, dynamic workflow DSL hoặc multi-agent voting mặc định. Các abstraction đó chỉ có giá trị khi một lát chạy thật đã chứng minh yêu cầu và chi phí.

Rủi ro kỹ thuật cần quản lý: domain transitions và SQL projections đang có validation ở hai lớp. Mỗi transition mới phải có integration case để hai lớp không drift; lỗi generic verification Product trong lượt này là minh chứng cụ thể. Architecture script kiểm manifest graph, không chứng minh semantic purity của mọi `std` call hoặc thay thế review source.

## 8. Các gate còn mở trước M1 có thể vận hành

1. **Process supervisor:** launch argv an toàn, đọc stdout/stderr đồng thời, bounded buffers, deadline, cancel/termination acknowledgement, tree cleanup trên OS hỗ trợ.
2. **Execution authority:** principal thật tại daemon boundary; policy theo role/action/engine/project; capability/isolation measurement có provenance/expiry, không nhận assertion từ client.
3. **Workspace/candidate thật:** owned worktree, immutable source snapshot/manifest, dirty/untracked files, dependency/environment/fixture identity; chống stale process tiếp tục ghi.
4. **Trusted verification:** pinned checker execution và artifact collector thật; independent evaluator có session/authority riêng; product assertions được kiểm theo contract.
5. **Live engine:** một engine trước, actual fixtures/version/auth/resume/quota; ba runtime adapter chỉ bật khi đạt conformance của chính chúng.
6. **Live accounting:** persisted session baseline, event deduplication, cumulative counters và settlement atomic; unknown cost vẫn unknown.
7. **Recovery:** durable operation identity/receipt cho lost acknowledgement, inspect processes/workspace, reconciliation/quarantine; không replay side effects chỉ vì có checkpoint.
8. **Remote CI:** chạy workflow trên repository/commit cụ thể, có URL/check conclusions; native Windows/macOS và toolchain C thực tế phải đạt.
9. **Production effects:** Git/deploy broker, scoped approval, protected config/hooks/credentials, integration queue, expected head, release evidence và reconciliation. Chưa mở ở S1.

## 9. Lộ trình được khuyến nghị sau review

**M1-A:** supervisor và một engine adapter; probe/capability/live fixtures; giữ concurrency 1.

**M1-B:** workspace snapshot + trusted build/test verifier; nối domain/application/store thành RunExecutor có deadline/cancel; một task thật từ input đến persisted acceptance.

**M1-C:** durable native-session accounting, budget enforcement, typed lost-ACK recovery và crash/restart loop. Chạy negative end-to-end cho quota, stream bị cắt, engine chết, candidate stale và missing checker.

**M1-D:** native CI Windows/Linux/macOS, packaging và workload smoke tests; công bố rõ từng OS/engine/profile được hỗ trợ. Chỉ sau đó mới mở TUI, nhiều engine routing, parallel integration và remote execution theo roadmap.

Không đặt thời gian hoàn tất theo tuần khi chưa có throughput của team và live task baseline. Gate của milestone là evidence có thể kiểm tra; số crate hoặc số tính năng khai báo không thay thế bằng chứng đó.

## Nguồn chính

- [Symphony SPEC tại commit pin](https://raw.githubusercontent.com/openai/symphony/be10a1b79df723d6d7612b5651c8522704dafb2e/SPEC.md)
- [Symphony license](https://github.com/openai/symphony/blob/be10a1b79df723d6d7612b5651c8522704dafb2e/LICENSE)
- [SQLite foreign keys](https://www.sqlite.org/foreignkeys.html)
- [SQLite transactions](https://sqlite.org/lang_transaction.html)
- [Tokio spawn_blocking cancellation semantics](https://docs.rs/tokio/latest/tokio/task/fn.spawn_blocking.html)
- [LangGraph fault tolerance](https://docs.langchain.com/oss/javascript/langgraph/fault-tolerance)
- [cargo-deny checks](https://embarkstudios.github.io/cargo-deny/checks/index.html)
- [Apache License 2.0](https://www.apache.org/licenses/LICENSE-2.0)
- Các nguồn engine và fixture provenance: [ENGINE_CONFORMANCE](ENGINE_CONFORMANCE.md).
