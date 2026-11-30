# Lộ trình triển khai Rust Agent Harness

> **Cập nhật ADR 057 — 30/11/2026.** Critical path superseded in sequencing (not acceptance) by H00–H12 in [PROJECT_HANDOVER](PROJECT_HANDOVER.md): compiler → current V9 native tests → atomic approved single-step → restricted Codex → review/repair/patch → multi-step/model → release. The original milestone definitions below are retained as historical design; no gate or 23 native items changed.

**Checkpoint ADR 056 (candidate):** trusted local single-step approval bound to registered task, current policy, routes and full acceptance contract; append-only schema v9. Approval locks the legacy dispatch path. No plan-aware admission, engine or per-step acceptance yet. Compiler and native integration pending. See [Trusted Single-Step](TRUSTED_SINGLE_STEP.md).

**ADR 055 — Role orchestration first slice:** read-only local planning context, static operator routes and structured plan/handoff proposals. See [workflow](ROLE_ORCHESTRATION.md). No engine dispatch or repair loop added. Baseline Rust/native verification remains P0; follow with trusted routing + one restricted live engine, durable plans/context, independent review/verification, bounded repair/delivery, then Gemini and cost-aware routing.

**Historical checkpoint — Runtime Integration (ADR 053): BLOCKED.** Scoped Linux guardian cancellation fix; actual embedded Builder/Checker/Git/snapshot and guardian/SQLite crash integration at component level. Current Rust/native/live/benchmark and independent review remain blocked. See [report](RUNTIME_INTEGRATION_REPORT.md) and [release runbook](RELEASE_CLOSURE_RUNBOOK.md).

**Checkpoint lịch sử — Architecture Excellence candidate (ADR 043–044):** receipt encode digest/bytes cùng lúc; backup nguồn read-only; CI evidence v2 và benchmark verifier fail-closed. 296 Python/SQLite tests, 23/35 gates pass, 12 unavailable, 0 failed. First incomplete CI retained; full retry receipt source-bound. Rubric 10 pass/6 partial/17 unverified, khoảng 4,1364–9,0455, score null. Rust build, full faults, benchmark, independent review và remote CI chưa đủ. BLOCKED; xem [report](ARCHITECTURE_EXCELLENCE_REPORT.md).

**Architecture-first checkpoint:** ưu tiên khóa [quy chuẩn](ENGINEERING_PRINCIPLES.md) và kiểm chứng [refactor candidate](ARCHITECTURE_REFACTOR_REPORT.md) trước khi mở thêm runtime/live features. Không thay acceptance của 23 work items.

**Checkpoint lịch sử — Independent review repair candidate:** migration 0008, guardian controlled Linux, parser `/proc` dạng bytes, fault plan QA và tối ưu migration-history query đã sửa source. **18 gate đạt / 8 unavailable / 0 failed; 212 Python/SQLite tests đạt; 20/20 historical v7 database copies upgrade + oracle pass.** Không có Rust/Cargo để biên dịch lại, 32 actual native fault cases và benchmark mới chưa chạy. Production và Round 2 vẫn BLOCKED. Các số 199 Rust, 214 Python, 20 fault cases phía dưới là **lịch sử của source v7 trước sửa**, không là nghiệm thu source hiện tại. Xem [báo cáo sửa độc lập](INDEPENDENT_REVIEW_REPAIR_REPORT.md) và [receipt mới](../.audit/independent-review-fix/final-ci/results.json).


## Checkpoint native implementation lịch sử

Đã triển khai lát controlled fixture xuyên suốt ownership → journal → process → snapshot → checker → accounting → independent oracle. Native capability production vẫn khóa. [Báo cáo thực thi](NATIVE_E2E_IMPLEMENTATION_REPORT.md) và [23 work items](../planning/native_e2e_work_items.json) ghi rõ phạm vi local cùng điều kiện còn thiếu; acceptance gốc không bị hạ.

Các gate tiếp theo bắt buộc: host cho phép restricted namespaces và AF_UNIX, live Codex auth/egress/capture, continuation thật có transfer accounting, Windows/macOS native backend và receipt ba OS trên cùng commit, native/live comparator và allocator profile, rồi review phát hành. Chưa mở Round 2 hoặc release.

## Lịch sử kế hoạch trước implementation


**M1 native executable plan (G0):** [Thiết kế/PR/test/rollback chi tiết](NATIVE_E2E_IMPLEMENTATION_PLAN.md) và [23 tasks có phụ thuộc, write scope và acceptance](../planning/native_e2e_work_items.json). Hiện mới có hardening CI/tooling local; native execution, reconciliation và real checker chưa triển khai. Không dùng kết quả build/source cũ để nghiệm thu addendum mới.

**Historical compiled checkpoint — Round 1 / Phase 4:** các cổng local Rust/SQLite/architecture đã được thực thi trên source lịch sử; hiện tại compiler vẫn là blocker. Xem [review lịch sử](ROUND1_COMPILED_REVIEW.md) và [audit state](../.audit/REFACTOR_LOOP_STATE.md) cho receipt và benchmark của đúng source. Vòng tổng thể vẫn chờ native supervisor, real checker, claimed-unknown reconciliation, terminal usage/continuation authority, live-engine conformance và remote CI ba OS.

AccountingStore và bounded DB admission đã tạo ranh giới cho phần native tiếp theo. Native dispatch tiếp tục bị từ chối cho đến khi permit/isolation/process teardown có bằng chứng. Không chuyển sang vòng 2 hoặc tự cấp chứng nhận production chỉ vì các gate local đạt.

Ngày lập: **28/11/2026, Asia/Bangkok**. Lộ trình được điều khiển bằng tiêu chí nghiệm thu, không cam kết số tuần khi chưa có dữ liệu về nhân lực, môi trường và độ ổn định của coding engine.

## 1. Điểm xuất phát và các mốc sản phẩm

**Bản lịch sử S1 Foundation Hardening**, phát triển từ scaffold S0. Năm crate được giữ lại nhưng nền tảng đã có Task/WorkflowRun/StepExecution/Attempt riêng, stored-policy authorization, canonical acceptance contract, VerifiedEvidence, transactional SQLite StateStore, durable reservations và async execution contracts. Fixture engines/checkers vẫn synthetic; chưa có live CLI adapter, process supervisor, sandbox hoặc UI vận hành. Database file/reopen và negative tests đạt không tự chứng minh engine/process recovery hoặc production readiness.

Các mốc dự kiến:

- **S1:** nền tảng được harden trước live execution; mức hoàn tất F-001–F-013 phải theo [IMPLEMENTATION_STATUS](../IMPLEMENTATION_STATUS.md), không theo checkbox đơn lẻ.
- **M1:** MVP thực thi tuần tự, một engine thật, nối state store S1 với supervisor/workspace và kiểm chứng tối thiểu.
- **M2–M4:** beta cho ba engine, TUI, verification độc lập, nhiều repository và tích hợp.
- **M5:** ứng viên production cho phạm vi đã kiểm chứng và policy đã cấu hình.
- **M6:** plugin và remote execution; không phải điều kiện để bản local đạt production.

Mỗi milestone phải bàn giao code, contract/config version, test, evidence và ghi chú giới hạn. Không đổi một tính năng chưa triển khai thành “hoàn thành” bằng cách cung cấp mock hoặc tài liệu.

### S1 đã giải quyết gì, còn giới hạn nào?

| Nhóm | Nền tảng S1 | Gate kế tiếp |
|---|---|---|
| F-001, F-003, F-004 | Aggregate/scope riêng, contract có expected result/checker/coverage, verified ingest và decision bất biến | Snapshot Git và trusted verifier thật trên repository |
| F-002 | Client không gửi effective policy; Authorizer đọc trusted registry, store revalidate grant | Authentication của daemon và enforcement toàn process tree |
| F-005–F-006 | SQLite file thật; state/event/evidence/decision/budget giao dịch; schema regression guards | Kill/restart daemon/process, migrations/backup/restore theo release |
| F-007–F-009 | Cause/certainty riêng; async event/deadline/cancel contracts; budget reservation trước dispatch | OS termination evidence; live usage và account baseline; reconciliation |
| F-010 | Symphony và các nguồn chính được pin, license/source mapping/build-vs-reuse rõ | Probe CLI cài thật, benchmark mô hình phù hợp với task |
| F-011 | Conformance fixtures offline cho Codex/Claude/agy, gồm denial/timeout/resume/quota | Live CLI/version/OS conformance; fixture pass chưa bật engine |
| F-012 | Manifest guards đầy đủ scope và negative tests; workflow CI ba OS được cấu hình | CI remote phải có run URL/result thật trước khi gọi cross-platform verified |
| F-013 | Apache-2.0, dependency governance, nguồn/version/tool pin và notices theo metadata | Advisory scan và package/release notices được kiểm cho từng artifact |

Các số lượng test và command đã thực thi nằm ở status/validation để tránh ba tài liệu cùng duy trì số liệu khác nhau.

## 2. Critical path và dependency

Đường chính: **S0 → S1 + M0 → M1 → M2/M3 → M4 → M5**. M0 live probing có thể tiến hành song song S1 nhưng M1 chỉ mở khi cả foundation và engine/backend probe phù hợp đã đạt. M2 và phần xây verification provider của M3 có thể triển khai song song sau khi lifecycle của M1 ổn định. Parallel execution của M3 phải chờ ownership, cancellation và recovery đã được kiểm chứng.

TUI và Dashboard không được sở hữu workflow state riêng. Public API phải gọi cùng application service. External writes chỉ được bật sau khi có policy enforcement, operation journal và reconciliation. M6 phụ thuộc contract worker/protocol ổn định cùng các gate bảo mật M5.

## 3. M0 — Khảo sát thực nghiệm và chốt contract

**Đầu vào:** S1 và protocol fixtures, máy có CLI được đăng nhập, các repository mẫu. Đã có source research/offline conformance; phần live probe vẫn cần môi trường thật.

**Công việc:** probe phiên bản/capability của Codex, Claude Code và `agy`; ghi fixture output, denial, error, timeout, resume, cancel và quota. Kiểm tra riêng Windows, Linux, macOS, bao gồm đường dẫn có khoảng trắng và Unicode. Phân loại phần không hỗ trợ thay vì giả lập thành công. Chốt phạm vi local/remote repository, Git worktree và profile dự án khoa học.

**Bàn giao:** capability matrix có provenance; parser fixtures đã che secrets; ADR engine transport; interface nhỏ cho engine, execution, persistence và verification; threat model cho user-direct và restricted execution.

**Gate:** mỗi capability được gắn `verified`, `unsupported` hoặc `unknown` cùng phiên bản/môi trường. Không dùng exit code đơn lẻ để kết luận task đạt. Có quyết định rõ việc resume dùng session cũ khi nào và khi nào phải tạo session mới. Không gán cố định engine/model cho Planner, Builder hay Evaluator.

## 4. M1 — MVP bền vững, tuần tự, một engine

**Phụ thuộc:** M0 xác minh được một engine và môi trường thực thi.

**Module:** daemon `harnessd` với command/event boundary nội bộ, SQLite store S1, process supervisor, workspace manager, policy enforcement, journal/recovery, runner tuần tự, basic verification và CLI vận hành. Không viết lại nền persistence chỉ để đổi framework.

**Bàn giao:** một task đi từ contract tới worktree, chạy engine, freeze candidate, build/test và quyết định nghiệm thu. Nối transaction/reservation S1 với usage thật; chốt account baseline, giới hạn attempt/run và xử lý unknown trước lần dispatch đầu. Supervisor thu stdout/stderr có giới hạn, xử lý cancel/timeout và phát hiện process còn sống. Profile user-direct phải ghi rõ mức isolation thực tế.

**Gate:** chạy task thực tế, restart giữa các điểm đã định và tiếp tục đúng trạng thái. Không hoàn thành nếu test bắt buộc thiếu, skip hoặc thuộc candidate khác. Migration thử trên database phiên bản trước; backup/restore có evidence. Nếu sandbox yêu cầu không sẵn sàng, task bị chặn hoặc dùng profile khác được cho phép rõ ràng. MVP chưa tự push/merge/deploy.

## 5. M2 — Ba engine, routing và TUI

**Phụ thuộc:** M1 và fixture giao thức của M0.

**Module:** adapters Codex/Claude/agy, engine registry, capability routing, mở rộng ledger S1 theo account/engine, session registry, handoff và TUI client. Reservation bền vững không được hoãn đến M2.

**Bàn giao:** người dùng gán engine theo role hoặc chọn policy tự động; routing lọc capability, quyền, trạng thái tài khoản và quota trước khi tối ưu chi phí. Usage thiếu phải là unknown. Failover tạo attempt mới, giữ lịch sử, kiểm tra workspace và external outcome trước khi chạy tiếp. TUI xem task, log, evidence, pause/cancel và approval.

**Gate:** ba adapter vượt cùng contract suite và test riêng của vendor. Có thử quota exhaustion, parser drift, engine treo và không tiến triển. Không failover mù khi thao tác trước có outcome unknown. Handoff có contract/candidate references; không giả định session vendor chuyển được giữa engine. Tắt TUI không làm mất task.

Profile dùng CLI đã đăng nhập và profile dùng API key chính thức phải qua cùng credential-scope contract ở những engine hỗ trợ. Việc xây một API-native coding runtime mới có thể hoãn; cấu hình API key chính thức cho CLI không bị gộp thành việc hoãn đó.

## 6. M3 — Verification độc lập và nhiều repository

**Phụ thuộc:** M1; parallel routing cần phần tương ứng của M2.

**Module:** verification providers, evidence store, evaluator runner, repository graph, scheduler, resource leases và integration workspace.

**Bàn giao:** build/lint/unit/integration; browser/API/database; review kiến trúc, bảo mật và hiệu năng theo profile. Builder không sửa contract đã khóa hoặc tự ghi verdict tin cậy. Các agent triển khai task khác nhau trên worktree riêng; candidate tích hợp được dựng từ manifest repository chính xác và kiểm thử lại.

Profile khoa học phải ghi dataset/version, seed, toolchain, baseline, metric và tolerance có căn cứ. Test chạy được không tự chứng minh mô hình đúng khoa học. Có kiểm tra leakage, tái lập kết quả và đối sánh benchmark/solver khi áp dụng.

**Gate:** phát hiện evidence cũ, test bị bỏ qua, test harness bị sửa và conflict giữa task. Lock tài nguyên ngăn đụng port/database/fixture. Không suy ra toàn dự án đạt chỉ vì từng branch đạt. Evaluator tạo nhận xét có nguồn; checker quyết định gate theo contract, không lấy điểm trung bình bù lỗi bắt buộc.

## 7. M4 — Web, REST/MCP và GitHub intake

**Phụ thuộc:** application/protocol ổn định từ M1–M3.

**Module:** mở rộng API của daemon dự kiến hình thành ở M1, event subscription, Dashboard, MCP server, GitHub source connector, project registry và memory service. Các interface này chưa vận hành trong S1.

**Bàn giao:** REST/OpenAPI, event có sequence để reconnect; TUI/Web/MCP dùng chung command handler. Nhập Issue/PR/Projects và Markdown thành yêu cầu có provenance; chống trùng webhook. Project memory phân biệt fact, decision, hypothesis và evidence. Bắt đầu bằng tìm kiếm văn bản; semantic indexing chỉ thêm sau phép đo nhu cầu.

**Gate:** authentication/authorization áp dụng đồng nhất; retry command không tạo task trùng. Browser reconnect phục hồi trạng thái; client chậm không làm tràn bộ nhớ daemon. Source ngoài không thể tự nâng quyền policy. Chức năng GitHub giai đoạn này tập trung intake/read; external writes thuộc M5.

## 8. M5 — Tự động hóa tác động ngoài và production hardening

**Phụ thuộc:** verification M3, policy/recovery M1 và integration M4.

**Module:** operation broker cho commit/push/PR/merge/deploy, scoped approval, reconciliation, release pipeline, observability và packaging đa nền tảng.

**Bàn giao:** mỗi operation có target, candidate/commit, policy version, authorization, durable identity và kết quả đối chiếu. Approval gắn đúng nội dung; thay candidate phải đánh giá lại. Policy có thể tự cho phép phạm vi cụ thể, đồng thời yêu cầu người dùng cho thao tác ngoài phạm vi hoặc phá hủy. Credential của broker không được cấp rộng cho Builder.

**Gate:** crash sau remote success nhưng trước local acknowledgement không gây thao tác lặp mù. Merge/deploy chỉ dùng candidate đã kiểm chứng và trạng thái remote còn phù hợp. Có rollback/runbook theo loại deploy, migration test, redaction, retention, backup restore, CI ba OS và artifact provenance. Kết luận production chỉ áp dụng cho các profile/engine/platform đã vượt gate, không cho mọi tổ hợp giả định.

Release observer sở hữu health/regression checks sau deploy và tạo follow-up WorkItem hoặc yêu cầu rollback theo policy. Gate phải kiểm cả đường phát hiện lỗi sau deploy. Git hooks/filters/helpers và deployment scripts không được thực thi bằng delivery credentials chỉ vì broker gọi thao tác trên candidate.

## 9. M6 — Plugin và remote workers

**Phụ thuộc:** M5 và nhu cầu thực tế vượt local daemon.

Ưu tiên plugin ngoài process với protocol version/capability, deadline và quyền rõ ràng. Worker có identity, lease/heartbeat, fencing token, artifact upload và cancellation acknowledgement. Controller giữ quyền nghiệm thu; worker không tự sửa trusted state. Thiết kế transport để local và remote dùng cùng execution contract.

**Gate:** network partition, worker chết, kết quả đến muộn, event trùng và controller restart không tạo hai owner hợp lệ. Không nhận artifact của lease cũ. Có resource quota, credential scope và upgrade compatibility. Đánh giá Temporal hoặc backend persistence khác qua ADR/benchmark trước khi thay kiến trúc local.

## 10. Backlog P0 ưu tiên

| Issue | Kết quả cần bàn giao | Phụ thuộc / gate |
|---|---|---|
| H-001 | Live probe ba CLI và version/OS fixtures | Offline suite đã có ở S1; live capability cần evidence |
| H-002 | Mở rộng aggregate/contract/candidate theo workflow thật | Nền S1 đã có; giữ negative invariants khi mở rộng |
| H-003 | Nối SQLite S1 với daemon; migration/backup/restore | Transaction/reopen đã kiểm ở S1; process recovery vẫn cần gate |
| H-004 | Supervisor và process lifecycle ba OS | H-001; kill/timeout không bỏ sót trong profile hỗ trợ |
| H-005 | Worktree ownership và candidate manifest | H-002; snapshot tái lập |
| H-006 | Nối stored-policy authorization S1 với execution enforcement | H-004; deny/sandbox yêu cầu phải chặn process thật |
| H-007 | Một adapter thật + runner tuần tự | H-003–006; task thực tế |
| H-008 | Nối VerifiedEvidence S1 với checker và artifact thật | H-005/007; stale/missing/skip không accepted; infrastructure lỗi không repair mù |
| H-009 | Recovery và outcome reconciliation | H-003/007; crash injection |
| H-010a | Account baseline/live usage và nối reservation trước dispatch M1 | Nền durable reservation đã có S1; phải hoàn tất cùng H-007 |
| H-010b | Session registry/handoff/account routing đa engine | H-007/009; không reset usage hoặc đổi scope session |
| H-011 | Chạy remote CI ba OS, live protocol/fault fixtures | Guard/workflow đã có S1; cần run result cho môi trường thật |
| H-012 | Benchmark baseline và báo cáo giới hạn | H-007–011; dữ liệu lặp có kiểm soát |

Các hạng mục không thể tiếp tục vì môi trường thiếu được ghi `blocked` kèm bằng chứng; không đánh dấu pass bằng mock.

## 11. NFR, fault injection và benchmark

Các con số sau là **mục tiêu thiết kế chưa đo**: p95 command điều khiển local dưới 250 ms khi không chờ engine/I/O dài; reconnect UI dưới 5 giây trên fixture chuẩn; phục hồi inventory sau restart dưới 30 giây với database benchmark đã công bố. Giới hạn log, queue, artifact và số worker phải cấu hình được. Không đặt cam kết thời gian hoàn tất task LLM trước benchmark.

Fault suite bắt buộc: crash trước/sau transaction, spawn và freeze; ACK mất; hai controller tranh owner; child process còn chạy; quota cạn; output malformed; disk full; evidence cũ; contract đổi; secret trong log; test bị skip; merge base đổi; worker trả kết quả sau cancel. Mỗi case cần expected state, bằng chứng và cách phục hồi.

Benchmark so sánh **A: single agent**, **B: cùng engine + deterministic gates**, **C: multi-agent**, rồi bật recovery/parallel riêng để đo tác động. Dùng cùng repository đầu, task, acceptance, môi trường và budget; ghi model/version, reasoning effort, cache/session mode. Chạy lặp với context mới; báo phân bố theo task, cả thất bại, token, thời gian, can thiệp và chi phí trên task được nghiệm thu.

False-completion có mẫu số là số lần hệ thống tuyên bố hoàn thành, được kiểm tra bởi oracle độc lập. Báo Wilson interval, gồm upper bound 95%; không biến “quan sát 0 lỗi” thành xác suất lỗi bằng 0. Kết quả lặp trên cùng task có tương quan nên cần phân tầng/cluster theo task. Không công bố thắng lợi hoặc chi phí tiết kiệm trước khi có dữ liệu.

## 12. Traceability tới yêu cầu người dùng

| Yêu cầu | Milestone chịu trách nhiệm |
|---|---|
| SDLC xuyên suốt | M1 workflow; M3 nghiệm thu; M5 release |
| Ba OS | M0 probe; M1 supervisor; M5 packaging/CI |
| TUI, Web, REST/MCP | M2 TUI; M4 các interface còn lại |
| Tự động đến deploy theo policy | M1 enforcement; M5 broker |
| Routing, phản biện, song song, failover | M2 và M3 |
| Prompt, Markdown, GitHub, discovery, resume | M1/M2 resume; M4 intake |
| Nhiều repo và nhiều loại dự án | M0 profile; M3 integration/scientific |
| Gate nghiêm ngặt có evidence | S1 typed gate/transaction; M1 checker thật; M3 profiles đầy đủ |
| Memory/context/session | M2 handoff; M4 memory/indexing |
| Quyền, sandbox, credentials | S1 authorization; M0 threat model/probe; M1/M5 enforcement |
| CLI login/API key, model, quota, chi phí | S1 reservation; M0 capability; M1 live accounting; M2 routing; API-native engine tùy nhu cầu |
| MVP mở rộng tới production | S0 → S1 → M1–M5; M6 là mở rộng có điều kiện |

Điều kiện chốt mỗi mốc là evidence có thể kiểm tra và giới hạn được ghi rõ. Tính năng mới chỉ được mở khi không làm suy yếu các invariant đã đạt ở milestone trước.
