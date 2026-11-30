# Bằng chứng kiểm chứng S1

`results.json` ghi command, exit code, thời gian, platform và Rust/Cargo thực tế. Các file `.txt` là stdout/stderr của gate tương ứng. `engine_probe.json` chỉ là executable version/help probe, không phải live conformance.

Toàn bộ validation của bản bàn giao chạy trên Linux. Workflow ba OS chưa có remote run; không suy pass Windows/macOS từ cấu hình YAML. 74 Rust tests gồm 73 executable test cases và một compile-fail doctest. Một ignored subprocess helper được hai parent crash tests chạy riêng, không phải bỏ qua fault gate.

Hai subprocess crash cases dùng process::exit không chạy destructors. Chúng kiểm SQLite atomicity/durability và giữ budget trước/sau intent commit; không kiểm power loss, process-tree teardown hoặc daemon reconciliation.

Conformance ba engine dùng synthetic/documentation-derived fixtures. Monetary costs/quota remaining chưa biết vẫn unknown. cargo-deny đánh giá dependency graph/advisory database tại thời điểm chạy; không thay security audit toàn bộ code.
