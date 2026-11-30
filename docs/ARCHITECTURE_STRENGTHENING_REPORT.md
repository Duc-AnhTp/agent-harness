# Rust Agent Harness — củng cố architecture foundation và rubric v1

**Trạng thái:** BLOCKED — candidate 0.2.1, không phải bản release. Không mở rộng native/live feature. Đánh giá hiện tại là tự kiểm tra của AI thực hiện refactor, chưa phải reviewer độc lập có thẩm quyền.

- Input: `rust-agent-harness-principles-audit-candidate.zip`, SHA-256 `afdb1b1d666aa6bb70fb43b93960291270ae69162f73ef375dd2e95ac3eb7a92`, 8.539/8.539 mục manifest đã xác minh trước sửa.
- Source cuối: `5d9910da029ba9b7bf40bf7da2086fc93ac0ba135ccbbfb126af14ca7d220892`. Source trước/sau CI khớp. Không có Cargo/Rust toolchain trong môi trường hiện tại; không khẳng định biên dịch thành công.
- Giữ năm crate, dependency graph, toàn bộ Cargo manifests, Cargo.lock, toolchain và tám migration. Không đổi version runtime.

## 1. Phạm vi thay đổi

| Khu vực | Thay đổi | Evidence/giới hạn |
|---|---|---|
| Capability | NativeWorkflowStore gồm 7 thao tác workflow; BuilderAbandonmentStore riêng; RunReader và RunDetailReader tách | `crates/harness-application/src/persistence.rs`, `maintenance.rs`, `native_run.rs`; shared VerificationStart::Claim còn tồn tại, native dùng ReserveOnly; không tuyên bố type-level claim isolation tuyệt đối |
| CQS | Status/inspect validate RunId trước IO, open_read_only trả opaque reader; SQLite READ_ONLY và query_only, chỉ current schema; không tự tạo DB/migrate | `apps/harness-cli/src/main.rs`, `native.rs`; `sqlite/connection.rs`, `schema.rs`, `mod.rs`; read-only WAL có thể cần/tạo sidecar, không cam kết thư mục bất biến |
| POLA | Explicit `harness migrate --database <path>`; database cũ cần migrate trước query; command migration là thay đổi có chủ đích | ADR 042; không đổi DTO lịch sử; command write startup khác vẫn giữ hành vi được tài liệu hóa |
| Fail Fast | Validate cả derived fixture IDs trước tạo workspace; từ chối invalid/missing/old/corrupt database ở query boundary | Rust regression mới chưa chạy; 4 Python SQLite probes chỉ chứng minh engine-level |
| SoC | Reconcile orchestration từ CLI về NativeReconciler; controller query dùng reader-only contracts | `native_recovery.rs`, `native_controller.rs` |
| SRP | Native observation còn transaction/state transition; `metering.rs` accounting; `receipt.rs` validation không nhận database | 517 -> 207 dòng observation; 42 exact comparisons gồm migrated functions, store methods và file invariants; không chia nhỏ transaction |
| Governance | 19 pinned port signatures; 39 boundary cases; 33 indicators, 5 hard caps; canonical rubric hash, evidence-bound scorer; PR instructions | `scripts/check_code_boundaries.py`, `scripts/check_architecture_rubric.py`, `configs/architecture_rubric.json`, `docs/ARCHITECTURE_RUBRIC.md` |

`StateStore` giữ composition cho synthetic caller thực sự cần. Không thêm framework DI, generic process identity trước backend thứ hai, hay forwarding service. Các public trait signatures thay đổi có chủ đích; caller nội bộ đã sửa source, external consumer chưa được xác minh. Tách code không thay SQL hoặc atomic transaction, nhưng source equality không thay thế compiled behavior tests.

## 2. Kiểm chứng thực tế

CI: `.audit/architecture-strengthening/final-ci/results.json` (exit 1, 23 passed / 8 unavailable / 0 failed; 31 gate được yêu cầu). 278 test Python/SQLite thực chạy và đạt, bao gồm 39 boundary tests, 22 rubric tests, 4 SQLite read-only probes. 42/42 kiểm tra bảo toàn source chọn lọc: `.audit/architecture-strengthening/source-preservation.json`. Guard có giới hạn phân tích tĩnh, không phải Rust compiler. 8 gate không khả dụng do thiếu toolchain: build, format, clippy, tests, contract, engines, third_party_notices, supply_chain. Bốn gate native foundation chưa được chạy: native_fixture_capability, native_oracle_negative, native_fault_matrix, native_controller_conformance. Tổng 23/35 gate foundation có receipt passed. Không tính unavailable hoặc not run là pass. Historical Rust, guardian integration, 32 fault cases, live capability, remote CI và benchmark receipts không áp dụng cho source mới. Benchmark lịch sử không đạt <=3%; chưa đo lại.

## 3. Rubric và điểm hiện tại

33 chỉ báo, 11 nguyên tắc ngang trọng số; mỗi nguyên tắc 4+3+3 điểm. pass=1, partial=.5 chỉ legacy debt có owner/exit, fail=0, unverified=[0,1]. Tổng >=9, từng nguyên tắc >=8,5, không confirmed fail/unknown/hard cap/new debt, mọi mandatory gate passed. Ngưỡng do AI đề xuất để áp dụng foundation, không thay release rubric. Các điểm bên dưới là khoảng của rubric, không phải khoảng tin cậy thống kê hay điểm chính thức.

| Nguyên tắc | Lower | Upper | Mục tiêu |
|---|---:|---:|---:|
| KISS | 5 | 8 | 8,5 |
| YAGNI | 5 | 8 | 8,5 |
| Rule of Three | 7 | 10 | 8,5 |
| SoC | 5,5 | 8,5 | 8,5 |
| SRP | 5 | 8 | 8,5 |
| High Cohesion / Low Coupling | 5,5 | 8,5 | 8,5 |
| Composition | 4 | 10 | 8,5 |
| DIP | 5,5 | 8,5 | 8,5 |
| CQS | 3 | 10 | 8,5 |
| Fail Fast | 0 | 10 | 8,5 |
| POLA | 0 | 10 | 8,5 |

10 pass, 6 partial legacy debt, 17 unverified; không có confirmed fail hoặc active hard cap trong self-review giới hạn này. **Điểm tổng khả dĩ 4,1364–9,0455/10; score=null; BLOCKED.** Các chỉ báo unknown không đồng nghĩa lỗi. KISS, YAGNI và SRP có upper 8/10 do nợ thực sự; kể cả toàn bộ unknown được pass thì vẫn chưa đạt ngưỡng từng nguyên tắc nếu giữ các nợ này. Không so sánh trực tiếp với điểm SOLID trước (khác rubric, scope và evidence).

Phiếu 33 chỉ báo, lý do và SHA của evidence: `.audit/architecture-strengthening/architecture-review.json`. Kết quả scorer: `architecture-score.json`; CLI exit 1 vì blocked, không phải lỗi tính điểm. Scorer kiểm file/receipt/hash/gate completeness; không tự chứng thực reviewer, nội dung ngữ nghĩa hay chữ ký. Không được dùng điểm để merge tự động.

## 4. Nợ kiến trúc và exit criteria

| ID | Owner module | Điều kiện đóng |
|---|---|---|
| AD-01 | native execution / transport | Tối ưu encoding có test equality; phân trách nhiệm transport khi có compiled contract |
| AD-02 | continuation | Có caller resume thật và acceptance hoặc reviewed decommission giữ history; không thêm speculative feature |
| AD-03 | CLI/application | Chỉ di chuyển domain transitions thực sự; composition/provisioning tường minh ở CLI |
| AD-04 | native transport / fixture | Tách authentication/framing và fixture responsibilities dựa trên behavioral tests |
| AD-05 | fixture / composition | Production builder/checker độc lập, quyền theo caller; không thêm wrapper hình thức |
| AD-06 | process contract | Backend thứ hai thật và versioned neutral identity, không rewrite receipt cũ |

## 5. Thực thi kiểm soát về sau

```sh
python scripts/ci.py --output-dir .audit/next/core --with-supply-chain
python scripts/ci.py --output-dir .audit/next/native --native-only --with-native-fixtures
python scripts/check_architecture_rubric.py --template > .audit/next/architecture-review.json
# Reviewer fills actual evidence and all 33 ratings before scoring.
python scripts/check_architecture_rubric.py --assessment .audit/next/architecture-review.json
```

Architecture job kiểm rubric definition và negative tests ngay cả khi không có Rust. Review source/diff và hash receipts, không dùng log lịch sử làm evidence mới. PR phải review toàn bộ 11 nguyên tắc; changes to rubric, CI, guard, migrations and instructions require separate scrutiny. External repository owner must set ruleset: required checks, no direct push/bypass, stale approval dismissal, authorized independent reviewers. Chưa có repository/admin access để thực thi ruleset. `eligible_for_external_review_only` không đồng nghĩa merge approved. No score or release promotion without actual evidence.

## 6. Next checkpoint

1. Chốt toolchain đã pin 1.100.0; chạy fmt/build/Clippy/Rust tests trên source này; sửa mọi compile/regression issue, không hạ assertion. Thay source thì chấm lại.
2. Chạy regression CQS bằng binary thật (old/current/missing/corrupt DB; invalid ID; no mutation), IR probes và đủ 32 native faults. Chứng minh atomic ownership/receipt/accounting, guardian integration và transport.
3. Chỉ khi có compiled baseline, xử lý AD-01–06 theo actual need; không thêm generic framework. Hoàn tất paired benchmark <=3% từng critical metric, giữ raw data.
4. Cấu hình remote protection và CI cùng commit ba OS; independent authorized reviewer chấm lại đúng rubric. No production/live enablement; release còn các gate isolation, engine, provider accounting, continuation, recovery, performance, cross-platform như kế hoạch trước.

**Round 1 / Phase 4 vẫn BLOCKED. production_accepted=false, merge_approved=false.**
