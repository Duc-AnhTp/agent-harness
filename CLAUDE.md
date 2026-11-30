# Claude Code instructions

Đọc và tuân thủ `AGENTS.md` của repository. Đây là hướng dẫn phát triển codebase Harness. Đọc thêm `docs/ENGINEERING_PRINCIPLES.md` — quy chuẩn duy nhất cho cấu trúc module, 11 nguyên tắc và checklist review; không sao chép hoặc tạo bộ quy tắc song song.

Role Planner/Builder/Evaluator khi Harness hoạt động được cấp qua task contract/context bundle riêng; file này không biến mọi phiên Claude thành orchestrator và không cho phép tự gọi engine khác hoặc nâng policy.

Đối chiếu `IMPLEMENTATION_STATUS.md` trước khi sử dụng một capability; nhiều tính năng hiện chỉ là thiết kế. Không báo adapter/daemon/sandbox đã hoạt động nếu chưa có evidence thực thi.


Mọi thay đổi phải qua PR checklist 11 nguyên tắc và gate kiến trúc bắt buộc. Không tự nới guard/policy/acceptance hoặc tự chốt review độc lập; nếu thiếu bằng chứng, giữ BLOCKED.

Dùng `docs/ARCHITECTURE_RUBRIC.md` và phiếu assessment sinh bởi `scripts/check_architecture_rubric.py`; không tự phê duyệt hoặc nới tiêu chuẩn.
