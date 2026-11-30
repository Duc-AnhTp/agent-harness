# Offline engine conformance fixtures

Ngày đối chiếu tài liệu: **28/11/2026**. Toàn bộ fixture ở đây là dữ liệu synthetic
viết để kiểm decoder và execution port. Không tệp nào được capture từ tài khoản
hay CLI thật. `provenance.json` ghi nguồn, SHA-256 và các phần chưa kiểm chứng.

## Phạm vi đã hiện thực

| Contract | Cách kiểm offline |
|---|---|
| Codex JSONL | Session/turn lifecycle, usage cuối turn, thiếu hoặc hỏng terminal |
| Claude stream JSON | `result` theo type; event sau result; permission denial; quota event |
| Agy stream JSON | `event` + payload `result`; soft-denial qua stderr; status không terminal |
| Usage | Phân biệt delta/cumulative; không cộng cả step và result; deduplicate event identity |
| Resume | Bind engine/version/auth/project/workspace/role/policy và native session cụ thể |
| Async | Queue có giới hạn, drain khi finish, deadline, cancellation và một terminal outcome |

`Completed` chỉ mô tả execution outcome. Decoder không tạo candidate,
`VerifiedEvidence` hoặc `AcceptanceDecision`.

## Giới hạn phải giữ khi bật engine thật

`FixtureEngine` chỉ chạy producer Tokio trong process. Test cancellation không
chứng minh có thể kill process tree của Codex/Claude/agy trên bất kỳ OS nào.
Phải có live probe và smoke test phiên bản CLI, auth, explicit resume, deadline,
process tree, sandbox và quota trước khi thêm adapter runtime vào catalog.

Stderr Agy chưa có grammar ổn định được pin theo phiên bản. Các câu denial/quota
là fault injection, không phải output thực. Decoder chặn diagnostic Agy không
phân loại được để tránh biến soft-denial thành hoàn thành. Cần fixture thực để
thêm allowlist diagnostic an toàn; không tự bỏ qua toàn bộ stderr.

Claude `modelUsage` được ưu tiên thay vì `usage` chỉ bao main loop. Counter input
và output là số provider báo; chúng không bao hàm mọi cache/auxiliary call và
không phải chứng từ tính tiền. Thiếu số liệu giữ `None`. Quota còn lại, thời điểm
reset và chi phí tiền tệ hiện vẫn unknown; suite chỉ kiểm tín hiệu quota bị chặn.

`UsageLedger` là helper trong bộ nhớ cho normalization. Service có thẩm quyền
phải lưu baseline, event identity và settlement trong cùng transaction trước
khi tích hợp live engine. Resume thiếu baseline hoặc counter giảm bị chặn để
đối soát; không tự mở epoch mới hoặc reset budget về zero.

## Chạy

```sh
cargo test -p harness-adapters --test engine_conformance --locked
```

## Primary sources

- [Codex non-interactive mode](https://learn.chatgpt.com/docs/non-interactive-mode)
- [Claude programmatic mode](https://code.claude.com/docs/en/headless)
- [Claude SDK result and rate-limit schemas](https://code.claude.com/docs/en/agent-sdk/typescript)
- [Antigravity headless mode](https://antigravity.google/docs/cli/headless/)

Các URL tài liệu có thể thay đổi. Phiên bản executable đã chứng nhận trong S1:
**chưa có**. Conformance offline thành công không tự thay đổi trạng thái này.
