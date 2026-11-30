# Architecture Excellence — vòng tiếp tục (Rust Agent Harness v0.2.1)

**Quyết định: BLOCKED.** Sửa nguồn và kiểm chứng component/architecture trên baseline mới nhất. Không phải release hay independent authorized acceptance. Không thêm capability live, crate, dependency, migration hoặc thay ngưỡng rubric.

## 1. Baseline và phương pháp

- Input: `rust-agent-harness-architecture-excellence-candidate.zip`, SHA-256 `7dbcd28c5a0477e027c399bbad921e69fddeba4c19e7a8d53121571ddc8dbda8`, đủ 8732/8732 bản ghi hash đã xác minh.
- Source trước: `ddc376ac6780cdb66abdef8af5c1a28ae90ef2f3b57350353ba8bb23e856198b`. Source sau: `9ed45920904c50e11a03f7bb22e65b5ad7fc5c140b15fc9770116881b23cf5f7`.
- Baseline rerun: 296 Python/SQLite tests, 23/35 gates passed, 12 unavailable, 0 failed; log `.audit/architecture-continuation/baseline/results.json`.
- Rust/Cargo không có, máy chủ phân phối toolchain không phân giải được tại môi trường này. Không dùng executable cũ. Không có remote Git commit/branch protection/independent authorized reviewer được xác minh.
- Đọc source fixture CLI/controller, domain identifier, adapter policy, supervisor/transport contract, CI runner, capability checker, rubric và raw benchmark verifier. Đây là lượt review tập trung, không tuyên bố audit exhaustive mọi module.

## 2. Findings và sửa đổi thực tế

| ID | Priority / nguyên tắc | Root cause và bản sửa | Evidence / điều kiện đóng |
|---|---|---|---|
| AC-01 | P1 / Fail Fast, POLA | `scripts/benchmark_compare_cli.py::summarize`: RSS âm/invalid trong một trial có thể bị median che. Kiểm từng observation; RSS phải nguyên dương hoặc explicit missing; missing vẫn block critical gate. | Baseline synthetic probe passed sai; regression với 7 invalid values và missing resources. Không đo benchmark compiled mới. |
| AC-02 | P1 / Fail Fast, POLA | `scripts/check_native_capability.py::capability_available`: truthiness biến chuỗi `false` thành available. Kiểm schema 1, kiểu bool chính xác và hai containment flags khi restricted available. | Mocked subprocess probe cũ exit 0; tests mới fail closed. Không chứng minh sandbox thực. |
| AC-03 | P1 / evidence integrity | `scripts/check_native_capability.py::controller_cases_passed`: cargo exit 0 có thể nghĩa 0 test. Yêu cầu 5 named case đã review, danh sách không trùng và aggregate summary nhất quán; explicit pretty output. | Baseline zero-test mocked probe exit 0; full/incomplete/zero/duplicate cases regression. Socket thật và output Rust thực chưa chạy. |
| AC-04 | P1 / POLA | `scripts/ci.py::matches_native_binary`: trước đây chỉ so hash mà không so exact resolved path. Kiểm path + bytes trước/sau native gate, fail closed khi đọc lỗi. | Baseline same-byte wrong-path mocked probe vẫn gọi gate; tests mới reject trước invoke và reject executable bị sửa sau run. Không phải cryptographic runtime attestation. |
| AC-05 | P2 / KISS, SRP, SoC, Rule of Three, Fail Fast | `crates/harness-adapters/src/native_fixture.rs::policy/run_command`: hai composition roots từng tự dựng scope/contract/IDs/budgets. Một concrete recipe dùng chung cho hai caller, không trait mới. CLI validate typed command trước fixture IO; daemon validate trước job admission, vẫn tự giữ principal và ACK. | Hai Rust regression tests thêm; source-only review. Identity suffix, title, engine, policy defaults, budgets giữ nguyên. Chưa đóng AD-03 vì thiếu compiler. |
| AC-06 | P1 / POLA, Fail Fast | `apps/harness-cli/src/native_controller.rs::client/reply_exit_code`: authenticated response không đồng nghĩa command thành công; trước đây trả 0 vô điều kiện. Kiểm response schema/request identity/ACK fields. | Hai Rust tests mới; chưa compile. Exit 0 = successful query hoặc durable ACK, 2 = rejected/unknown/invalid response contract; transport/JSON parse lỗi 3. Không coi ACK là acceptance, không blind retry. |

ADR 045–046 ghi thay đổi có chủ đích. JSON response fields hiện hữu không đổi; exit-code compatibility thay đổi và phải review trước release. Rule of Three cho phép dùng chung recipe vì shared contract/budget/scope invariant, không phải generic engine factory. Không mint execution authority từ recipe. `native_fixture` vẫn là controlled fixture, không phải security boundary.

## 3. Bảo toàn kiến trúc

- 5 crate và dependency graph giữ nguyên; không thêm module, trait, dependency, wrapper framework hoặc schema.
- 18 protected files (Cargo manifests/lock/toolchain, tám migrations, rubric, native plan) byte-identical. 69/69 source comparisons xác nhận core/domain/application/protocol/persistence trong phạm vi liệt kê giữ nguyên. 8506 historical audit regular files giữ nguyên, loop state chỉ append. Chi tiết `source-preservation.json`.
- Không sửa authority transitions, accounting SQL, sandbox/profile, migrations hoặc acceptance decision. Chưa có bằng chứng equivalence runtime; không suy ra từ byte comparison của phần không sửa.

## 4. Kiểm chứng

| Gate | Baseline | Final |
|---|---:|---:|
| Full requested gates | 23/35 | 23/35 |
| Unavailable | 12 | 12 |
| Failed available | 0 | 0 |
| Python/SQLite unittest total | 296 | 303 |
| CI evidence suite | 9 | 15 |
| Benchmark oracle suite | 15 | 16 |
| Guardian component | 6 | 6 |
| Rust tests mới | 0 | 4 (chưa chạy) |

`python scripts/ci.py --output-dir .audit/architecture-continuation/final-ci-retry --with-supply-chain --with-native-fixtures` (exit 1 vì unavailable). Final receipt complete, source before/after khớp. Lần `final-ci` đầu bị hết thời gian thực thi khi tới guardian, receipt incomplete giữ nguyên. Guardian retry standalone 6/6 và trong full retry 6/6. Nguyên nhân gián đoạn lặp lại chưa xác định; không xóa/đổi kết quả lần đầu, không cộng test chạy lại. 4 probe baseline là controlled/mocked inputs, không phải live exploits. Các test tổng 303 chỉ đếm unittest output của final run.

Unavailable: build, format, clippy, tests, contract, engines, third_party_notices, supply_chain, native_fixture_capability, native_oracle_negative, native_fault_matrix, native_controller_conformance. Restricted/live release gates chưa yêu cầu trong foundation run. Không có benchmark mới; historical compiled regression <=3% vẫn không được xác nhận đạt.

## 5. Architecture rubric v1

- Giữ 33 chỉ báo và 5 hard caps; 10 pass, 6 partial, 17 unverified, không tăng điểm. Khoảng khả dĩ `4.1364–9.0455/10`, score null. Không phải confidence interval thống kê.
- Không có hard cap được xác nhận đang hoạt động trong phạm vi review; không suy ra hết vi phạm. Scorer exit 1; blockers: `compiled_benchmark_not_passed`, `unverified_indicators`, `mandatory_gates_not_passed`, `score_threshold_not_met`.
- AD-03 giảm duplication và pre-effect validation, còn partial; AD-01/04 vẫn partial, AD-02/05/06 giữ mở. Không đánh dấu đóng khoản nợ từ việc thêm source chưa compile. Ngưỡng từng nguyên tắc >=8.5 và tổng >=9.0 giữ nguyên; KISS/YAGNI/SRP upper bound 8.0 vẫn chặn.
- Review là AI author static cross-review + deterministic verification, không giả danh independent authorized reviewer. Hash/shape checks không chứng minh provenance bên ngoài.

## 6. Next checkpoint / rollback

1. Khôi phục pinned Rust 1.100.0 trên host có Cargo; build/fmt/clippy/tests trên đúng source SHA. Chạy bốn Rust test mới và toàn bộ regression cũ. Sửa compile errors trước khi thêm Rust refactor khác.
2. Linux: chạy đủ 32 fault cases, native oracle, controller conformance (5 required named tests). Điều tra guardian intermittent timeout nếu tái diễn; ghi log đầy đủ, không rerun đến khi xanh rồi bỏ failed run.
3. Paired AB/BA benchmark có comparator đúng provenance, RSS từng trial và mọi critical metric <=3%; profiling trước tối ưu. Không lấy synthetic làm live benchmark.
4. Tiếp tục AD-01–06 theo caller và behavior đã kiểm chứng, không mở tính năng để sử dụng code thừa. Independent review/ruleset sau khi có repository thật.

Nếu refactor không đạt integration, revert code slice bằng patch hoặc input archive; giữ toàn bộ audit history, không rewrite migrations. No Round 2, no production acceptance.
