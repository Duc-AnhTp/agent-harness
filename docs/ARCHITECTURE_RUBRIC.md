# Architecture rubric v1 — bắt buộc đối với refactor và phát triển

Phạm vi: **architecture foundation** của năm crate. Nguồn machine-readable: [`configs/architecture_rubric.json`](../configs/architecture_rubric.json). Quy chuẩn hành vi: [ENGINEERING_PRINCIPLES.md](ENGINEERING_PRINCIPLES.md). Đây là bộ tiêu chuẩn review, không phải chứng nhận tự động. Không thay thế rubric 13 tiêu chí, hard caps và gate production đã có trong audit loop.

## Chấm điểm có thể tái lập

11 nguyên tắc có trọng số ngang nhau. Mỗi nguyên tắc có ba chỉ báo với trọng số 4, 3, 3 (tổng 10). Mỗi chỉ báo có điều kiện `pass`, `partial`, `fail` cụ thể và danh sách gate liên quan trong JSON. Reviewer phải đối chiếu actual diff, source và test. `pass = 100%` trọng số, `partial = 50%` (chỉ legacy debt xác định: ID, owner và exit criteria; không dùng để hợp thức hóa debt mới), `fail = 0`, `unverified = chưa đủ evidence`. Mỗi nguyên tắc `S = sum(weight * factor)`. Điểm tổng = trung bình 11 S. Thiếu bằng chứng thì tính khoảng: unknown đóng góp [0, weight]; **không xuất điểm tổng chính thức** cho tới khi đủ cả 33 chỉ báo. Đây là khoảng khả năng của điểm, không phải confidence interval thống kê. Chỉ báo được reviewer đánh pass/partial nhưng gate bắt buộc chưa passed sẽ bị chuyển về unverified. Vi phạm xác nhận vẫn là fail dù thiếu compiler.

Ngưỡng đề xuất bắt buộc từ v1: **tổng >=9.0/10, từng nguyên tắc >=8.5/10**, không fail, không hard cap đang hoạt động, không chỉ báo unverified, không nợ mới chưa giải quyết, tất cả gate foundation passed. Điểm không bù cho gate. Đây là ngưỡng kiến trúc riêng, không hạ yêu cầu nghiệm thu production hoặc 13 tiêu chí trước đó. Partial legacy debt phải được reviewer có thẩm quyền chấp nhận phạm vi; không phải quyền tự động miễn trừ. Release còn cần restricted sandbox/live engine, continuation, provider accounting, full native benchmark và các release gates đã đặt ra.

| Hard cap | Trigger được xác nhận | Trần nguyên tắc chịu ảnh hưởng |
|---|---|---:|
| HC-01 | Dependency cycle, forbidden core IO/infra | 4 |
| HC-02 | Unauthorized effect, hidden query mutation, duplicate owner, blind retry | 5 |
| HC-03 | False acceptance/success hoặc thiếu proof | 4 |
| HC-04 | Rewrite migration, weaken gate/assertion, forged evidence | 4 |
| HC-05 | Abstraction/capability mới vô căn cứ | 7 |

Mỗi cap có `trigger_checks` và `principles` chính xác trong JSON; một fail thuộc nhóm áp cap và block toàn bộ. Nhiều cap lấy min. Đây là cảnh báo bảo thủ khi chỉ báo liên quan fail, không suy luận nguyên nhân từ test unavailable. Gate thất bại nhưng chưa xác định nguyên nhân vẫn block. Không tự cập nhật hash rubric/guard để vượt kiểm tra.

## 33 chỉ báo và evidence

| Nguyên tắc | 4 điểm | 3 điểm | 3 điểm |
|---|---|---|---|
| KISS | Phương án đơn giản nhất | Wiring trực tiếp | Bảo toàn correctness |
| YAGNI | Current caller/requirement | Phạm vi dependency | Không scaffolding giả |
| Rule of Three | Căn cứ abstraction | Invariant chung | Regression sau refactor |
| SoC | Layer ownership | Presentation không transition | Transaction owner |
| SRP | Lý do thay đổi | Pure validation | Behavioral tests |
| Cohesion/Coupling | Capability đúng caller | Locality/visibility | Adapter substitutability |
| Composition | Narrow ports | Checker/candidate độc lập | Wiring rõ |
| DIP | Inward direction | OS/vendor semantics | Adapter contract |
| CQS | Read-only DB | Command/query tách | Oracle không mutation |
| Fail Fast | Validate trước effect | Fail closed unknown | Typed error/gates |
| POLA | Ý định/side effect | Compatibility | Completion semantics |

Chỉ báo và scoring anchors đầy đủ nằm trong JSON; bảng này không thay thế JSON. `evidence` gồm path tương đối + SHA-256 của từng tệp; rationale phải ghi function/line, observed behavior và giới hạn. CI receipt v2 phải complete, danh sách gate được yêu cầu khớp kết quả, source inventories trước/sau khớp source hiện tại, exit code và trạng thái khớp, mỗi log có kích thước và SHA-256 hợp lệ. Native gate cần Cargo xác nhận executable trong cùng lần chạy và binary hash không đổi. Controller capability phải có boolean đúng schema; restricted cần hai containment flags, controller conformance cần các named test cases đã review và aggregate test summary nhất quán. Native executable path và SHA phải khớp trước/sau gate. RSS từng trial phải là số nguyên dương hoặc được ghi thiếu (chặn critical gate), không dùng median che mẫu invalid. Receipt cũ chỉ là lịch sử. `benchmark_receipt` trỏ tới báo cáo paired AB/BA; scorer tính lại từ raw samples, kiểm candidate source, harness hash, trial coverage và critical metrics, kể cả RSS. Thiếu hoặc fail benchmark chặn eligibility. `reviewer` là metadata do người review khai báo, **không chứng minh danh tính hoặc tính độc lập**. Script không xác thực chữ ký, không xác minh remote CI, nguồn gốc thực thi binary hay tính hợp lệ thống kê của benchmark chỉ từ một receipt, không tự chấm các thuộc tính ngữ nghĩa và không merge. Hash chỉ ràng buộc bytes trong snapshot; người review phải đối chiếu receipts và log gốc.

## Quy trình trước merge

1. Trước sửa: khóa source fingerprint và baseline đã kiểm chứng; chạy `python scripts/ci.py --output-dir .audit/<slice>/before --with-supply-chain`. Không lấy receipt lịch sử làm kết quả source mới. Mỗi run phải dùng output directory chưa tồn tại; không ghi đè log thất bại. Supply-chain riêng dùng `--supply-chain-only`.
2. Sau sửa: chạy `python scripts/ci.py --output-dir .audit/<slice>/after --with-supply-chain`. Linux chạy `python scripts/ci.py --output-dir .audit/<slice>/native --native-only --with-native-fixtures`. Release chạy thêm `--with-native`. Đo benchmark ghép cặp từ comparator đã pin, không re-sample tới khi xanh; regression tối đa 3% trên mỗi critical metric.
3. Tạo phiếu đánh giá từ đúng source cuối: `python scripts/check_architecture_rubric.py --template > .audit/<slice>/architecture-review.json`. Điền reviewer, scope, `ci_receipts` (path tương đối + SHA-256), `benchmark_receipt` (path tương đối + SHA-256) hoặc null khi chưa đo, 33 trạng thái/evidence/rationale, debt ID/owner/exit criteria nếu partial. Không chỉnh source sau khi chấm; nếu có đổi thì tạo source fingerprint và receipts mới. Tệp review/receipt nằm dưới `.audit` nên không tự làm thay đổi fingerprint.
4. `python scripts/check_architecture_rubric.py --assessment .audit/<slice>/architecture-review.json`. Exit 1 nghĩa blocked hoặc invalid; exit 0 chỉ có nghĩa **eligible_for_external_review_only**. Không tự nâng trạng thái. Chấm lại baseline theo cùng rubric nếu muốn so sánh điểm, không so với điểm SOLID cũ. Reviewer kiểm không regression theo từng nguyên tắc và không thêm debt. 
5. Maintainer yêu cầu PR, independent approval, dismiss stale approvals, required architecture/core 3 OS/supply-chain checks cùng commit, gate native/benchmark theo scope và không bypass. Rubric/gate/CI/AGENTS thay đổi cần review riêng. Không có repo/admin nên chưa cấu hình remote trong gói này. Nếu chưa có remote evidence/approval, không chốt architecture hoặc release.

`check_architecture_rubric.py` và `test_architecture_rubric.py` chạy trong architecture CI không cần Rust; scoring assessment là bước reviewer sau khi đủ receipts, không dùng assessment tự sinh để pass CI. Pin canonical JSON và test negative ngăn drift thông thường, không thay thế protected repository policy. `sqlite_query_contract` chỉ là engine-level SQLite probe; để đạt CQS vẫn phải có Rust regression tests thực.


ADR 047: receipt v2 ghi `running_gate` trước invocation và giữ partial output khi timeout; receipt đang chạy hoặc chưa complete không được chấm. Mọi gate Rust-dependent báo PASS phải có `toolchain_channel`, `rustc` và `cargo` khớp release được pin trong `rust-toolchain.toml`. Version metadata là consistency check, không thay thế provenance của toolchain/build.

ADR 049: Native fixture measurement plan v2 uses explicit cross-report acceptance/accounting and migration-source binding; zero exit codes alone cannot verify a sample. Warmup failures block the full measurement and are listed separately. This does not change rubric v1, compiled regression policy or any mandatory gate; the native measurement still has no native comparator. Historical receipts remain scoped to their own source and schema.

ADR 050: `benchmark_oracles` includes the Linux frozen-tree component tests (`scripts/test_native_snapshot.py`) in addition to existing benchmark contract tests. The component suite does not require Rust and is explicitly skipped outside Linux. It is not a substitute for `native_oracle_negative` on a current binary. Existing indicator weights, required gates, caps and acceptance thresholds are unchanged.
