# Giao diện, API và MCP — hợp đồng mục tiêu

> **Cập nhật ADR 057 — 30/11/2026.** Current CLI adds `planning-context`, `check-plan`, `approve-plan`, `inspect-plan-step`; [Trusted Single-Step](TRUSTED_SINGLE_STEP.md) describes flags and limits. Approval is local-owner administrative command, inspect is descriptive only, neither grants execution; task intake or plan-backed dispatch not implemented. `native serve/client` controlled fixture source exists; remote REST/TUI/MCP remain target. Never map unauthenticated caller to `local-owner` on remote API.

**S1.1 addendum:** demo CLI dùng application `RunExecutor`; các giao diện sau này phải gọi cùng use case/daemon, không tự nối state store và engine. Chưa có implementation HTTP/MCP/TUI. Xem [S1.1 review](S1_1_REVIEW.md).


Trạng thái: giao diện đích vẫn là thiết kế. S1 có CLI demo dùng SQLite, durable status, catalog disabled và validator contract v2. Public `StartRunRequest` v2 không có policy, principal, role, accepted hay sandbox assertion; các unknown fields bị từ chối. Chưa có HTTP/MCP authentication hoặc daemon server. `AuthenticatedPrincipal::local_owner` chỉ dành cho trusted composition root, không được tạo từ JSON của client.

## Một authority, nhiều client

`harnessd` là local daemon sở hữu workflow, DB và effects. CLI/TUI/Web/MCP gửi command qua application API và nhận event. TUI không trực tiếp spawn engine hoặc ghi SQLite. Khách hàng reconnect bằng cursor/sequence; không mất công việc khi màn hình đóng.

Local transport ưu tiên Unix socket/Windows named pipe cho CLI/TUI khi triển khai; loopback HTTP cho web. Daemon cần authorization ngay cả khi bind loopback: website khác có thể gửi request đến localhost. Web dùng same-origin, token/session, origin check và CSRF protection phù hợp. Không mặc định bind `0.0.0.0`. Remote mode chỉ bật khi có auth/TLS và access scopes.

## REST draft v1

| Method/path | Ý nghĩa | Điều kiện |
|---|---|---|
| `GET /v1/projects` | Projects được phép xem | Project scope |
| `POST /v1/work-items` | Tiếp nhận yêu cầu | Schema, provenance, idempotency key |
| `POST /v1/runs` | Tạo run từ plan/config đã resolve | `202 Accepted`, run ID; không block HTTP chờ LLM |
| `GET /v1/runs/{id}` | Snapshot trạng thái | Revision/ETag |
| `GET /v1/runs/{id}/events` | SSE với event ID | Replay có retention/gap signal |
| `POST /v1/runs/{id}/pause` | Dừng dispatch ở safe boundary | Không hứa side effect đang chạy được rollback |
| `POST /v1/runs/{id}/cancel` | Cancel + process teardown | Kiểm cây process và reconcile |
| `POST /v1/runs/{id}/resume` | Tiếp tục sau policy/recovery check | Không resume từ unknown chưa giải quyết |
| `GET /v1/approvals` | Pending decisions | Principal đủ scope |
| `POST /v1/approvals/{id}/decision` | Allow/reject bound operation | Expected revision/digest và expiry |
| `GET /v1/artifacts/{digest}` | Bằng chứng đã authorization | Không mở tùy ý path trên host |

HTTP idempotency key ngăn tạo request trùng, không tự bảo đảm side effect bên thứ ba exactly-once. Command cần optimistic precondition cho revision. Error DTO có code, retryability, stage, correlation ID và safe detail; không trả raw credentials/provider token.

Event envelope mục tiêu có `schema_version`, `event_id`, `run_id`, `attempt_id?`, `sequence`, `occurred_at`, `type`, `payload`, `trace_id`. Persist sự kiện quan trọng trước khi phát. Text delta có thể coalesce để tránh UI/log làm nghẽn workflow; terminal/approval/budget events không được drop. Phân biệt event durable với transient progress.

## TUI

Màn hình gồm projects/tasks, DAG, agent activity, candidate diff, checks/evidence, quota và approvals. Phím cancel/pause đưa command về daemon; terminal restore bằng guard kể cả lỗi. Message delta và ANSI từ engine được sanitize, không đưa escape/control sequence tùy ý vào terminal. Filter logs có backpressure; selected task state được refresh sau reconnect.

## Web

Web dùng cùng REST/SSE. Các view chính: project overview, run timeline, task board/DAG, diff/evidence, engine profiles và approval queue. Mọi nút action hiển thị target và phạm vi thao tác cụ thể. Không xây một orchestrator JavaScript thứ hai trong frontend. Framework Web quyết định ở M4; core/API không phụ thuộc lựa chọn đó.

## MCP

MCP server là adapter khác cho application services, không thay REST bằng JSON tùy ý. Dùng official Rust SDK, bắt đầu stdio. Các tools dự kiến: `projects.list`, `tasks.create`, `runs.start`, `runs.status`, `runs.pause`, `runs.cancel`, `artifacts.get`. Tools trả run ID, không giữ tool call mở nhiều giờ. Approval không được tự cấp bởi chính agent đang yêu cầu effect; exposed tool không tự có quyền admin.

MCP resources cung cấp contract, plan, evidence và instructions theo project scope. Stdio dành stdout cho protocol, logs ở stderr. Remote Streamable HTTP cần cùng auth boundary. Nguồn: [MCP SDKs](https://modelcontextprotocol.io/docs/sdk), [official Rust SDK](https://github.com/modelcontextprotocol/rust-sdk).

## ACP khác MCP

ACP là transport giữa Harness và coding engine, như `agy acp`; MCP là cách Harness tiếp nhận công cụ/context hoặc được công cụ khác gọi. Không bắt cả ba engine nói ACP ở MVP và không dùng một server MCP để thay toàn bộ scheduler. Nguồn: [ACP overview](https://agentclientprotocol.com/protocol/overview).

