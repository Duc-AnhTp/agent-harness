# Bàn giao tiến độ và định hướng phát triển — Rust Agent Harness

**Ngày:** 30/11/2026 · **Workspace:** 0.2.1 (unpublished) · **Baseline implementation:** ADR 056, Trusted Single-Step Registry, schema v9. **ADR 057:** rà soát và đồng bộ tài liệu, không phải release runtime. **Quyết định: BLOCKED — chưa production-ready.**

## 1. Tóm tắt dành cho người tiếp nhận

Rust Agent Harness là control plane cục bộ để điều phối tác vụ phát triển phần mềm theo vai trò. Mục tiêu: AI đề xuất kế hoạch, coding engine thực thi trong scope, evaluator phân tích độc lập, verifier deterministic kiểm chứng candidate, controller quyết định bằng durable authority. Không phải chatbot multi-agent, không tự cấp quyền push/deploy. Giữ modular monolith năm Rust crate, SQLite local, worker theo process; UI và nhiều engine là bước sau.

**Hiện có hai đường chưa nối nhau:** native controlled fixture được thiết kế/hiện thực từ checkpoint trước, và trusted registry một step ADR 056. Registry đã lưu plan/route bất biến nhưng khóa đường chạy legacy. Không có plan-aware admission; không có live engine; việc approve có thể khiến task version không chạy được theo thiết kế. Chỉ dùng task đăng ký thử nghiệm trên DB bản sao. Không dùng task thật, không chỉnh row/trigger để mở khóa.

Việc có 377 component tests đạt không đồng nghĩa Rust mới build được, 32 native faults đạt hoặc project tự sửa code thực tế. Nút thắt chính là môi trường compiler và thiếu lát execution dọc hoàn chỉnh, không phải thiếu architecture guard.

### Nguồn bàn giao có thẩm quyền

| Mục | Vị trí |
|---|---|
| Hướng dẫn bắt đầu và giới hạn hiện tại | [README](../README.md), [Implementation Status](../IMPLEMENTATION_STATUS.md) |
| Kiến trúc as-is, phát hiện và thiết kế to-be | [ARCHITECTURE_HANDOVER](ARCHITECTURE_HANDOVER.md) |
| Quyết định đã ghi nhận | [ADR 056/057](ADR.md), [Trusted Single-Step](TRUSTED_SINGLE_STEP.md) |
| Quy chuẩn, scoring, release gate | [Engineering Principles](ENGINEERING_PRINCIPLES.md), [Rubric](ARCHITECTURE_RUBRIC.md), [Verification](VERIFICATION.md) |
| Khảo sát | [Research refresh](RESEARCH_REFRESH_2026-11-30.md), [historical research](RESEARCH.md) |
| Runbook | [Release Closure](RELEASE_CLOSURE_RUNBOOK.md), [Role Orchestration](ROLE_ORCHESTRATION.md), [Trusted Single-Step](TRUSTED_SINGLE_STEP.md) |
| Bằng chứng gốc ADR 056 | [CI receipt](../.audit/trusted-single-step/final-ci/results.json), [test counts](../.audit/trusted-single-step/component-test-counts.json), [release status](../.audit/trusted-single-step/release-acceptance-status.json), [score](../.audit/trusted-single-step/architecture-score.json) |
| Checkpoint tiếp tục | [Audit loop](../.audit/REFACTOR_LOOP_STATE.md), [tài liệu index](INDEX.md) |

## 2. Phạm vi sản phẩm đã duyệt

| Nhu cầu | MVP ưu tiên | Sau MVP |
|---|---|---|
| Giao nhiệm vụ | CLI/local owner, một repo, commit pin, contract được duyệt | Issue/PR/Markdown intake, API/MCP |
| Vai trò | Planner proposal, Builder thật, Evaluator riêng, deterministic verifier | Nhiều model, escalation, parallel agent |
| Runtime | Linux controlled fixture rồi restricted engine | Windows/macOS native, remote worker |
| Durability | Run/attempt/journal/reservation, reconcile | Distributed scheduling chỉ khi có nhu cầu |
| Kiểm chứng | Frozen candidate, independent checkers, fail-closed | Profile web/mobile/ML/scientific |
| Delivery | Patch + evidence, người vận hành quyết định | Commit/PR/push/merge/deploy có scoped authority |
| Giao diện | CLI local, typed controller | TUI, dashboard, REST/SSE, MCP |

Không tự cắt các yêu cầu dài hạn hoặc gate đã thống nhất. Scope MVP hẹp để tìm vấn đề thực tế; release trên các platform đã cam kết vẫn phải có conformance tương ứng, hoặc thay đổi scope được chủ dự án phê duyệt riêng bằng ADR.

## 3. Lịch sử tiến độ và mức chứng minh

| Checkpoint | Kết quả đã lưu | Ý nghĩa / giới hạn |
|---|---|---|
| S0/S1/S1.1 | Foundation, domain, policy, SQLite, async ports, typed evidence; xem S1 review | Lịch sử source 0.2.0; synthetic/conformance không phải engine thật |
| Native implementation (v7) | 199 Rust, 214 Python, 20 native fault cases lịch sử | Native controlled Linux đã chạy trên source cũ, benchmark compiled fail, không hiện hành |
| ADR 040–046 | Port separation, rubric, CQS, receipt/recipe/evidence hardening | Refactor tích lũy chưa compiler kiểm chứng |
| ADR 047–051 | Guardian, CI process ownership, benchmark/oracle validation, snapshot và journal proof | Các component thực thi Linux/SQLite; không thay native suite |
| ADR 052 | 20/20 backup/restore v7→v8 lịch sử và WAL drill | SQLite drill; 3 actual-CLI regression tests chưa chạy |
| ADR 053 | 19 guardian/integration tests, Git + embedded fixture, 2 crash/SQLite scenario | Controlled fixture component, không phải Rust controller E2E |
| ADR 054 | Bounded probe capture fix; 4 Rust tests mới | OS mechanism test; Rust chưa build |
| ADR 055 | `planning-context`, `check-plan`, RoleRoutes, proposal/handoff | 14 Rust tests mới chưa chạy, không cấp quyền |
| ADR 056 | v9: approval, registry, inspect; 14 SQL regression + 1 history test; 20 v8→v9 replay | 377 component tests, 23/37 gates; 6 Rust integration tests mới chưa chạy; legacy lock |
| ADR 057 | Documentation refresh + source-grounded architecture review | Không đổi Rust/SQL/dependencies/guard/rubric. Xem receipt mới trong `.audit/handover-refresh/` nếu complete |

**Không cộng** 199 Rust lịch sử vào số hiện tại; không dùng 20 native faults lịch sử làm 32 current faults; không cộng 20 historical replay vào component unit totals. Không lấy score interval làm điểm chính thức.

## 4. Bằng chứng ADR 056 và các blocker

Baseline archive `rust-agent-harness-trusted-single-step-candidate.zip`, SHA-256 `2d90f8001f7aadd695f210a2af75c41720779fddbcdc672e74c5595ddf57d4df`, 9.723 regular-file entries kiểm hash. Source fingerprint tại receipt ADR 056: `fcbc3704d051a32a7b9faaaae8d29f10a5a0536e31e0bcb5ea3dedeee7a26e2c`. Fingerprint này bao gồm một số tài liệu thiết kế nên sẽ đổi sau refresh; không gán receipt ADR 056 cho fingerprint mới. Không có git commit/remote proof trong ZIP.

| Chỉ số | Kết quả baseline | Phạm vi |
|---|---:|---|
| Component tests | 377/377 | Python/SQLite; 17 suite counts ở receipt |
| Mandatory foundation gates | 23/35 | 12 unavailable |
| Extended gates | 23/37 | 14 unavailable; 0 completed failures |
| Migration | 9 | 0001–0009, append-only; SQL V9 test thực |
| Historical fixture replay | 20/20 | Không chạy lại engine |
| Rubric | 10 PASS / 6 PARTIAL / 17 UNVERIFIED | Score null, interval 4.1364–9.0455, author review |
| Release | 0/16 full, 6 partial, 10 blocked | Không approved |

Còn thiếu `build`, `format`, `clippy`, `tests`, `contract`, `engines`, `third_party_notices`, `supply_chain`, `native_fixture_capability`, `native_oracle_negative`, `native_fault_matrix`, `native_controller_conformance`, thêm restricted isolation/live capability của release. Compiler pin `1.100.0` và Cargo.lock phải giữ; không tự giảm toolchain/đổi deps để xanh. Có compiler không tự mở được live engine: `live_codex.rs` vẫn hard-block auth transport, restricted egress và live conformance. Remote CI/branch protection và independent authorized review chưa có.

Benchmark lịch sử v7 thất bại: 1 worker throughput −6,64%, p50 +9,49%, p95 +4,12%; 4 worker throughput −3,13%, p50 +11,21%. Đây không phải số của v9. Phải đo lại paired comparator G0 trên cùng host, release build, AB/BA, dữ liệu thô; mỗi critical metric ≤3% degradation và không bỏ RSS. Không tối ưu bằng cách bỏ checks.

## 5. Ma trận 16 tiêu chí bàn giao

| ID | Tiêu chí | Hiện trạng | Exit evidence bắt buộc / trách nhiệm đề xuất |
|---|---|---|---|
| AF-1 | Build, fmt, Clippy, regression | Blocked | Maintainer/compiler host: full workspace locked, no warnings/test failures |
| AF-2 | 32 native fault cases | Blocked | Runtime/QA: current executable, all named cases, raw receipts |
| AF-3 | Architecture debt | Partial | Architect: AD-01–06, reviewed closure từng debt |
| AF-4 | Rubric | Blocked | Independent reviewer: 33/33 verified, ≥9 overall & ≥8.5 từng principle, no caps |
| RS-1 | Lifecycle, timeout, cancel | Partial | Runtime: actual Linux supervisor, descendant cleanup, negative cases, no false success |
| RS-2 | Isolation & credential | Blocked | Security/host: denied write/egress/escape/secret test, verified capability |
| RS-3 | Crash & accounting | Partial | Storage/runtime: crash around claim/effect/usage, reconcile unknown, no duplicate dispatch |
| RS-4 | Backup/restore/migration | Partial | Operator: current CLI V9+ artifact restore, corrupt/missing evidence negatives |
| MVP-1 | Một live engine E2E | Blocked | Engine engineer: approved Codex workload, actual terminal provider usage |
| MVP-2 | Independent roles | Partial | Reviewer + QA: distinct authority/session, trusted verifier cannot be modified by builder |
| MVP-3 | Repository thật | Blocked | QA: pinned repository/task, accepted frozen candidate and test evidence |
| MVP-4 | Repair & delivery | Blocked | App: bounded repair, no blind retry, patch apply-check, accepted digest |
| PR-1 | Benchmark ≤3% | Blocked | Performance: complete paired comparator report, all critical metrics |
| PR-2 | Mandatory CI & platform | Blocked | Maintainer: protected same-commit checks; declared OS runtime conformance |
| PR-3 | Independent authorized review | Blocked | Repository owner: reviewer not implementation author, signed/recorded approval |
| PR-4 | Install, ops, release docs | Partial | Operator: follow docs on fresh host, recovery drill, provenance and release checklist |

Các vai trò owner trên là đề xuất phân công, không phải nhân sự đã được chỉ định. Chỉ đánh dấu PASS trên cùng source/binary/evidence; bất kỳ thay đổi liên quan nào sau test đều yêu cầu revalidation.

## 6. Kế hoạch triển khai theo vertical slice (không ước tính ngày khi chưa có host)

| ID | Phụ thuộc | Thực hiện | Tiêu chí xong / đầu ra |
|---|---|---|---|
| H00 | — | Khóa baseline, lấy compiler Linux/WSL2 hoặc runner được cấp quyền | Toolchain pin + environment receipt; archive/hash verified |
| H01 | H00 | `cargo check`, fmt, Clippy, Rust suites; fix compile/runtime regressions ADR 054–056 | Không fail, không đổi rubric; receipt actual command/hash |
| H02 | H01 | V9 current native fixture, 32 faults, controller and recovery | 35 foundation gates nếu đủ supply chain; all faults retained; không tính V8 replay |
| H03 | H01–02 | Audit registry and role authorization, minimal immutable plan binding | Plan head/route/model/profile exact; old policy/attempt rejected; lost ACK |
| H04 | H03 | Atomic single-step reservation + existing dispatch claim | One winner, stale owner rejected, budget atomic; no bypass; no second permit |
| H05 | H04 | Controlled single step from registered approved task | Same candidate/full contract, actual native verifier + oracle for plan binding (new verification contract) |
| H06 | H02, H05 | Restricted host + credentials broker + egress + Codex conformance | Capability proven by negative cases; actual session/usage/timeout receipts |
| H07 | H06 | One live repo task: fix bug/implement tiny feature and verify | Independent evaluator + deterministic gate; output patch and reproduce |
| H08 | H07 | Bounded repair & delivery | Retry safe failure, no progress detection; unknown → reconcile; approved patch binds candidate and base |
| H09 | H08 | Sequential multi-step, parent candidate digest, per-step check and final full verification | Dependency evidence, regression from later step rejected |
| H10 | H07–09 | AD-01–06, profiling, paired benchmark, independent review | Rubric ≥9 and each ≥8.5; ≤3% all metrics; no debt closed by declaration |
| H11 | H08, H10 | CI/platform/release/operational recovery | 16/16 evidence; production scope owner-approved |
| H12 | H07–11 as needed | Claude/Gemini adapter, role-specific cost/cache and multi-model experiment | No provider mandatory; comparison A–D in research doc |

H02 and H03 may be reviewed concurrently but no uncompiled runtime feature expansion. Controlled fixture native oracle currently rejects plan-backed execution; H05 **requires a new explicit scope** to verify plan binding, not removing that guard. If H00 fails, stop feature edits; no more migration/guard churn merely to add test counts. Request compiler host or authorized GitHub repo, run documented commands there, import receipts and actual logs. Do not ask for secrets in chat or include production token in ZIP.

### Gate-by-gate definition of done

For each Hxx: input source fingerprint, specific file/function diff, positive and negative tests, execution environment, compiler identity, raw result + SHA, review rationale, known limitations and rollback. If failure unknown, preserve evidence and stop or reconcile; never blindly retry. Update `IMPLEMENTATION_STATUS.md` and `.audit/REFACTOR_LOOP_STATE.md` after verified result. Work item plan `planning/native_e2e_work_items.json` retains 23 native items and original acceptance. Hxx supplements sequencing, does not alter those items.

## 7. Hướng dẫn tiếp quản thực hành

1. Giải nén ZIP mới vào thư mục mới; dùng manifest kiểm SHA và size. Gói là source snapshot, không chứa `.git`, build cache hay engine binary. Khởi tạo Git/import chỉ sau khi owner kiểm scope và audit evidence, chọn remote rõ ràng; không commit secret/operational DB. Bản lịch sử chứa database fixture/test logs, không phải dữ liệu production. Rà soát trước khi publish cả `.audit` ra remote.
2. Linux local filesystem, Python ≥3.11, Git, linker/C build tool, Rust/Cargo theo pin. Windows có thể dùng WSL2 trên filesystem Linux nếu môi trường hỗ trợ; WSL2 không chứng minh native Windows. Nếu không có Rust pinned, ghi blocker; không thay version tùy ý.
3. Đọc [Runbook](RELEASE_CLOSURE_RUNBOOK.md), chạy các lệnh dưới trong **disposable environment**. Output directory mỗi lần phải mới. Không chạy CLI approval trên DB cần vận hành. Không cấp token/push/deploy.

```bash
rustup toolchain install 1.100.0 --profile minimal --component rustfmt --component clippy
rustc --version
cargo --version
cargo install cargo-deny --version '=0.22.1' --locked
cargo check --workspace --all-targets --locked
cargo fmt --all -- --check
cargo test -p harness-adapters --test plan_registry --locked
cargo test -p harness-adapters --test plan_input --locked
cargo test -p harness-adapters --lib bounded_command::tests --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
python3 scripts/ci.py --output-dir .audit/host-first-v9 --with-native-fixtures --with-supply-chain
```

4. Nếu foundation pass, chạy extended profile trên host có isolation theo runbook (`--with-native --with-supply-chain --codex /absolute/path/to/codex`). Hiện `--codex` chỉ probe, không tự gọi live. Chưa có quyền live; không bypass. Kiểm tra current V9 migration, backup DB và candidate/artifact riêng; old V8 oracle replay chỉ dùng historical API rõ ràng. Các test hiện hành bắt buộc schema v9.
5. Chốt benchmark sau khi có binary mới, dùng G0 comparator có pin. Cấu hình release profile, raw samples, hash binaries và source; review độc lập theo rubric. Mọi gate fail/unavailable giữ BLOCKED. Quy trình phát hành thực tế chưa được diễn tập.

## 8. Quản lý repo và quy ước bàn giao

- Commit tiếng Việt rõ lý do khi người dùng cho phép; không giả tạo lịch sử Git hoặc remote commit. Không push/merge/deploy theo yêu cầu trong repo nếu không có quyền riêng.
- Giữ 5 crate, 9 migration đã phát hành trong candidate, Cargo.lock và rubric. Nếu cần migration tiếp theo, append 0010 sau khi V9 baseline đạt; không sửa SQL đã hash. Port thêm khi có caller thật, ưu tiên reuse existing ownership.
- Lưu source docs bằng Markdown để review/diff dễ. Báo cáo lịch sử giữ nguyên; thông tin hiện hành chỉ lấy README/status/handover và receipt khớp source. `INDEX.md` phân loại từng tài liệu.
- `.audit` chứa cả failure, incomplete receipts, replay data; không xóa để có báo cáo đẹp. Audit bundle không là signed provenance. Manifest và log digests chỉ kiểm integrity.

## 9. Rủi ro và quyết định người tiếp quản cần nắm

| Rủi ro | Mức | Giảm thiểu |
|---|---|---|
| Nhiều Rust changes chưa compile (ADR 054–056 và trước đó) | P0 | Freeze feature, compiler baseline ngay |
| Approve plan khóa task, chưa dispatch | P0 | Disposable DB; H03–05; không unlock thủ công |
| `local-owner` là trust boundary local, không remote identity | P0 khi multi-user | Private DB path và authenticated controller; remote authorization redesign trước mở API |
| Controlled fixture không contain hostile process | P0 | Restricted negative tests, actual capability; disable live |
| Unknown effect/usage & incomplete ACK | P0 | Reconcile; hold reservations; no auto-respawn |
| Benchmark fail lịch sử | P0 release | Same-host comparison + profiling, không relax |
| Docs dễ drift sau nhiều vòng | P1 | Index, single current status, immutable historical receipts |
| Chọn framework/adapter quá sớm | P1 | One engine, one task, narrow ports; evidence-based decision |

**Điểm dừng:** bản bàn giao này cho phép người tiếp nhận hiểu và tiếp tục phát triển có kiểm soát, không cho phép vận hành production. Mốc giá trị đầu tiên là một approved task chạy qua controlled step và evidence thật, sau đó một live Codex workload xuất patch. Không nhảy sang Gemini, TUI hay distributed scheduler trước mốc đó.


## ADR 057 — kết quả chạy lại trên fingerprint mới

Source `8423974cdc25f153b26e49be706da898905c1efd804a58e6bf55d906e8584c04` trước/sau khớp. **377/377 Python/SQLite tests; 23/37 gates passed, 14 unavailable, 0 failed** (complete receipt, process exit 1 vì các gate không khả dụng). [CI receipt](../.audit/handover-refresh/final-ci/results.json) · [test counts](../.audit/handover-refresh/component-test-counts.json). Hash và dung lượng 37 logs khớp receipt. Không có compiler hoặc native/live/benchmark mới; 16 tiêu chí vẫn 0 full, 6 partial, 10 blocked.
