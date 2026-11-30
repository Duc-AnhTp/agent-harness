# Kiểm định độc lập 11 nguyên tắc kiến trúc — Rust Agent Harness

**Đối tượng:** architecture-foundation-candidate v0.2.1. **Kết luận:** chưa nghiệm thu nền tảng; giữ Round 1/Pha 4 BLOCKED. Đã gia cố tooling/governance, không đổi Rust runtime. Không có chứng nhận của reviewer người thật bên thứ ba; đây là một lượt audit source và negative probes riêng, không dùng điểm tự chấm của lượt trước làm tiêu chí.

## 1. Định danh và thực nghiệm

- ZIP SHA-256 `b9805e57aabd3da8e653bef66d010c6132c26aa47dad26d6e69d37c6e1b65e8e`; 8467/8467 file hashes khớp. Input source fingerprint `d51f48aa50ab5540b12a8304b97d764567c3c598afc8501be3c20c2157ede617` khớp receipt cũ. Kiểm toàn bộ source tree, tập trung domain/application, SQLite, composition root, OS, verification và tooling. 71 file Rust trong `src` (14.778 dòng vật lý, gồm comment/test); số dòng không dùng làm ngưỡng SRP.
- Chạy lại CI trên ZIP nguyên bản: 20 passed / 8 unavailable / 0 failed; 226 Python/SQLite tests. Negative probes mới chạy trên bản sao cô lập, không sửa input ZIP.
- Sau gia cố: 20 passed / 8 unavailable / 0 failed; 242 unittest cases đạt. `source_before_sha256 == source_after_sha256 == a09bb429995470d1eb6f0ff079a54b9ecc66e7e6d008aa883f52ece6028bc60e`. 29 boundary tests (1 positive, 28 negative), tăng 15; CI evidence 5 test, tăng 1; 22 manifest guards. Không test nào được xóa/hạ assertion. Guardian component 6 tests và lifecycle v8 15 tests vẫn đạt. Fault plan 3 tests chỉ kiểm projection/plan, không phải 32 native crash executions.
- Các gate unavailable: build, fmt, Clippy, Rust workspace tests, contract CLI, engine catalog, notices, cargo-deny. `cargo`/`rustc` không có trong PATH, không tìm thấy toolchain tại các vị trí đã kiểm; DNS distribution không trả địa chỉ. Không run remote CI, native binary, live engine, sandbox, allocator hoặc benchmark mới. Không coi receipt lịch sử là hiện hành; regression ≤3% vẫn chưa đạt từ trước. Toàn bộ 106 file thuộc nhóm Rust/migration/Cargo/toolchain đã kiểm hash không đổi. Không thêm crate/dependency/migration.
- Receipts: `.audit/independent-principles-audit/baseline-ci/`, `final-ci/`, `baseline-guard-probes.json`, `probe-comparison.json`, `summary.json`. CI exit 1 do unavailable là đúng fail-closed, không gọi full gate pass.

## 2. Đánh giá từng nguyên tắc (không chấm điểm hình thức)

| Nguyên tắc | Nhận định trên source hiện tại | Căn cứ và giới hạn / action |
|---|---|---|
| KISS | Tốt trong lựa chọn cấu trúc; chưa chốt | Năm crate, một SQLite, không DI framework/CQRS/broker. Driver private deps (`application/native_run/driver.rs:16–39`) giảm orchestration. `ProcessReceiptCodec` có hai method serialize/hash cùng receipt (`adapters/checker.rs:193–203`, `native_fixture.rs:348–354`, driver:140–141); xem hợp nhất thành receipt value khi có correctness/profiling evidence, không refactor chỉ vì hai calls. |
| YAGNI | Có khoản nợ có kiểm soát | `ContinuationStore` (`native_journal.rs:280–294`) có SQLite implementation và Rust integration tests, chưa có production caller trong `apps` hay application use case thực. Không suy diễn dead code vì có schema/history; không mở rộng trước khi live resume có acceptance. Ba engine offline cố định chưa cần plugin framework. |
| Rule of Three | Phù hợp hướng hiện tại; review bắt buộc | StateStore chia theo capability, không tách trait mỗi method; Builder/Checker/Inventory tách vì authority, không vì số lần lặp. Không ép hợp nhất synthetic/native vì lifecycle khác. Chỉ dùng chung invariant khi có lý do; hai source-binding implementations cố ý độc lập vì oracle phải tự kiểm. |
| SoC | Đạt ở manifest/lớp lõi; còn boundary debt | `check_structure` 22 tests pass, `domain/src/lib.rs` và `application/src/lib.rs` forbid unsafe; adapter giữ SQL/process; CLI compose. `apps/harness-cli/src/native.rs:359–420` vẫn phối hợp command reconcile và query bằng boolean; nên chuyển command policy/orchestration về application sau baseline. Không coi việc có trait là isolation OS. |
| SRP | Cải thiện, chưa đồng nhất | `NativeRunExecutor` 303 dòng và driver riêng; `sqlite/mod.rs` 129 dòng, connection/schema/policy tách. `sqlite/native/observations.rs:68–252,253–419,420+` chứa observation transitions, metering và receipt validation; `native_control/linux.rs:107–359,360–552` gộp lock/transport/auth/framing. Chỉ tách pure validator/transport helpers khi có test, giữ transaction boundary. `NativeFixture` triển khai ba port và dùng shared state (49–63,198–354); fixture hữu ích nhưng không chứng minh isolation. |
| High Cohesion / Low Coupling | Còn coupling cụ thể | `StateStore` là composition 16 methods; native coordinator dùng 7 method khác nhau (native_run.rs:103–283,292–302), không dùng claim_dispatch/record_failure và các lease inspect; `MaintenanceStore` (maintenance.rs:23–42) còn synthetic settlement không cần cho native (`native_run.rs:124–131`). Giảm capability đúng caller, không tạo wrapper chỉ để đẹp. Guard mới chặn StateStore lan sang caller lõi khác. |
| Composition | Tốt ở port design, hạn chế ở implementation | `StateStore` method-free, RetryStore tách (persistence.rs:341–359); `NativeRunExecutor` nhận builder/checker riêng. CLI fixture truyền cùng `&stages` cho cả builder/checker/codec (`apps/harness-cli/src/native.rs:314–326`) — hợp lý cho fixture tin cậy, chưa chứng minh độc lập capability/runtime. Trước live cần composition với profile/checker/credential boundary thật. |
| DIP | Đạt dependency direction; chưa OS-neutral | Domain std-only, application chỉ domain; `native_process/identity.rs:1–55` dùng boot_id/pid_namespace/group; `native_process.rs:150–155`, `driver.rs:147–154`, `native_recovery.rs:44–70` biết Linux semantics/profile strings. Đây là debt đã công bố; không xây generic OS framework trước implementation thứ hai. Đổi contract phải giữ receipt v1 và conformance. |
| CQS | Đạt phân tách port; chưa đạt read-only CLI nghiêm ngặt | `NativeInventoryReader` chỉ reader/inventory; `NativeReconciler` writer riêng (`native_recovery.rs:30–129`). Nhưng `main.rs:114–120`, `native.rs:359–372` dùng `SqliteStore::open`, chạy `ensure_schema` (`sqlite/mod.rs:58–91`, schema.rs:19–55). Schema v7 có thể migrate khi gọi status; RunId parse sau open. Đây là đường side effect có thật từ source, chưa chạy binary trên candidate này. Cần existing-current-schema read-only hoặc explicit migrate, validate ID trước open; test user_version/business state/bytes không đổi khi denied. Không được quảng bá query read-only vật lý cho tới khi đạt. |
| Fail Fast | Nhiều guard đúng; còn fail-fast gap | `native_run.rs:73–110` authorize/capability trước registration; `driver.rs:59–83` intent/claim trước spawn, `121–157` binding/teardown/output checks, unknown giữ quarantine. SQL v8 tests pass. Khoảng trống input validation ở CLI nêu trên; `native_fixture.rs:96–125` provision disposable workspace trước native intent (đã authorize/reserve), phải mô tả scope provisioning và test cleanup khi crash trước intent, không nhầm với được phép dispatch sớm. Integrated Rust faults chưa xác minh. |
| POLA | Khá về trạng thái, còn cần làm rõ side effect | Fixture ghi rõ không live/security isolation; unsupported không success, unknown không retry. Query mở DB có thể migrate, status/reconcile chung `inventory(..., bool)`; phải làm rõ command và query. `NativeRunResult.native_complete` không đồng nghĩa accepted (native_run.rs:285–289); CLI có separate accepted flag. Không đổi CLI/receipt/migration semantics âm thầm. |

`application/` = `crates/harness-application/src/`; `adapters/` = `crates/harness-adapters/src/`; domain tương ứng `crates/harness-domain/src/`. Line refs là source Rust đầu vào, không đổi trong đợt này. Đánh giá không xác nhận một lỗi runtime mới trừ trường hợp guard bypass được probe; CQS side effect là phân tích tĩnh, không phải repro bằng binary mới.

## 3. Audit guard: kết quả mutation trước/sau

| Probe | Guard cũ | Guard sau sửa |
|---|---|---|
| Thêm method trên cùng dòng `load_native` | Lọt | Reject |
| Đổi return query sang NativeDispatchPermit | Lọt | Reject |
| Gắn observation writer cùng dòng trong inventory reader | Lọt | Reject |
| Thêm StateStore vào authorization caller | Lọt | Reject |
| Direct `std::fs` trong domain (không đổi Cargo.toml) | Lọt | Reject |
| Sửa bytes migration 0001 | Lọt | Reject |

Đây là mutation của từng bản sao, không có nghĩa source thật chứa method/IO đó. Guard cũ kiểm membership theo dòng, field names và crate manifests; không phải compiler. Cả 6 case được tái kiểm bằng negative unittest trên guard mới. Những biến thể khác được test gồm ProcessInventory mặc định Stopped, grouped std import, migration chưa review, CRLF checkout, mất job/skip/ignore lỗi và thiếu nguyên tắc trong PR template. Không thử compile mutation; guard được kỳ vọng phát hiện drift ngay trước compiler.

## 4. Governance thay đổi cụ thể

- Gia cố `scripts/check_code_boundaries.py`: khóa 14 signatures/default body bằng SHA-256 normalized, kiểm toàn bộ composition field, cảnh báo direct std I/O core, giới hạn StateStore caller, pin bytes 8 migrations. Pin không thay thế reviewer; normalization bỏ whitespace/full-line comments, không parse macro/alias/AST, không chứng minh semantics và không nhằm chống attacker sửa chính guard. Không tự regenerate pin để qua gate; migration cũ không được đổi.
- `.gitattributes`: LF cho `migrations/*.sql`, tránh Git checkout Windows làm đổi digest. Chưa thử checkout Windows. Thêm `.github/pull_request_template.md` với đủ 11 câu, actual evidence, rollback và reviewer độc lập.
- `.github/workflows/ci.yml`: job `architecture` độc lập Rust, chạy 4 check/test, `core` phụ thuộc job đó. Không bỏ qua fail; remote workflow chưa chạy. CI/oracle fingerprint mở rộng `.cargo`, `.gitattributes`, `build.rs`, `rust-toolchain`, ADR và architecture. 5 test evidence (gồm mutation inputs), hai implementation cho digest khớp.
- AGENTS.md/CLAUDE.md trỏ quy chuẩn duy nhất, ADR 041, quy trình PR và merge. Không thêm crate/service/engine abstraction. Không thay runtime source để tránh uncompiled debt.

**Điểm giới hạn của chính governance:** textual guard có thể có false positives/negatives, normalization không bảo toàn mọi semantics, PR có thể sửa script/CI và hash cùng lúc. Không có bảo đảm tuyệt đối tất cả code tương lai tuân thủ chỉ nhờ file. Cần bắt buộc repository ruleset/branch protection trên repo thật: require PR, ít nhất một reviewer không phải author, dismiss stale approvals, review latest changes, require architecture + core 3 OS + supply-chain checks (native/release gates theo scope), không cho agent bypass, maintainer owner review guard/policy changes. Không tạo CODEOWNERS với username giả; chưa có repo/admin ID hoặc bằng chứng cấu hình remote. Không approve dựa trên checklist tự tick. Chưa thể tuyên bố cơ chế merge enforcement đã bật.

## 5. Thứ tự khắc phục trước khi phát triển feature

| ID | Priority | Slice / exit evidence |
|---|---|---|
| AR-01 | P0 | Biên dịch đúng candidate Rust pin; fmt/clippy/all workspace tests; chạy lại IR probes, 32 actual native fault cases, restore/backup và benchmark. Mọi fail được sửa và giữ log; no new feature while blocked. |
| AR-02 | P1 | CQS/POLA/Fail Fast: tách open/migrate khỏi query, validate IDs trước IO; existing-current DB read-only path. Test DB v7/invalid ID/denied query không đổi version, business state; test command migration explicit. Không đổi CLI semantics ngoài ADR/test. |
| AR-03 | P1 | Capability: thay native coordinator dependency bằng composition thực cần hoặc narrow abandonment capability, tách khi có caller/test; không chia một trait/method hoặc wrapper. Kiểm negative compilation / behavioral contract và không tăng authority. |
| AR-04 | P1 | Tách fixture production composition khi đưa engine/checker thật; kiểm độc lập snapshot/evidence/credential; chuẩn hóa OS identity/teardown chỉ khi có implementation thật thứ hai, migration/receipt compatibility. Không bật live trước security. |
| AR-05 | P2 | Tách receipt validation/accounting pure logic và transport auth/framing có behavior tests; giữ atomic persistence, không áp line-count threshold. Chưa mở rộng continuation; giữ lịch sử durable. |
| AR-06 | P0 merge | Maintainer thiết lập ruleset và chạy CI 3 OS trên cùng merge candidate. Reviewer độc lập đối chiếu 11 mục và evidence, không tự sửa checklist thành approve. |

**Adjudication:** kiến trúc tốt hơn và guard chặt hơn, nhưng codebase chưa hoàn toàn tuân thủ 11 nguyên tắc trong mọi hành vi. Không nâng hard caps, không chuyển Round 2, không mở thêm feature. Kiên quyết với nguyên tắc/invariant, không kiên quyết ép thêm pattern. Chỉ chốt khi có compiler/native/benchmark evidence trên source cuối và review độc lập có thẩm quyền.
