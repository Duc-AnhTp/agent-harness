# Rust Agent Harness — Independent review repair candidate (0.2.1)

Ngày 28/11/2026 (Asia/Bangkok). **Trạng thái: sửa source, kiểm chứng từng thành phần; chưa biên dịch lại Rust; chưa nghiệm thu production.**

## 1. Baseline, phạm vi và quyết định

Bản nguồn đầu vào là Native E2E implementation candidate đã được audit độc lập. SHA-256 ZIP: `3de1c43aef967d03d77670eef03208d5a89aa4145c60541d786f857812dad968`. Đã kiểm 8.375 bản ghi manifest của ZIP; source fingerprint đầu vào `a8b6958365044763c03f2be1cc75a4a57894eaddbac88057a5a0030c4223b362`. Fingerprint bản sửa sau core CI: `c0d551d43a634252bffefe860dc17974b9fef87f94fdce7d9618ccc40984e527`. Giữ năm crate, không thêm Cargo dependency, không chỉnh bytes của migrations 0001–0007, không đổi acceptance criteria. Không commit/push/deploy. Báo cáo independent review trước đây là đầu vào, không phải chứng nhận cho bản sửa.

Chọn forward migration 0008 cho invariant tại storage, guardian Python nhúng vào adapter cho controlled Linux fixture (không phải daemon/cgroup hoặc sandbox), parser bytes cho /proc, fault selectors riêng cho QA và một truy vấn migration history có thứ tự. Đây là những quyết định kỹ thuật của lượt sửa, không mở rộng quyền thực thi.

## 2. Chi tiết IR-01 đến IR-06

| ID | Implementation | Evidence hiện hành | Phần còn mở |
|---|---|---|---|
| IR-01 | Migration 0008 chặn workflow/attempt/step/QA transitions, reservation state changes, admission và replacement claims khi cùng run có native operation chưa đóng. Native claim projection cần matching durable claim. | 15 SQLite cases chung IR-01/03, gồm tái hiện v7 và negative/positive v8; 20 upgrade snapshots. Thêm test Rust StateStore record_failure. | Chưa compile/run test Rust và probe hai subprocess trên bản mới. Guard theo run, không thay khóa filesystem cross-run. Lịch sử v7 đã stranded bị khóa, không tự sửa. |
| IR-02 | `native_process/guardian.py` chạy trong process group mới do guardian làm leader, parent PID/start marker và deadline được kiểm; worker dùng argv; parent death/deadline dừng owned group; clean exit đòi không còn live group members. | 6/6 component tests dùng subprocess thật, gồm controller `_exit(97)`, descendant, no-monitor deadline và leftover cleanup. | Rust integration/chính xác deadline toàn hệ thống chưa kiểm; không xử lý guardian+controller cùng chết, hostile process escape, scheduler starvation hay uninterruptible kernel IO. Không suy teardown receipt hoặc terminal outcome từ guardian exit. |
| IR-03 | Prepared -> Abandoned chỉ với current-owner authorized durable abandonment, revision/fence đúng, không claim/observation/effect. Bỏ ràng buộc historical policy chỉ ở transition abandonment có proof; digest cũ bất biến. | SQL test cho Builder/QA, current owner cũ/mới, rotation và các negative. Thêm Rust API regression. | Claimed-unknown qua policy rotation cần protocol reconciliation riêng, không tự cấp retry. Rust API chưa chạy. |
| IR-04 | Đọc `/proc/PID/stat` bytes, bỏ comm, decode suffix ASCII; malformed numeric/state vẫn fail closed. Cập nhật fault inventory Python. | Python guardian component có process comm non-UTF8 thật. Rust parser test mới kiểm malformed suffix và comm có `)`/newline/non-UTF8. | Chưa chạy Rust parser/CLI probe với process ngoài group. |
| IR-05 | Thêm checker-after-intent/claim/spawn/exit/effect/usage. Selector kiểm role & checkpoint; projection đòi Builder đã terminal, QA claim/state/proofs đúng và không decision sớm. | 3/3 test validator/plan; 32 cases kế hoạch = 4 ordinary + 14 checkpoints x 2. | 32 actual process crash cases chưa chạy. 20/20 ở bản cũ chỉ là lịch sử, không cộng vào kết quả mới. |
| IR-06 | Đọc schema_migrations ORDER BY version một lần thay nhiều query, kiểm contiguous version, digest mỗi migration, không extra rows; giữ FK check. | Source optimization, SQLite upgrade/oracle trên dữ liệu lịch sử. | Chưa đo compiled non-regression. Migration mới thêm trigger và guardian thêm process startup; hiệu năng có thể tăng hoặc giảm. |

## 3. Kiểm chứng mới và tính toàn vẹn

- `python -m py_compile scripts/*.py crates/harness-adapters/src/native_process/guardian.py`: pass.
- `python scripts/ci.py --output-dir .audit/independent-review-fix/final-ci --with-supply-chain --offline`: exit 1 vì 8 gate unavailable; 18 passed, 0 failed, 8 unavailable, source fingerprint trước/sau trùng nhau. 212 unittest cases Python/SQLite trong các gate đạt. Trong số đó 15 lifecycle SQL + 6 guardian + 3 fault plan là mới.
- SQLite upgrade: backup từng DB của 20 cases retained v7 sang file riêng, apply 0008 + ghi digest/version, so sánh toàn bộ rows của các bảng nghiệp vụ cũ, lịch sử migration v1–v7, quick_check và foreign_key_check. 20/20 migration pass; oracle mới đọc các snapshot thật cũ và candidate bytes: 20/20 pass. Đây không phải 20 native run mới. Kết quả tại `.audit/independent-review-fix/v7-snapshot-upgrade.json`.
- 8 gate unavailable: Rust build/fmt/clippy/workspace tests, CLI contract, engine catalog, third-party dependency notices metadata, cargo-deny. Rust/Cargo không tìm thấy, DNS máy chủ phân phối Rust không khả dụng. Không dùng receipt cũ để gọi mã mới đã compile. Full native runner chưa yêu cầu/chạy vì không có binary mới.
- Các số 199 Rust tests, 214 Python tests, 20/20 actual fault cases, 26 passed/3 unavailable trước đây thuộc source đầu vào. Retain tất cả receipt đó như lịch sử. Không cộng đúp với kiểm thử mới.

### Benchmark

Lần audit trước đã tính lại 4.800 samples và xác nhận 3% regression gate thất bại: throughput 1W -6.64%, 4W -3.13%; p50 1W +9.49%, 4W +11.21%; p95 1W +4.12%, 4W -5.58%; p99 1W -0.88%, 4W -15.58%. Không có benchmark binary mới. IR-06 vẫn FAIL/NOT REVALIDATED, không tuyên bố tối ưu đạt ngưỡng. Guardian có overhead thêm; cần đo riêng native start/teardown và tổng memory.

## 4. Tự review giới hạn và điều kiện còn lại

- Guardian chỉ bảo vệ trusted fixture Linux và descendants không thoát owned group. Không gắn nhãn sandbox; không bật restricted/live engine. Receipt process identity giờ đại diện guardian group leader, không riêng worker. Group cleanup có ranh giới failure mới; không đảm bảo survive mọi crash hay hard real-time deadline. Không tự gửi signal dựa vào PID lưu cũ. Unknown giữ budget và không replay. Không tạo fake exit/effect/usage.
- Storage safety ưu tiên không cấp quyền thay thế khi chưa chứng minh teardown/terminal. Có thể giảm availability đối với histories đã sai; phải có explicit reconciliation/manual review, không sửa SQL history để bỏ blocker.
- 23 work item giữ trạng thái kế hoạch gốc (1 planning verified, 17 implemented_local, 5 blocked). Receipt scope bản mới được ghi trong plan addendum. Không nâng điểm/claim Round2. Trạng thái `production_accepted=false`.
- Remaining product scope: restricted isolation (FS/network/credential/control DB), live Codex protocol/auth/egress/quota/cancel/terminal usage, claimed unknown effect/usage recovery và policy rotation sau claim, real continuation + accounting owner transfer, controller socket/restart conformance, Windows/macOS native, same-commit remote CI, allocator profile và full native/live comparator.

## 5. Checkpoint bắt buộc kế tiếp (không bỏ gate)

1. Trên host Rust 1.100.0 và C toolchain, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`; sửa lỗi compile/format và rerun toàn bộ nếu cần.
2. Chạy `python scripts/ci.py --output-dir validation-ir-repair --with-supply-chain --with-native-fixtures`; chạy original IR-01/02/03/04 audit probes hoặc test tương đương đã đổi expected outcome; matrix mới phải actual 32/32. Kiểm live descendants và effect sau deadline ở integrated executor, receipt terminal và accounting. Retain failures, không chọn lại sample.
3. Chạy full `--with-native --codex /absolute/path/to/codex` trên host có isolation + transport; không coi unavailable là pass. Hoàn thiện các phần live, continuation, cross-OS còn chưa implemented trước khi đòi gate pass.
4. Build release baseline/candidate cùng toolchain/profile/host; benchmark AB/BA workload cũ đúng ngưỡng <=3% từng metric, rồi native/live comparator + memory/allocator. Không dùng SQL microbench để thay gate. Rerun mọi gate trên đúng final source và binary; remote CI cùng commit ba OS.
5. Chỉ chuyển Round2 và xét production khi các hard gates thực sự qua; không phát hành trên bằng chứng v7 hoặc Python component.

Receipt machine-readable: `.audit/independent-review-fix/final-ci/results.json`. Logs từng gate và các lần test phát triển được giữ. Source hash của receipt bao gồm planning và tất cả executable/test input; docs/audit receipt không nằm trong scope source binding.
