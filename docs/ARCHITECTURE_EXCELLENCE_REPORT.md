# Architecture Excellence — báo cáo thực thi vòng 1 (candidate 0.2.1)

**Quyết định: BLOCKED.** Không chốt architecture foundation hoặc production. Đây là vòng sửa có phạm vi tập trung, không phải kiểm toán toàn bộ mã nguồn bởi reviewer bên ngoài. Không thêm tính năng live/native, crate, dependency hoặc migration. Rust source đã thay đổi nhưng chưa được biên dịch.

## 1. Baseline và phạm vi

- Input: `rust-agent-harness-architecture-strengthening-candidate.zip`; SHA-256 `57d0e7710a581a8cc95f02cbc75232b834a145e7227216c35231e4a984c27de5`; 8618/8618 record đã xác minh.
- Source trước: `5d9910da029ba9b7bf40bf7da2086fc93ac0ba135ccbbfb126af14ca7d220892`. Source sau: `ddc376ac6780cdb66abdef8af5c1a28ae90ef2f3b57350353ba8bb23e856198b`.
- Baseline chạy lại: 23/31 gate pass, 8 unavailable, 0 fail. 278 unittest lịch sử cùng source được xác nhận lại bằng baseline logs. Phiếu rubric trước là lịch sử, không sử dụng làm gate cho candidate mới.
- Input ZIP không có Git remote/history để kiểm chứng commit và branch protection. Environment không có cargo, rustc, rustup, không truy cập được DNS phân phối Rust. Không cài dependency hoặc sử dụng binary lịch sử làm bằng chứng mới.
- Audit tập trung vào native execution/receipt, backup/query boundary, CI, scorer, benchmark, manifest boundaries và migration integrity. Không tuyên bố exhaustive audit của mọi symbol, platform, engine và tổ hợp trạng thái.

## 2. Findings, sửa đổi và exit criteria

| ID / priority | Source hiện tại | Root cause / sửa đổi | Kiểm chứng và giới hạn |
|---|---|---|---|
| AE-01 P1 — KISS, SRP, Composition | `crates/harness-application/src/native_run/stages.rs:61`, `native_run/driver.rs:130` | Hai method serialize riêng; encode trả digest và bytes chung | Guard 41 cases; golden-preimage Rust test thêm nhưng chưa chạy. Internal port signature thay đổi có ADR 043. |
| AE-02 P2 — SoC, SRP | `crates/harness-adapters/src/process_receipt.rs:1–37` | Metadata chung nằm ở checker; chuyển owner, giữ checker re-exports | Hai function body exact; không claim byte equality của executable trước build. |
| AE-03 P1 — CQS, POLA, Fail Fast | `crates/harness-adapters/src/sqlite/native_backup.rs:16–41`, `apps/harness-cli/src/native.rs:224` | Backup writer startup có thể migrate source; explicit read-only snapshot, reuse copy/validate logic | Engine-level SQLite v7 test xác nhận schema và source bytes không đổi; Rust integration test chưa chạy. WAL sidecars không thuộc cam kết immutable directory. |
| AE-04 P1 — Fail Fast, POLA | `scripts/check_architecture_rubric.py:126`, `scripts/ci.py:151` | Log tồn tại chưa chứng minh bytes; receipt v2 lưu hash/size, gate inventory, source inventories | Baseline probe log mutation accepted; regression rejects changed log/inventory. Hash không chứng minh nguồn gốc execution. |
| AE-05 P1 — Fail Fast, POLA | `scripts/ci.py:104–147` | Native runner có thể sử dụng executable cũ khi build thất bại; cùng run Cargo artifact required, hash trước/sau | Unit probes pass; lần chạy cuối build unavailable → 4 native gates unavailable, không chạy stale binary. Chưa có positive Rust native build. |
| AE-06 P1 — Correctness, POLA | `scripts/benchmark_compare_cli.py:175` | Build identity bỏ sót embedded Python asset | Old probe confirmed; new fingerprint test includes guardian.py. |
| AE-07 P1 — Fail Fast, POLA | `scripts/benchmark_compare_cli.py:221` | Missing RSS không chặn pass các metric còn lại | Regression rejects critical pass nếu thiếu RSS. |
| AE-08 P1 — Evidence integrity | `scripts/benchmark_compare_cli.py:238`, `scripts/check_architecture_rubric.py:171` | Benchmark eligibility chưa tái tính raw samples | Validate candidate source/harness, AB/BA, sample coverage, metrics, 3% threshold; missing comparison blocks. Không xác minh external comparator provenance hay statistical non-inferiority. |
| AE-09 P2 — POLA, audit | `scripts/ci.py:97`, `scripts/benchmark_compare_cli.py` | Output có thể ghi đè history | Exclusive new output path; incomplete and failed receipts retained. |
| AE-10 P2 — KISS, SoC | `.github/workflows/ci.yml`, `scripts/ci.py` | Supply-chain có cơ chế receipt riêng | Same source-bound runner, `--supply-chain-only`, CI wiring guard. Chưa chạy cargo-deny hoặc remote Actions. |

Các vấn đề AE-04/06/07 và thiếu benchmark đã tái hiện bằng baseline probes. AE-05/03 được phát hiện bằng static source; không có executable baseline để tái hiện trực tiếp bằng Rust. AE-08 là gap trong automated eligibility (không phải chứng minh đã bypass release thực). Không hạ assertion hay rubric. Hai thay đổi guard pin/CI contract là thay đổi tường minh đi cùng narrow port và evidence semantics, cần independent review. ADR 043–044 ghi rationale, trade-off và rollback.

## 3. Kiến trúc và dependency

Giữ 5 workspace members; sơ đồ production dependency (mũi tên phụ thuộc):

```text
harness-cli -> harness-domain, harness-application, harness-adapters, harness-protocol
harness-adapters -> harness-domain, harness-application
harness-application -> harness-domain
harness-domain, harness-protocol: không phụ thuộc crate nội bộ khác
```

Xem workspace Cargo manifests cho đầy đủ dependency bên ngoài và dev dependencies. Thêm đúng một Rust module thực tế: `crates/harness-adapters/src/process_receipt.rs` (metadata + encode, helper re-export từ checker); shared backup function nằm trong `sqlite/native_backup.rs`, không thêm facade. Cấu trúc còn lại giữ nguyên. Driver không sở hữu codec implementation; checker/Builder contracts giữ riêng. Không tổng quát hóa Linux identity cho backend chưa tồn tại. 18 protected files (Cargo manifests, lock, pin, migrations, rubric, plan) byte-identical; 8424 historical evidence regular files giữ nguyên tại thời điểm review. Hai function body di chuyển exact. Source comparisons không phải proof tương đương runtime.

## 4. Kết quả kiểm thử

| Gate | Trước | Sau |
|---|---:|---:|
| Requested pass / total | 23/31 | 23/35 |
| Unavailable | 8 | 12 |
| Failed | 0 | 0 |
| Python/SQLite tests | 278 | 296 |
| Boundary negative suite | 39 | 41 |
| Rubric suite | 22 | 28 |
| CI evidence suite | 5 | 9 |
| Benchmark oracle suite | 10 | 15 |
| SQLite read-only contract | 4 | 5 |
| Guardian component | 6 | 6 |

Final invocation: `python scripts/ci.py --output-dir .audit/architecture-excellence/final-ci-retry --with-supply-chain --with-native-fixtures`. Exit 1 đúng với 12 unavailable. `final-ci` lần đầu bị gián đoạn khi runner đang ở guardian (environment execution timeout), complete=false; giữ receipt. Guardian retry độc lập 6/6, sau đó rerun full với output mới. `final-ci-retry/results.json` complete=true, source_before==source_after, từng log có hash/size. Không cộng test ở lần retry riêng vào 296. 18 unittest mới so baseline; 2 Rust test mới chưa chạy. 12 unavailable: build, format, clippy, tests, contract, engines, third_party_notices, supply_chain, native_fixture_capability, native_oracle_negative, native_fault_matrix, native_controller_conformance. Native isolation/live là additional release gates chưa yêu cầu trong run foundation.

## 5. Chấm 33 chỉ báo và quyết định

Phiếu `.audit/architecture-excellence/architecture-review.json` do AI author review lập, không có independent authorized reviewer. `architecture-score.json` là kết quả scorer v1 với receipt v2; exit 1. 10 pass, 6 partial legacy, 17 unverified, không fail/hard cap được xác nhận trong phạm vi đã kiểm tra (không suy ra không có vi phạm). Không thay đổi trọng số hay hard caps. Khoảng điểm trước và sau đều **4,1364–9,0455**, score=null. Không tăng điểm chỉ từ việc chuyển file hoặc có test source chưa biên dịch.

| Nguyên tắc | Khoảng điểm hiện tại | Ghi chú |
|---|---:|---|
| KISS | 5–8 | AD-01 vẫn mở; golden test/transport |
| YAGNI | 5–8 | AD-02 continuation không có live caller |
| ROT | 7–10 | Regression Rust/fault chưa có |
| SOC | 5.5–8.5 | AD-03 CLI provisioning; transaction tests thiếu |
| SRP | 5–8 | AD-04 fixture/transport chưa tách hoàn toàn |
| COH | 5.5–8.5 | AD-05 shared fixture; contract chưa chạy |
| COMP | 4–10 | Checker/oracle và compiled wiring chưa chạy |
| DIP | 5.5–8.5 | AD-06 Linux semantics; chưa có backend thứ hai |
| CQS | 3–10 | SQLite probe pass, Rust regression chưa chạy |
| FAST | 0–10 | Cần compiled/native fault evidence |
| POLA | 0–10 | Cần compiled/compatibility/fault evidence |

KISS/YAGNI/SRP vẫn có upper bound 8 < 8.5. Không đạt cả khi các unknown hiện tại sau này pass, nếu không đóng các khoản nợ tương ứng. Blockers: compiled_benchmark_not_passed, unverified_indicators, mandatory_gates_not_passed, score_threshold_not_met. External review/protected merge cũng chưa được xác minh. Không self-approve.

## 6. Benchmark và behavioral acceptance

Không có executable hiện tại, không đo benchmark mới. Gate lịch sử của source cũ không đạt (throughput 1 worker -6,64%, p50 +9,49%, p95 +4,12%; 4 worker throughput -3,13%, p50 +11,21%). Đây là dữ liệu lịch sử, không suy ra candidate mới có cùng regression hay đã cải thiện. Bảo toàn raw receipts. Việc giảm một lần encoding không phải bằng chứng cải thiện 3%. Benchmark reviewer cần comparator build thực, paired trials, raw samples, correctness, RSS và 3% per critical metric; hiện missing. Native fixture/live comparator và allocator còn thiếu.

## 7. Khoản nợ và bước tiếp theo

| Debt | Hiện trạng | Exit criteria |
|---|---|---|
| AD-01 | partial: driver encode một lần; usage vẫn có encoding độc lập, transport phức tạp | Golden bytes Rust test, profiling trước tối ưu, transport behavior tests |
| AD-02 | open: continuation có contract nhưng chưa có live caller | Rà public capability/caller trên compiled source; không mở feature chỉ để dùng code |
| AD-03 | open: CLI fixture provisioning | Phân tách orchestration dựa trên use case thực; contract tests |
| AD-04 | partial: generic receipt tách khỏi checker | Compiled tests; transport framing/auth/lock phân tách theo behavior, không chia máy móc |
| AD-05 | open: fixture dùng chung implementation | Chứng minh independence của checker qua oracle/adversarial tests, chỉ tách khi có caller thật |
| AD-06 | open: OS-specific identity/teardown | Behavioral contract và backend thứ hai; không speculative abstraction |

Bước tiếp theo bắt buộc: trên host có toolchain pin, chạy fmt/build/clippy/tests, hai Rust regression mới và toàn bộ IR probes; sửa lỗi phát hiện trước thêm refactor. Chạy 32 native fault cases và controller transport, release build, paired benchmark. Review riêng AE-01..10, AD-01..06 và toàn bộ rubric. Đóng legacy debt bằng evidence, xác nhận protected merge/same-commit CI và reviewer độc lập. Live isolation/engine, usage, continuation, Windows/macOS native và release gates giữ nguyên. Không chuyển Round 2.

Rollback: quay lại đúng input ZIP, không thay migration history hoặc xóa receipts; patch chỉ gồm source/docs/checkpoint, raw receipts nằm trong ZIP. Cập nhật checkpoint sau mỗi vòng. Không chạy live engine, push, merge, deploy hay đổi remote ruleset.
