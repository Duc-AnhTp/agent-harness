# Rust Agent Harness — Trusted Single-Step Registry (ADR 056)

## Phạm vi và baseline

Khôi phục từ Role Orchestration Candidate (ADR 055), xác minh toàn bộ 9.618 bản ghi. Lượt Trusted Orchestration trước không còn source hoàn chỉnh: thư mục chỉ chứa tài liệu; migration 0009 và command được hiện thực lại, không suy diễn phần chưa lưu đã đạt. Rust/Cargo 1.100.0 không cài sẵn, DNS static.rust-lang.org không phân giải. Không chạy Rust, Codex, Bubblewrap, remote CI hay benchmark.

## Thay đổi

- Migration `0009_trusted_plan_registry.sql`: hai bảng `policy_role_routes` và `approved_plans`, khóa ngoại theo task/policy/contract, revision liên tiếp, immutable update/delete; approval chỉ cho task hiện hành active có run ready và chưa có attempt. Một task version đã approve bị chặn cả START_RUN và INSERT_ATTEMPT legacy. Giữ nguyên 0001–0008.
- `plan_input.rs`: tái sử dụng decoder typed cho proposal/routes. `sqlite/plan_registry.rs`: `approve_plan_existing` đọc policy/contract canonical trong transaction IMMEDIATE, kiểm owner, validate đúng một step đủ contract, lưu exact bytes và digest, replay current head chỉ khi exact match. Route binding bất biến theo policy. `inspect_plan_step` đọc snapshot read-only, kiểm lại digest và policy; không trả auth_profile hay permit.
- CLI `approve-plan`, `inspect-plan-step` nối vào entry point hiện có; không có CLI task intake độc lập, cần run đã đăng ký qua trusted port. Không mở execution path.
- Oracle yêu cầu schema V9 mặc định; API replay lịch sử V8 tường minh. Oracle cũ không được sử dụng để nghiệm thu plan-aware execution.

## Kiểm chứng

- 14 SQL regression tests mới chạy trên SQLite thật với migration và SQL constants thực tế; 19 test approval/query tổng cộng. Hai thứ tự cạnh tranh writer, mất ACK/rollback thật bằng subprocess, immutable rows, policy rotation, legacy task scope, conflict, bảo toàn schema. Lần test đầu có lỗi thiết lập transaction khi rotate policy; log lưu `initial-sql-tests.log`, không tính PASS.
- 20/20 bản sao historical fixture v7→v8→v9: dữ liệu nghiệp vụ cũ giống nhau, lịch sử 8 migration giữ nguyên, hai bảng mới rỗng, oracle đồng nhất, file gốc không đổi. Không chạy historical process.
- 6 Rust integration tests mới (replay, owner/digest/multi-step, revision/route conflicts, legacy grant, stale policy, missing DB) chưa biên dịch.
- Final CI: 377 Python/SQLite tests đạt; 23/37 gate đạt, 14 unavailable, 0 failed. Receipt hoàn chỉnh, source trước/sau khớp: `fcbc3704d051a32a7b9faaaae8d29f10a5a0536e31e0bcb5ea3dedeee7a26e2c`. Trước final CI có lượt hoàn chỉnh khác, được giữ nguyên; đã khóa V9 mặc định và rerun.
- Rubric: interval [4.1364, 9.0455], official score null; author review provisional, không độc lập. 16 release criteria vẫn 0 fully accepted.

## Giới hạn / quyết định

Approval là command quản trị local-owner, không chứng minh authorization đối với arbitrary DB writers; SQL không tự hash hay xác thực người dùng. Run ID chỉ dùng định vị task, chưa liên kết PlanRevision/Step với actual attempt. Approval hiện cố ý khóa mọi legacy execution của task version; không dùng trên task thực cần chạy. Exact replay API mới chưa được thực thi bằng Rust. Migration forward-only; backup DB trước khi nâng cấp, không xóa row/disable trigger để rollback. Plan-aware admission, budget/ownership binding, dependency acceptance, live engine, repair và delivery chưa triển khai. Không production-ready.

## Bước tiếp

Build/fmt/Clippy và test toàn workspace trên đúng toolchain; verify Rust migration, registry tests và 32 native faults. Sau đó kết nối immutable plan/route/step binding với **cùng** Authorizer, transaction reservation và dispatch claim, kiểm lại current policy, revision/fence, budget, workspace và unresolved outcomes; chứng minh một step end-to-end trước multi-step và live. Xem `docs/TRUSTED_SINGLE_STEP.md`.
