# S1.1 Correctness Hardening — review và biên bản bàn giao 0.2.1 candidate

## Phán quyết

Giữ Rust Workspace năm crate, modular monolith, SQLite và boundary application/domain/adapters. Sửa trực tiếp S1 0.2.0, không rewrite. Bản này **chưa được nghiệm thu Rust, chưa đủ điều kiện bật native engine, chưa production-ready**. Môi trường bàn giao thiếu rustc/cargo và không tải được toolchain. Không có Git remote/repository đích để thực thi CI ba OS; chưa gọi Codex/Claude/agy. Không dùng log S1 làm bằng chứng mới. Xem receipt [validation/results.json](../validation/results.json).

## Checklist S1.1

| Task | Hiện thực | Bằng chứng / phần còn mở |
|---|---|---|
| 01 ownership | Fence tăng một lần mỗi attempt; `(run_id,fence)` unique; private lease fields; assert current state/attempt; affected rows; reload/inspect | SQL negative probes đạt; Rust lease/integration tests mới chưa chạy |
| 02 single writer | Partial unique index theo run, guard không mở owner mới khi unresolved | SQL cross-step probe đạt; OS filesystem/process ownership chưa có |
| 03 dispatch authority | Move-only grant, durable reservation + one-time claim, `DispatchPermit` cho `EngineRunner`; synthetic only | SQL claim, policy rotation, duplicate after reopen đạt. Native supervisor/spawn không được hiện thực ở S1.1 |
| 04 VerificationRun | `verification_runs`, riêng lifecycle/budget; inconclusive chỉ lưu observations/report, không ghi final decision; QA retry same candidate | SQL recheck/limit/history đạt; Rust integration chưa chạy |
| 05 provenance | `VerificationProvenance`, verifier execution id khác builder, invocation/evidence/decision ràng buộc verification | SQL cross-verification/identity tests đạt; trusted checker/worker/env/termination attestation thật chưa có |
| 06 policy/recovery | Historical run policy bất biến; latest policy cho attempt/QA mới; old claim/final QA bị chặn; durable directive và explicit no-effect acknowledgement | SQL rotation/ack/retained budget đạt; không có automated backoff/reconciler; unknown fail-closed |
| 07 decoder | Claude identity type; agy conflicting success/error; terminal duplicates; structured/anchored diagnostics; scoped replay tests | Rust tests đã thêm, chưa chạy; live CLI fixtures chưa có |
| 08 RunExecutor | Application use case duy nhất cho demo; CLI không tự orchestration; stage traits | Static source review; daemon/TUI/REST/MCP chưa có, test runtime chưa chạy |
| 09 conformance/CI | V2 Python suite đọc actual Rust SQL constants, v1 tests giữ riêng, Rust integration tests, architecture guard, commit receipt và native matrix | SQL/architecture chạy được; full domain/SQL parity, Rustfmt/Clippy/Cargo, remote CI theo commit/OS chưa đạt |

## Đối chiếu A–E

| Mục | Thay đổi và nhận định |
|---|---|
| A1 | 0002 tăng epoch trên START_RUN; unique per run; legacy quiescent epoch rebase theo high-water mark, không reset. Revision vẫn CAS cho state, fence cho owner. |
| A2 | `load_attempt_lease`, `inspect_dispatch` và `load_verification_lease` cho lost ACK; lease không phải credential, không respawn. Claim chỉ được ghi một lần. Claimed không chứng minh process đã start/stop. |
| A3 | `require_one` áp dụng state/step/attempt/settlement và event writes quan trọng; no-op có chủ ý ở idempotent registry/artifact insert được kiểm content lại. |
| A4 | Cố định 4 builder attempts/run: initial + tối đa 3 lượt tiếp, kể cả retry hạ tầng. 3 QA attempts/candidate. Budget là constraint bổ sung, không thay attempt cap. Config tùy project là bước sau. |
| A5 | Builder settle khi freeze/fail; QA reserve/settle riêng. Unknown QA giữ reservation của chính nó, không biến thành usage của Builder. Không xóa unknown chỉ vì candidate đã accepted. |
| A6 | Builder step succeeded sau freeze; QA retry không sửa lại builder history. Product rejection mới mở repair trên builder step. Multi-step workflow DAG vẫn mục tiêu, không tự động chạy từ TOML. |
| A7 | Bỏ Clone trên AuthorizedAttempt, consume-by-move; DB identity/claim bảo vệ replay vượt type boundary. |
| B8 | Giữ byte-identical 0001, thêm migration 0002; runner kiểm digest, version và FK, apply atomic. V1 unresolved run/attempt/delivery từ chối; backup và reconcile trước nâng cấp. Historical accepted/blocked records giữ nguyên; không tái diễn giải legacy decision là QA v2. |
| B9 | `scripts/test_correctness.py` parse SQL literal/concat trong queries.rs, thực thi START_RUN, ASSERT_ACTIVE_ATTEMPT, FAIL_ATTEMPT, SETTLE_BUDGET, freeze, transitions, invocation/evidence/decision. Các DDL/trigger-specific probes vẫn trực tiếp SQL. Rust tests cần chạy để hoàn thiện parity. |
| B10 | Connection được reuse qua Arc/Mutex và spawn_blocking; không giữ qua external I/O. Chưa benchmark throughput, pool/actor có thể cần ở M2+. |
| B11 | `harness-application/run_executor.rs` điều phối demo, các adapter chỉ build/collect. Không tạo orchestration ở giao diện thứ hai. |
| C12 | `AccountingScope` và composite SQL keys: engine/auth profile/project/session/epoch, event key. Policy revision không reset counter. |
| C13 | Durable `usage_sessions`, `usage_events`, `attempt_usage_totals`; record_usage transaction cập nhật budget, settlement đối chiếu known tokens; unknown giữ lower bound/reservation. Chưa có native event ingestion thực, hard token limit hoặc cost/quota inference. |
| C14 | Claude malformed session_id bị từ chối; agy SUCCESS + unknown error bị protocol error; duplicate terminal tests. |
| C15 | Không suy denial/quota từ substring tự do; ưu tiên structured codes, anchored offline grammar; unknown stderr fail-closed. Cần fixture thật theo installed version trước khi enable. |
| D16 | Operation forward-only, dispatch đòi accepted run/current policy/consumed scoped approval; no delete/reset resource epoch. SQL tests đạt. Placeholder không thực thi external action; M5/M6 phải chứng minh lifecycle/reconciliation, approval authority, outbox atomicity, lease expiry/ownership và stale writer. |
| E17 | 0.2.1 Cargo workspace/lock/internal pins, README/status marker, version checker; docs có addendum ưu tiên mô tả S1.1. Lịch sử S1 giữ riêng. |
| E18 | CI receipt ghi version/commit/run/OS và unavailable. Rust suite/Clippy/format chưa kiểm chứng bản này; ba OS remote CI chưa chạy. |

## Invariants và failure windows

- `reserve -> claim -> permit` là ba authority boundary; claim đã commit nhưng response mất thì không cấp permit thứ hai. Cần đối soát process thật trước retry (M1). Không thể chứng minh exactly-once spawn chỉ bằng SQLite.
- Single-writer là một unresolved builder attempt/run trong DB, không phải OS sandbox hay việc thu hồi quyền ghi của process cũ. Không bỏ constraint này khi mở concurrency; thay bằng resource ownership rõ.
- Candidate frozen và contract immutable; QA phase có reservation riêng. Final decision gắn candidate/verification và policy; policy rotation giữa QA buộc inconclusive. Accepted không đồng nghĩa deploy.
- Observed usage là lower bound nếu stream thiếu dữ liệu. `held/unknown` charge max(reserved, known usage), settled charge known actual. Không suy USD/quota từ token. Native session identity và replay stable ID phải được adapter xác minh; nếu không, giữ unknown.
- Migration v1 -> v2 không thể phục hồi process state đã mất. V1 còn active/unknown hoặc external operation chưa rõ phải được xử lý bằng phiên bản cũ với backup. Legacy decisions/reservations được giữ, kể cả những decision cũ không có `verification_id` hoặc budget unknown. Không được gán provenance giả.

## Receipt kiểm chứng cuối

- 25 SQL v1 regression tests, 24 SQL v2 correctness tests và 22 architecture tests: 71 test đạt trên môi trường hiện tại.
- 5/12 gate đạt (structure, architecture_negative, schema_v1, correctness_v2, release_version); 7/12 gate unavailable do thiếu Rust/Cargo và các công cụ phụ thuộc.
- Không có gate Rust đã chạy thành công trong lượt này; không có remote CI run ID hoặc commit ID.
- Bản sửa cần chạy compile, format, lint và Rust integration tests trước khi chốt.

## Kiểm tra còn phải thực hiện

1. Chạy `cargo fmt --all` và review diff định dạng; `cargo test --workspace --locked`, Clippy `-D warnings`, cargo-deny. Nếu lỗi compile/test, sửa trước khi chốt; không bỏ negative tests. `scripts/ci.py` phải trả thành công.
2. Push/CI trên repository đã được chủ dự án chọn, ghi actual commit/run URL cho Linux, Windows, macOS. Các workflow đã tồn tại không phải bằng chứng pass. Không push thay người dùng khi chưa có repository/authority.
3. M0: thu installed CLI version, auth/capability, live protocol fixture (redacted), actual resume, denial/quota/cancel. Giữ engine disabled nếu thiếu evidence.
4. M1-A: native supervisor chịu permit, effective policy tại điểm spawn, process identity/teardown, durable claim recovery, session lease, native usage settlement. Native verifier cần one-time dispatch ownership, checker/environment attestation. S1.1 chỉ có synthetic stages; chưa xác minh wall-clock cancellation hay hard quota.
5. M1-B/C: verified repo thật, durable workflow/step recovery, fault injection, unknown reconciliation, resource isolation. Delivery M5/M6 vẫn disabled.

## Lựa chọn ngoài hướng dẫn

Default cap 4 builder attempts và 3 QA attempts được chọn bảo thủ vì user chưa chỉ định con số. Không thay license/stack, không thêm dependency ngoài; không triển khai UI hay distributed worker. Một connection mỗi store thay cho pool cho MVP một host. Bản giao nhận là source candidate, không gắn tag release hoặc tuyên bố S1.1 complete.
