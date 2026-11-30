# Bằng chứng kiểm chứng S1.1 candidate

**Lịch sử:** thư mục này giữ receipt của S1.1 trước các vòng tiếp tục. Bằng chứng hiện hành nằm ở [compiled continuation receipt](../.audit/round-1-compiled/final-ci/results.json) và [audit state](../.audit/REFACTOR_LOOP_STATE.md). Không dùng receipt ở đây thay cho nguồn mới.

`results.json` ghi các lệnh chạy trên đúng source candidate. `passed`, `failed`, `unavailable` được phân biệt; `complete` nghĩa là runner đã kết thúc, không nghĩa là tất cả gate đạt. `commit=null` nghĩa là archive không chứa Git commit được xác định. Không có remote CI run hoặc live engine test được quan sát.

`schema_v1.txt` kiểm migration lịch sử, `correctness_v2.txt` kiểm migration 0002 và thực thi hằng SQL lấy trực tiếp từ `queries.rs`, `architecture_negative.txt` kiểm dependency rules. Các kiểm tra này không thay cho Rust tests hoặc sandbox/runtime audit.

`s1-baseline/` là toàn bộ receipt và logs phiên bản 0.2.0 trước khi sửa. Không được trích số test hoặc kết quả Clippy ở đó làm bằng chứng cho 0.2.1.
