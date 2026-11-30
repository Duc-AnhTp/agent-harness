# Rust Agent Harness — Native Evidence Contract Refactor

**Architecture Foundation candidate · ADR 049 · Round 1 / Phase 4 BLOCKED**

## 1. Baseline và phạm vi

- Input `rust-agent-harness-foundation-refactor-next-candidate.zip`, SHA-256 `c6a30ed0afb459637ac1ed3eadc8a996cac4ebf0d19bf8fb7f7f91a435c00f56`; xác minh 9.047/9.047 entries trước chỉnh sửa. Baseline CI đã có trong gói input và khớp source inventory; không tuyên bố chạy lại toàn bộ baseline. Hai probe được chạy trực tiếp trên baseline trước khi sửa.
- Giữ năm crate, mọi file Rust, Cargo manifests/lock/toolchain, tám migration, embedded guardian, rubric v1 và native plan nguyên byte (110 protected files). Không thêm crate, dependency, feature, migration hay ngưỡng chấm điểm.
- Rust/Cargo/rustup không có trong PATH hoặc thư mục toolchain được kiểm tra; không phân giải được `static.rust-lang.org`. Không dùng toolchain thay thế hoặc hạ pin. Vì vậy, thay đổi chỉ ở Python measurement harness và tài liệu.

## 2. Findings và refactor

| ID | Finding | Sửa và tiêu chí nghiệm thu |
|---|---|---|
| NE-01 | `scripts/benchmark_native.py` bản trước chỉ kiểm hai exit code. Test double cho tất cả operation có exit 0, accepted false, charge 99; main thực trả 0, declared=0, errors=0, all_fixture_operations_verified=true. | `assess_operation` tách cross-report validation; kiểm profile, schema, run/database, completion, acceptance và charge. `operation_verified` dùng chung cho measured errors, warmup và full gate; test aggregate trả 1 cả khi chỉ warmup invalid. SoC, SRP, KISS, POLA. |
| NE-02 | Oracle command bỏ `--source-root`. Sao chép một historical native fixture v7, áp dụng migration v8 trên bản sao; oracle bound pass. Sau khi cố tình thay digest v8, oracle unbound vẫn pass, bound fail. | `measure_operation` truyền đúng source root của oracle; yêu cầu `migration_source_verified is True`. Probe thật với copied database: positive exit 0/verified, corrupted digest exit 1/unverified. Fail Fast, correctness. |
| NE-03 | Timeout race có thể trả exit 0; report malformed hoặc non-object chưa đủ phân biệt; timeout oracle làm mất partial output trong measurement. | Reject timeout dù exit 0; reject malformed/duplicate report keys, type mismatches; retain fixture/oracle partial stdout/stderr, hash both reports, distinguish unconfirmed direct-child cleanup. Bounded timeout tests dùng mocks, không chứng nhận containment. POLA, Fail Fast. |

Pure report validation không truy cập IO và không tái triển khai independent SQLite oracle. Không tổng quát hóa framework/trait mới. Native measurement plan chuyển schema v2 vì semantics `verified` thay đổi; giữ v1 history. `false_completion` là CLI declaration không được corroborate theo contract, không nhất thiết lỗi sản phẩm đã chứng minh nếu oracle unavailable. Warmup errors ghi riêng. Mọi trial vẫn giữ; không loại sample thất bại để đạt gate.

Evidence: `.audit/foundation-native-evidence/probes/before.json`, `after.json`, `benchmark-tests-reviewed.txt`. Before aggregation probe dùng test double; after positive dùng archived CLI report đã chỉnh đường dẫn database cho bản sao và oracle thật trên DB đã nâng v8. Không phải execution/measurement bằng Rust source mới.

## 3. Verification

Command: `/usr/bin/python3 -u scripts/ci.py --output-dir .audit/foundation-native-evidence/final-ci-reviewed --with-supply-chain --with-native-fixtures --offline`. Exit 1 do mandatory unavailable. Complete true; 23 passed, 12 unavailable, 0 failed. 330 unittest cases trong passed gates (321 baseline + 9 mới; benchmark suite 16 → 25). 35 log hash/length verified; source before/after `7bccc6224898b01d09faba63a655b4ef43454218d5ccf3acae7ab360b9d66512`. First full run retained before test formatting; final receipt from reviewed source only. `source-preservation-reviewed.json` confirms 110 protected files.

Unavailable: build, format, clippy, tests, contract, engines, third_party_notices, native_fixture_capability, native_oracle_negative, native_fault_matrix, native_controller_conformance, supply_chain. Không có 32 crash case mới, compiled benchmark, live/restricted capability, remote CI, native Windows/macOS hay independent authorized review. Timeout cleanup không chứng minh dừng mọi descendant. Native benchmark vẫn không có native comparator. Compiled regression lịch sử >3% chưa đo lại.

## 4. Rubric và quyết định

Rubric v1 không đổi. Current assessment (`architecture-review-reviewed.json`) là author cross-review có carry-forward các đánh giá static còn đúng với byte-identical core, không phải independent external approval. Scorer exit 1, score null, interval [4.1364, 9.0455], 10 PASS / 6 PARTIAL / 17 UNVERIFIED. Không nâng điểm, không đóng AD-01–AD-06. Architecture Foundation BLOCKED và production BLOCKED.

## 5. Hướng tiếp tục có giá trị nhất

Không tiếp tục thêm uncompiled Rust refactor. Trên host có quyền cài toolchain đúng pin, dùng `rustup toolchain install 1.100.0 --profile minimal --component rustfmt --component clippy` nếu chưa có; kiểm `rustc --version` và `cargo --version`. Linux/WSL phù hợp với fixture Linux, không thay thế Windows/macOS native tests. Tại root gói mới, chạy `python3 scripts/ci.py --output-dir .audit/host-foundation --with-supply-chain --with-native-fixtures` (output phải mới; cargo-deny đúng version/cached advisory theo chính sách). Chạy `cargo build --release --workspace --locked`, pinned paired compiled benchmark theo kế hoạch gốc và các probes; không thay comparator hoặc ngưỡng 3%. Xử lý lỗi compiler trước; sau đó AD-01–06, independent review, protected merge. Không tự push/merge/deploy.

Rollback source bằng input ZIP hoặc patch đảo chiều, không rewrite migration hoặc xóa receipts.
