# Chiến lược kiểm chứng

> **Cập nhật ADR 057 — 30/11/2026.** Current `verify_native_run.py` requires schema V9 by default; historical V8 is explicit API-only replay. It rejects approved-plan tasks until a new independently reviewed plan-aware evidence contract exists. Never bypass this check to make dispatch pass. ADR 056 SQL tests and 20 fixture migrations are not 32 current Rust fault cases. See [handover test matrix](ARCHITECTURE_HANDOVER.md#53-minimum-acceptance-matrix-for-the-new-slice).

## Native implementation hiện hành

Controlled fixture dùng Builder process và checker process khác nhau; trusted Git collector freeze manifest/bytes, QA có VerificationOwner và durable claim riêng. Checker output chỉ là input chưa tin cậy: collector đối chiếu candidate/contract/checker/coverage/actual hash/receipt trước khi commit. Exit 0 hoặc accepted=true do Builder tự in không tạo evidence.

`scripts/verify_native_run.py` đọc DB read-only, recompute contract/candidate/artifact/receipt/effect hashes, kiểm scope/ownership/claims/terminal/decision/usage và đọc candidate bytes. Script không import mã application hoặc tin summary của CLI. Corruption suite sửa fixture DB và bytes để kiểm oracle từ chối false acceptance. Phạm vi hiện tại là contract fixture một file cố định; chưa phải bộ kiểm chứng repository tùy ý, live model hoặc strong sandbox. Xem [báo cáo hiện hành](NATIVE_E2E_IMPLEMENTATION_REPORT.md).

**ADR 051:** Oracle tái dựng trạng thái native tại từng observation event và đối chiếu projection cuối, kể cả khi run chưa hoàn thành. Migration digest luôn đối chiếu source (mặc định repository chứa oracle). `--output` chỉ tạo receipt mới ngoài candidate, không ghi đè database, sidecar hoặc receipt cũ. Đây là kiểm chứng fixture, không chứng minh OS execution lịch sử hay recovery tổng quát.

## Lịch sử foundation và thiết kế bổ sung


**Round 1 continuation:** migration 0004 binds observations and finalization to the durable verification claim. Immediate QA reserve+claim is atomic; queued QA can reserve, later claim, or abandon before claim under current owner authority. Losing a claim response never authorizes automatic redispatch. SQL tests passed; actual checker execution and Rust integration remain unverified.

**S1.1 addendum:** mỗi candidate có nhiều `verification_runs` (tối đa 3), mỗi QA có verifier execution identity và reservation riêng. `verification_observations` giữ lịch sử inconclusive; `acceptance_decisions` chỉ chứa kết quả đủ điều kiện final, không mix observations từ QA khác. Candidate và builder attempt provenance không thay đổi khi recheck. Rust code và SQL test được tách mức bằng chứng; checker thật, worker/environment attestation và process supervision chưa có. Xem [S1.1 review](S1_1_REVIEW.md).


## 1. Các tầng và oracle

| Tầng | Oracle | Điều cần phát hiện |
|---|---|---|
| Domain | Invariant xác định | Sai contract/candidate/attempt/verifier, thiếu hoặc skipped check |
| Adapter conformance | Giao thức fixture và process giả | JSONL phân mảnh, invalid UTF-8, result không ở dòng cuối, permission denied, cumulative usage |
| Persistence | Transaction/restart + recovery model | Lost ACK, stale writer, double-dispatch, budget reset |
| OS runtime | Probe thực trên Windows/Linux/macOS | Paths/Unicode, process tree, escaped child, cancellation, isolation downgrade |
| Task E2E | App/API/DB behavior trên candidate thật | Test đúng app/version, persistence, permission và regression |
| Product quality | Trusted checker + independent evaluator | Functional/nonfunctional requirements riêng dự án |
| Science | Dataset/baseline/physical reference | Sai số, leakage, đơn vị, assumptions và reproducibility |

Acceptance dùng AND giữa gate bắt buộc. Rubric mềm có thể có score nhưng không bù lỗi security/phân quyền hoặc tiêu chí chức năng bắt buộc. Evaluator khác model không mặc nhiên độc lập về dữ liệu hoặc authority; phải tách session, quyền và checker provenance.

## 2. Evidence production cần gì

Mỗi record có project/run/task/attempt, candidate manifest digest, contract digest, criterion/checker identity+version, invocation ID, môi trường, thời điểm, raw-result artifact digest và parser version. Collector kiểm bytes, paths, size/quota và nguồn tạo. File report nằm trong workspace chưa được tin chỉ vì tên giống JUnit.

Expected test discovery/coverage thuộc contract. Exit 0 với zero tests, `--grep` sai, skipped hoặc DB unreachable phải failed/blocked. Với evidence yêu cầu trace của test pass, cấu hình retention phù hợp; mặc định [Playwright trace ở retry](https://playwright.dev/docs/best-practices) không thay thế yêu cầu này. UI screenshot bổ sung bằng chứng, không chứng minh database persistence.

Không dùng report do Builder tùy ý viết làm checker. Checkers có revision đã duyệt, code/config review, chạy trong boundary phù hợp và được trusted collector xác nhận output. Có threat test việc candidate sửa test runner, package script hoặc hooks để chạm control-plane state.

## 3. Fault injection bắt buộc trước production

| Fault | Expected outcome |
|---|---|
| Intent transaction thất bại | Không spawn engine/effect |
| Process chết sau spawn trước ACK | OutcomeUnknown; xác minh process/worktree trước retry |
| Candidate thay đổi sau QA | Evidence bị vô hiệu, chạy lại gate |
| Test bị skip/filter/không discover | Không accepted |
| Artifact hash hoặc checker identity sai | Quarantine/reject evidence |
| Hai coordinator/worker tranh quyền | Chỉ lease/revision hợp lệ được ghi state |
| Worker cũ tiếp tục ghi sau timeout | Quarantine workspace, không tái dùng để failover |
| Remote effect thành công nhưng mất ACK | Query/reconcile; không blind repeat |
| Disk full trong journal/artifact commit | Dừng dispatch; state không tự nhảy accepted |
| Quota hết hoặc provider không tiến triển | Bounded retry/failover giữ budget và policy |
| Engine âm thầm fallback unsandboxed | Từ chối profile yêu cầu isolation |
| Git hook/filter của candidate chạy trong broker | Chặn; không đọc delivery credentials hoặc sửa trusted state |
| API/Web client reconnect/duplicate command | Không tạo task/approval trùng; replay event có cursor |
| Merge base/head thay đổi | Kiểm precondition và QA lại candidate tích hợp |
| Cleanup thay đổi source sau accept | Acceptance cũ không được dùng cho source mới |

S1 đã thực hiện Rust transaction tests, concurrent claims, stale/forged evidence, policy TOCTOU và hai subprocess crash cases: thoát không chạy destructors trước commit; thoát sau dispatch intent commit trước execution ACK. Các test này kiểm rollback/durability và giữ budget, chưa kiểm kill cây coding-engine process, power loss hoặc recovery loop của daemon. Các gate OS/runtime còn lại thuộc M1/M5. Không dùng số lượng test làm bằng chứng bao phủ toàn bộ recovery.

## 4. Verification profiles

Web dùng browser/API/DB thật trong fixture được kiểm soát. Backend kiểm API contract, storage và authorization. CLI kiểm exit/status/stdin/stdout và filesystem effects. Mobile route tới emulator/device worker phù hợp; iOS build không được hứa trên Linux. ML pin dataset, split, seed, library/GPU/runtime, kiểm leakage và so baseline; không chỉ kiểm notebook execute được. Nghiên cứu mô phỏng cần units, numerical tolerance, convergence/sensitivity và đối sánh dữ liệu/solver tham chiếu có căn cứ chuyên ngành.

Profile declares capabilities (browser, database, GPU, macOS, simulator), resources, command argv, timeouts, expected reports và acceptance mapping. Một task nhỏ không phải chạy mọi profile; planner đề xuất impacted checks, controller thực thi policy tối thiểu và contract.

## 5. CI/CD của Harness

Workflow PR CI khai báo Windows/Linux/macOS và gọi cùng `scripts/ci.py`: fmt, clippy warnings-as-errors, Rust tests, architecture negative fixtures, SQLite schema regressions, contract và notices. Job supply-chain chạy cargo-deny 0.22.1 với advisories/licenses/bans/sources. Đã chạy local Linux; remote CI ba OS chưa được quan sát. SBOM theo artifact, secrets scanning, release provenance, signed artifacts, upgrade/migration và live-engine smoke tests còn là gate phát hành. Live tests tiêu thụ quota phải có budget/profiles riêng, không dùng credentials trong pull request không tin cậy.

Public-source research được pin snapshot khi reuse code; license check không thay security audit. CI workflow đã được nối vào cùng lệnh validation local nhưng chưa có remote CI run cho gói này. Kết quả và giới hạn nằm ở [IMPLEMENTATION_STATUS](../IMPLEMENTATION_STATUS.md), [S1_REVIEW](S1_REVIEW.md) và `validation/results.json`.

## 6. Benchmark và tiêu chí sản phẩm

Đo success đã kiểm, false completion, regression, thời gian, cost per accepted task, token/time budget, can thiệp người dùng và recovery correctness. Dùng baseline single-engine cùng task/repo/budget; tách tác động engine/model khỏi orchestration. Công bố failures và unknown cost. Xem [ROADMAP](ROADMAP.md) về repeat trials và confidence interval.

Không đồng nhất ba kết luận: scaffold test pass, task thực tế được nghiệm thu, và nền tảng production-ready. Mỗi kết luận cần evidence riêng.

