# Role-based orchestration — lát structured plan đầu tiên (ADR 055)

> **Cập nhật ADR 057 — 30/11/2026.** ADR 055 preflight remains valid; ADR 056 adds local immutable single-step approval and inspection in [TRUSTED_SINGLE_STEP](TRUSTED_SINGLE_STEP.md). Multi-step example below is preflight-only. No actual plan-aware dispatch; routes are per policy and not yet enforced in runtime claim.

**Trạng thái: implemented in source, Rust verification pending.** Đây là công cụ preflight offline, không phải Agent loop đã chạy. Phiên bản này không cài SDK Gemini và không đổi live Codex fail-closed.

## Luồng sử dụng sau khi build thành công

1. Người vận hành chuẩn bị local policy, acceptance contract schema v2 và role routes schema v1. Mỗi route có engine ID, model tùy chọn, reasoning effort tùy chọn, auth profile reference; không đặt API key/token trong tệp. `examples/planning-policy.json` chỉ là policy mẫu local, không được cài vào database. `examples/role-routes.json` sử dụng Claude làm Planner/Evaluator và Codex làm Builder; đây không phải bằng chứng các engine đã cài hoặc hoạt động. Cùng engine có thể đảm nhiệm nhiều role, không đồng nghĩa reviewer độc lập.
2. Lấy ngữ cảnh dành cho Planner:

```bash
cargo run -p harness-cli --locked -- planning-context --policy examples/planning-policy.json --contract examples/contract.json --routes examples/role-routes.json
```

3. Dùng thông tin `project_id`, `policy_digest`, `contract_digest`, `routes_digest` và các criterion ID để soạn plan JSON. Người dùng tự xác định task ID/version; plan revision dương. Planner chỉ đề xuất objective, dependency và đường dẫn, không gửi route, credential, expected result, acceptance flag hay retry budget. Xem `examples/plan-proposal.json`. Có thể sử dụng một LLM bên ngoài để sinh bản đề xuất; lệnh không gọi LLM.
4. Kiểm tra plan và lấy handoff cho bước S02:

```bash
cargo run -p harness-cli --locked -- check-plan examples/plan-proposal.json --policy examples/planning-policy.json --contract examples/contract.json --routes examples/role-routes.json --step S02
```

Bỏ `--step` nếu chỉ muốn kiểm tra toàn bộ plan. Các lệnh đọc tối đa 256 KiB/tệp; kết quả JSON in stdout. Lỗi validation hoặc IO theo quy ước CLI hiện có (exit 3, lỗi JSON ở stderr); lỗi đối số do Clap xử lý. Exit 0 chỉ nghĩa validation local thành công, không nghĩa task, model hay repository được nghiệm thu.

## Quy tắc validation

- Cố định đúng ba role: `planner`, `builder`, `evaluator`. Không suy diễn provider/model đã được probe. `EngineSelection::validate` kiểm cú pháp identity; engine phải có trong allowlist của policy local.
- Policy digest và acceptance contract digest sử dụng canonical encoder hiện có; routes digest và plan digest là SHA-256 của **bytes chính xác**. Sửa formatting của routes làm đổi digest; lấy context mới và tái kiểm plan. Không nhầm hash với chữ ký hay phê duyệt.
- Plan có 1–64 bước, ID logic ASCII ngắn và duy nhất, objective tối đa 4096 bytes. Dependency phải tham chiếu bước đứng trước; do đó không cho cycle, tự phụ thuộc hoặc forward reference. Không hỗ trợ scheduler song song trong lát này.
- `proposed_paths`: 1–64 đường dẫn tương đối portable ASCII mỗi bước; không traversal, path tuyệt đối, backslash, `.git`, tên device Windows hay trùng lặp không phân biệt hoa thường. Dùng `src/auth`, không dùng `src/auth/`. Đây không phải danh sách path được cấp quyền. Runtime vẫn phải kiểm workspace/symlink/scope.
- Mỗi bước tham chiếu criterion ID có thật; toàn bộ criterion bắt buộc phải xuất hiện ít nhất một lần trong plan. Điều này chỉ chứng minh coverage của **đề xuất**, không phải coverage của evidence.
- Handoff chỉ có thông tin bước, dependency, digests, route không kèm auth profile, `dependencies_satisfied: null` và `execution_authorized: false`. Không có native session/resume token, candidate/evidence chưa tồn tại, hay approval. Không cho Builder tự tạo acceptance decision. Không có API nhận handoff để spawn.

## Những phần còn lại theo đề xuất được duyệt

| Hạng mục | Trạng thái lát ADR 055 | Bước sau baseline Rust |
|---|---|---|
| Static role routing | Operator config + validation, chưa dispatch | Trusted per-role config/authority, durable resolved selection |
| Structured Planner | Schema, validation, context command; chưa gọi model | Live Planner, persist immutable plan revision, validate task and scope |
| Context handoff | Read-only step proposal, digest bindings | Bind candidate/evidence/attempt, enforce redaction, expiry and revalidation |
| Evaluator–Optimizer | Existing contracts untouched | Independent reviewer, deterministic verifier, bounded repair using existing state machine |
| Cost optimization | No new accounting | Reserve/settle each role including retries, unknown cost stays unknown |
| Gemini adapter | Not implemented | Only after one restricted live coding engine, authorized API access and actual conformance |

Build/format/lint/test on pinned Rust 1.100.0 before use. See [release runbook](RELEASE_CLOSURE_RUNBOOK.md). Do not give this candidate production credentials. No native gate or benchmark is waived.
