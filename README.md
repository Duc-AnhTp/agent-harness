# Rust Agent Harness

<!-- workspace-version: 0.2.1 -->

**Trạng thái: BLOCKED — source candidate, chưa production-ready.** Implementation checkpoint **ADR 056 / schema v9**; ADR 057 cập nhật tài liệu và bàn giao, không đổi runtime. Đây là nền tảng điều phối coding agent theo role, durable authority, isolation, evidence và policy-driven acceptance. Năm crate Rust, SQLite local, CLI; chưa live engine.

## Đọc trước khi chạy

- [Bàn giao tiến độ và định hướng](docs/PROJECT_HANDOVER.md) — 16 tiêu chí, mốc H00–H12, runbook và rủi ro.
- [Bàn giao kiến trúc và đề xuất cải tiến](docs/ARCHITECTURE_HANDOVER.md) — dependency, module ownership, transaction, source findings, thiết kế atomic single-step, test matrix.
- [Khảo sát cập nhật](docs/RESEARCH_REFRESH_2026-11-30.md) — Symphony, Codex, Claude, Goose, OpenHands, SWE-agent, Google, LangGraph, Temporal, AutoGen, ACP.
- [Trạng thái có bằng chứng](IMPLEMENTATION_STATUS.md) · [Mục lục tài liệu](docs/INDEX.md) · [ADR](docs/ADR.md) · [Audit checkpoint](.audit/REFACTOR_LOOP_STATE.md).

**Cảnh báo ADR 056:** `approve-plan` lưu một step bất biến theo registered task/current policy và khóa legacy execution của task version đó. Chưa plan-aware dispatch. Chỉ dùng DB bản sao và task thử nghiệm đã đăng ký, không phê duyệt task thật cần chạy. Không xóa approval hoặc disable triggers. `inspect-plan-step` chỉ đọc context; `execution_authorized=false`.

## Phạm vi source hiện tại

| Thành phần | Hiện thực / giới hạn |
|---|---|
| Core | Typed Task/Run/Step/Attempt, owner/revision/fence, contract/evidence/acceptance, narrow async ports |
| SQLite | WAL/FULL, 9 forward-only migrations, reservation, native journal/observations, immutable approved plans/routes |
| Planning | `planning-context`, `check-plan` read-only; `approve-plan`, `inspect-plan-step` source-only, chưa build Rust; local-owner only |
| Native | Linux controlled fixture + independent checker/receipt/oracle, không phải sandbox cho hostile code; current binary unverified |
| Restricted / live | Bubblewrap source, Codex probe/decoder/launch plan; auth/egress/live blockers cố ý giữ; no live dispatch |
| Controller | Typed AF_UNIX, same-user peer/HMAC, singleton, ACK durable intent; current socket conformance unverified |
| Other interfaces | Windows/macOS native unsupported; TUI/Web/REST/MCP, multi-engine workflow, generic repair/delivery là mục tiêu |

Kết quả **baseline ADR 056**: 377 Python/SQLite tests, 23/35 foundation, 23/37 extended (14 unavailable, 0 completed failed); 20/20 historical v8→v9 replay; Rust/native/benchmark/independent review còn blocked. Score null (interval 4.1364–9.0455), 0/16 full acceptance. Receipt gốc: [final CI](.audit/trusted-single-step/final-ci/results.json). Docs refresh đổi source fingerprint vì architecture/ADR nằm trong scope; không lấy receipt cũ làm current proof. Xem [status](IMPLEMENTATION_STATUS.md) cho kết quả rà soát mới. Báo cáo cũ là lịch sử.

## Build / validation (authorized disposable host)

Linux local filesystem, Python >=3.11, Git, C/linker toolchain, Rust/Cargo **1.100.0**. WSL2 có thể dùng cho Linux development, không chứng minh native Windows. Không chạy untrusted code hoặc dùng credentials production.

```bash
rustup toolchain install 1.100.0 --profile minimal --component rustfmt --component clippy
cargo install cargo-deny --version '=0.22.1' --locked
cargo check --workspace --all-targets --locked
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
python3 scripts/ci.py --output-dir .audit/host-v9-foundation --with-native-fixtures --with-supply-chain
```

Mỗi CI output-dir phải mới; giữ logs fail/incomplete. `--with-native` thêm isolation/live capability checks, không gọi inference. Missing capability trả nonzero; không bỏ gate. [Release runbook](docs/RELEASE_CLOSURE_RUNBOOK.md) hướng dẫn benchmark comparator, recovery, evidence. Source ZIP không chứa `.git`, Rust toolchain hoặc vendor binaries.

## Chạy controlled fixture (chỉ sau build, trên Linux tin cậy)

```bash
cargo run -p harness-cli --locked -- native probe
cargo run -p harness-cli --locked -- native fixture --root /tmp/native-example-new --run native-example
python3 scripts/verify_native_run.py --database /tmp/native-example-new/state.sqlite3 --run native-example --expect accepted
cargo run -p harness-cli --locked -- native inspect --database /tmp/native-example-new/state.sqlite3 --run native-example
```

Root phải mới. Oracle hiện chỉ verify fixture `value.txt` với expected bytes `42\n`, current schema V9; không dùng để nghiệm thu plan-backed/generic repo. `pass`, `fail`, `missing`, `malformed-checker` và fault injection chỉ phục vụ thử nghiệm. Chưa live Codex. Controller `native serve`/`native client` chỉ host có AF_UNIX capability; ACK không phải accepted. Xem [security/recovery](docs/SECURITY_RECOVERY.md).

## Planning

```bash
cargo run -p harness-cli --locked -- planning-context --policy examples/planning-policy.json --contract examples/contract.json --routes examples/role-routes.json
cargo run -p harness-cli --locked -- check-plan examples/plan-proposal.json --policy examples/planning-policy.json --contract examples/contract.json --routes examples/role-routes.json --step S02
```

Ví dụ multi-step chỉ preflight. [Trusted Single-Step](docs/TRUSTED_SINGLE_STEP.md) mô tả approval với existing registered run; **không có task intake CLI độc lập, không có dispatch sau approve**. `configs/*.example.toml`, `workflows/sdlc-v1.toml` là target specification, không được CLI tự nạp. Không có model bắt buộc, routing thực tế chưa nối.

## Persistence và an toàn

- `harness migrate --database DB` nâng schema tường minh trên existing DB; backup trước, giữ migration 0001–0009 nguyên bytes. `status`, `native inspect`, `inspect-plan-step` read-only và reject old schema; SQLite có thể dùng WAL sidecars. `demo`/`serve` writer startup có thể migrate theo contract.
- `harness native backup --database DB --output NEW_DB` online backup source read-only, destination mới; không thay backup candidate/artifact đồng bộ. Reconcile chỉ evidence được chứng minh, không tự retry/accept khi outcome unknown.
- Không đưa secret vào plan/routes/logs, không mount control DB/credentials vào workspace. Local owner boundary không phải multi-user security. Không push/merge/deploy nếu chưa có quyền riêng.

**Next:** compiler baseline → V9 native current faults → atomic single-step binding/admission → one restricted live engine + independent verification → patch/repair → multi-step/model → release. Tài liệu cũ và audit history giữ nguyên theo [index](docs/INDEX.md); không tự nâng rubric.
