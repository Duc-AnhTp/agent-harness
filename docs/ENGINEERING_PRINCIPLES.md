# Engineering principles — quy chuẩn bắt buộc của Rust Agent Harness

**Phạm vi:** tất cả source, test, migration, tooling và thay đổi kiến trúc trong repository. `AGENTS.md` và `CLAUDE.md` trỏ tới quy chuẩn này. Tài liệu [kiến trúc](ARCHITECTURE.md) mô tả hiện trạng; [ADR](ADR.md) ghi các ngoại lệ và quyết định. Không coi quy chuẩn là bằng chứng rằng source đã được nghiệm thu. Không dùng nó để nới policy hoặc capability của Harness.

## 1. Mười một nguyên tắc

| Nguyên tắc | Quy tắc áp dụng | Dấu hiệu phải sửa hoặc giải thích khi review |
|---|---|---|
| KISS — Keep It Simple | Ưu tiên kiểu dữ liệu, hàm, enum và composition trực tiếp. Dùng cấu trúc đơn giản nhất vẫn bảo vệ được correctness, security và recovery. | Service locator, generic framework, macro hoặc nhiều tầng chuyển tiếp không thêm hành vi. |
| YAGNI — You Aren't Gonna Need It | Chỉ xây capability có requirement, caller hoặc test được xác định ở vòng hiện tại. Giữ capability chưa triển khai ở trạng thái unsupported, không tạo stub báo thành công. | Thư mục rỗng, plugin framework cho engine chưa cần, microservice/queue/backend mới chỉ để dự phòng. |
| Rule of Three | Khi có hai đoạn tương tự, ưu tiên đọc và so sánh semantics. Khi trường hợp thứ ba xuất hiện, đánh giá abstraction chung; không bắt buộc gộp nếu lý do thay đổi khác nhau. Ngoại lệ: dùng chung invariant về quyền, integrity hoặc security ngay khi cần để tránh bypass. | Trait chỉ vì một đoạn code có thể được mock, helper tổng quát nhiều tham số/flag, hoặc sao chép validation authority vào nhiều nơi. |
| SoC — Separation of Concerns | Domain sở hữu invariant; application điều phối và sở hữu ports; adapter thực hiện IO; protocol sở hữu DTO; composition root lắp ghép. Không để UI gọi đường ghi tắt qua SQL. | SQL, filesystem hoặc OS process trong domain; adapter tự quyết acceptance; business logic trong command parser. |
| SRP — Single Responsibility | Mỗi module/hàm có một nhóm lý do thay đổi. Tách khi có transaction owner, lifecycle hoặc policy khác nhau; không tách vì số dòng thuần túy. | Coordinator chứa protocol decoder, SQL hay process monitor; `mod.rs` chứa cả schema, business mutation và transport. |
| High Cohesion / Low Coupling | Đặt code và test gần capability mà chúng bảo vệ. Đưa dữ liệu qua contract nhỏ, hạn chế `pub`, tránh import xuyên feature/private implementation. | Thay checker phải đổi Builder; recovery phải import quyền spawn; query phụ thuộc command; module chỉ có re-export/wrapper không có lý do. |
| Composition over inheritance | Dùng concrete struct, trait nhỏ và composition tại CLI/controller. Supertrait chỉ là tập capability có caller thực, không kế thừa implementation hoặc tạo hierarchy giả. | Fat interface bắt test double triển khai các method không dùng; trait blanket che quyền; DI container chưa có nhu cầu. |
| DIP — Dependency Inversion | Dependency hướng vào domain/application. Port thuộc caller nghiệp vụ; adapter ngoài lõi triển khai. Giữ OS/vendor type ở adapter khi có contract trung lập khả thi; không đoán trước format cho platform chưa hỗ trợ. | Domain phụ thuộc IO/framework; application biết vendor API, DB query hoặc chi tiết OS không được ghi rõ. |
| CQS — Command Query Separation | Query đọc projection/identity, không cấp claim/permit, ghi usage, thay state hay retry. Command đặt tên hành động rõ và có authority + transaction. Command được trả receipt/projection của chính transaction để giữ atomic ACK; không cần CQRS, bus hoặc DB thứ hai. | `get`/`inspect` ghi dữ liệu nghiệp vụ; `load_lease` tự cấp quyền spawn; đọc trạng thái tự reconcile. |
| Fail Fast | Validate input, scope, policy, capability, budget và identity trước effect. Trả lỗi typed, fail closed khi chứng cứ thiếu. Sau durable effect, giữ unknown/reconcile; không panic, không biến unknown thành zero hoặc retry mù. | `unwrap`/`expect` trên dữ liệu runtime; fallback lén sang sandbox yếu; nuốt lỗi hoặc fabricated success. |
| POLA — Principle of Least Astonishment | Tên, type, default, exit code và side effect phải dự đoán được. Sử dụng cùng thuật ngữ xuyên domain/DB/DTO; không hành vi ẩn. Status/inspect dùng read-only connection và không migrate; migration là command `harness migrate --database <path>` hoặc startup command được mô tả rõ. WAL sidecar có thể được SQLite quản lý; không hứa filesystem hoàn toàn bất biến. | Status tự spawn, `retry` chạy lần nữa khi effect chưa rõ, log lộ secret, thay semantics công khai không migration/release note. |

Các nguyên tắc bổ sung nhau, không dùng làm khẩu hiệu. KISS/YAGNI không phải lý do bỏ guard cần thiết; Rule of Three không áp dụng máy móc cho invariant an toàn. CQS là phân tách ý định hành vi, không buộc mọi command trả `()` hoặc tách DB. Không dùng điểm số chủ quan thay cho hard gates. Bắt buộc [rubric v1](ARCHITECTURE_RUBRIC.md): 33 chỉ báo, evidence theo source, ngưỡng 9.0 tổng/8.5 mỗi nguyên tắc, zero active caps và mandatory gates. Chỉ reviewer độc lập kết luận; thiếu bằng chứng không chốt.

## 2. Bố cục và ownership

Giữ năm Cargo crate; thêm crate/dependency hoặc thay persistence chỉ khi có ADR và chứng minh nhu cầu. Tổ chức **theo hành vi và trách nhiệm thực**, không tạo thư mục `common`, `utils`, `helpers`, `services` chung chung để đẩy code chưa phân loại.

```text
rust-agent-harness/
  AGENTS.md, CLAUDE.md          # quy tắc ngắn + chỉ dẫn quy chuẩn duy nhất
  README.md, IMPLEMENTATION_STATUS.md
  Cargo.toml, Cargo.lock, rust-toolchain.toml
  crates/
    harness-domain/src/         # state, policy, acceptance, ownership; pure
    harness-application/src/
      persistence.rs            # RunReader, registration/Builder/QA/retry ports
      authorization.rs          # principal, policy, authorization
      execution.rs              # engine contract, synthetic dispatch permit
      native_journal.rs         # intent/claim, read, observation, continuation ports
      native_process.rs         # process control/inventory contracts
      native_process/identity.rs # existing Linux identity codec (not cross-OS yet)
      native_run.rs             # fresh-run coordinator and public module surface
      native_run/
        stages.rs              # builder/checker/receipt codec ports
        driver.rs              # durable claim -> spawn -> receipt -> effect/usage
      native_recovery.rs        # NativeInventoryReader + explicit NativeReconciler
      accounting.rs, maintenance.rs, verification.rs, run_executor.rs
    harness-adapters/src/
      sqlite/
        mod.rs                 # SqliteStore composition, admission, primitive SQL guards
        connection.rs         # connection, WAL startup, DB error mapping
        schema.rs             # migration history / FK, forward-only schema
        policy.rs             # policy head / administrative bootstrap
        journal.rs            # transaction-local audit event append
        projection.rs         # read model / lease precondition
        registration.rs, dispatch.rs, verification.rs, recovery.rs
        accounting.rs, maintenance.rs, queries.rs, store.rs
        native.rs, native/     # native journal transactions, continuation, observations
        native_backup.rs, native_inventory.rs
      native_process/         # OS lifecycle, guardian, IO and sandbox
      native_control/         # local transport implementation
      engine_protocol/        # versioned provider decoders
      native_fixture.rs, git_snapshot.rs, checker.rs, live_codex.rs
      process_receipt.rs      # canonical process metadata; encode digest + bytes together
    harness-protocol/src/      # stable command/result DTO, not domain authority
  apps/harness-cli/src/        # parse/validate command; compose and delegate
  migrations/                 # append-only, previously delivered bytes immutable
  configs/, workflows/        # real configuration/definitions only
  fixtures/, examples/        # deterministic inputs, not production substitutes
  scripts/                    # reproducible checks, benchmark, independent oracle
  planning/                   # work items and acceptance dependencies
  docs/                       # design/ADR/principles/roadmap; link to evidence
  .audit/                     # retained source-bound receipts and findings; not runtime code
```

Tree trên chỉ nêu các khu vực liên quan và không là yêu cầu tạo module rỗng. Rust integration tests nằm trong `crates/<crate>/tests/`, unit tests ở module sở hữu invariant. Python checks ở `scripts/`; raw CI/benchmark receipts ở `.audit/`. Không thêm runtime dependency vào test/oracle chỉ để làm xanh gate.

### Boundary rules

- `harness-domain` không phụ thuộc application, adapters, protocol, CLI hoặc external dependency. `harness-application` chỉ phụ thuộc domain. `harness-protocol` không giữ quyền thực thi. `harness-adapters` phụ thuộc domain/application; `harness-cli` compose các crate.
- `RunReader` và `NativeOperationReader` không chứa command. `StateStore` chỉ là supertrait composition dùng bởi hai coordinator hiện tại; không dùng làm dependency của permit, recovery, CLI status hay adapter chuyên biệt. `RetryStore` không thuộc composition fresh-run.
- `NativeDispatchJournal` sở hữu prepare/claim; `NativeObservationWriter` sở hữu observation; `ContinuationStore` sở hữu session grant. `NativeInventoryReader` chỉ có reader và inventory. `NativeReconciler` compose reader này với observation writer và hasher; không có quyền spawn/claim/continuation.
- `ProcessSupervisor` điều khiển process; `ProcessInventory` chỉ quan sát. `NativeBuilderStage`, `NativeCheckerStage`, `ProcessReceiptCodec` là contract riêng. `NativeExecutionDriver` không quyết định workflow accepted, không tạo run, không cấp retry. Coordinator gọi transaction owner hiện có, không ghi SQL.
- SQLite mutation giữ authorization, scope, revision/fence, claim, state, accounting và event trong cùng transaction như contract cũ. Không tách atomic boundary để có file đẹp; không giữ transaction khi engine chạy. Query schema/startup là boundary riêng, không rewrite migration đã giao.
- Hiện `ProcessIdentity` và receipt/recovery format vẫn có Linux-specific debt. Không đưa placeholder Windows/macOS vào core. Chỉ tách model/codec đa OS khi có design, compatibility test cho receipt v1 và conformance cho OS implementation tiếp theo.

## 3. Quy trình sửa code

Trước thay đổi, đọc source hiện tại, invariant, call sites, work item và audit checkpoint. Xác định một mục tiêu có acceptance, trách nhiệm sở hữu, danh sách file, trường hợp lỗi và rollback. Không tự mở thêm tính năng ngoài phạm vi. Nếu refactor thuần, khóa behavior bằng test và so sánh contract/SQL/migration trước sau.

Trong thay đổi:

- Dùng typed ID/state/error hiện có trước khi thêm abstraction. Đặt tên theo nghiệp vụ và tránh alias trùng nghĩa. Chỉ expose `pub` khi có caller ngoài module/crate thật; mặc định private hoặc `pub(super)` phù hợp.
- Tách interface theo capability đang được caller sử dụng, không tách một trait cho mỗi động từ nếu cùng invariant. Composition root có thể truyền cùng implementation vào nhiều port; không nhân đôi state/connection hoặc thêm wrapper forwarding vô ích.
- Giữ test hiện có; thêm positive, negative và cross-transition test đúng boundary. Test double chỉ triển khai capability nó cần. Không dùng test double để chứng minh OS containment, live billing hoặc checker independence.
- Không thay history migration, policy/receipt semantics, public DTO, CLI exit code hoặc retry behavior trong refactor cấu trúc. Nếu cần, tách behavioral change thành slice riêng với migration/ADR và regression.
- Không dọn audit history, file người dùng hoặc source chưa chứng minh dead. Xóa artifact tạm do task tạo; không commit cache/build outputs/secret. Không tự publish, merge hoặc deploy.

## 4. Gate và checklist review

Các gate có sẵn là điều kiện cần, không phải đủ để kết luận tuân thủ mọi nguyên tắc:

```bash
python scripts/check_structure.py
python scripts/check_code_boundaries.py
python scripts/test_code_boundaries.py
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
python scripts/ci.py --output-dir .audit/local-review --with-supply-chain
```

`check_code_boundaries.py` là guard cấu trúc/textual có phạm vi hẹp, không phải parser/compiler Rust hoặc công cụ chứng minh purity. Nó khóa membership và fingerprint chữ ký/default body của 14 port, kiểm tra composition field (kể cả field cùng dòng), cảnh báo direct std I/O trong core và giới hạn caller của StateStore, bảo vệ phân tách startup SQLite và pin SHA-256 của từng migration đã giao. Đây là guard chống drift vô tình; không suy ra semantic purity, không chống được người cố tình sửa cả checker và policy. Negative tests phải đi kèm. Việc đổi danh sách method/port có chủ đích phải ghi lý do, call site, ADR nếu đổi authority, update guard và test cùng diff; không hạ guard để làm xanh CI. `check_structure.py` vẫn là manifest/dependency gate.

Reviewer kiểm 11 câu hỏi trước chốt:

1. Có cách đơn giản hơn mà vẫn đúng và an toàn không (KISS)?
2. Mọi code mới phục vụ caller/requirement hiện có không (YAGNI)?
3. Abstraction chung có bằng chứng lặp semantics hoặc invariant dùng chung không (Rule of Three)?
4. Domain/application/adapter/transport có đúng ranh giới không (SoC)?
5. Module đổi vì một nhóm trách nhiệm và giữ transaction ownership không (SRP)?
6. Có giảm coupling thực sự, tránh wrapper và import ngược không (Cohesion/Coupling)?
7. Có lắp ghép behavior qua contract vừa đủ, không mở thêm quyền không (Composition)?
8. Hướng dependency và abstraction có độc lập implementation trong phạm vi hỗ trợ không (DIP)?
9. Query có không làm effect/mutation nghiệp vụ; command/ACK rõ ràng không (CQS)?
10. Lỗi, unknown, denial, invalid input có được chặn sớm và giữ evidence không (Fail Fast)?
11. Tên, default, behavior, backward compatibility có làm người dùng/caller bất ngờ không (POLA)?

Một thay đổi được `verified` chỉ khi có actual receipt trên đúng source, các gate cần thiết và reviewer kết luận theo evidence. Thiếu toolchain/capability => `blocked` hoặc `implemented_local`, không nâng điểm hoặc chứng nhận production. Cập nhật `IMPLEMENTATION_STATUS.md` và `.audit/REFACTOR_LOOP_STATE.md`. Kiểm tra build và test liên quan trước bước refactor kế tiếp; nếu không chạy được, dừng mở rộng scope và lưu candidate để kiểm tiếp.


## 5. Chính sách bắt buộc cho mọi thay đổi tiếp theo

- Không phát triển feature mới trên baseline còn chưa build/test được. Chốt compiler, regression, fault và performance evidence trước; task refactor phải có contract trước/sau.
- Mọi PR dùng [.github/pull_request_template.md](../.github/pull_request_template.md), trả lời đủ 11 mục bằng chứng cụ thể. Reviewer khác tác giả phải đọc diff thật, kiểm test âm và kiểm mọi thay đổi guard. Tự tick checklist không phải approval.
- Job `architecture` chạy trước `core` và không phụ thuộc Rust; không dùng skip/continue-on-error để bỏ qua lỗi. `core` trên ba OS và `supply-chain` vẫn bắt buộc. Native/live/security/benchmark gates theo profile công bố; release không được chốt nếu còn hard blocker.
- Đổi port đã pin phải nêu caller, invariant, simpler alternative, impact và test, được duyệt riêng; sửa hash chỉ sau review contract. Không dùng digest mismatch như lý do tự sinh lại toàn bộ hash. Migration đã phát hành bất biến tuyệt đối; migration mới append, review và pin entry mới. Giữ LF khi checkout trên Windows.
- Không thêm module, dependency, engine abstraction, service, feature flag hoặc exception dự phòng. Mỗi abstraction mới cần use case hiện tại hoặc safety boundary đã chứng minh; ưu tiên concrete implementation, dùng Rule of Three cho duplication cùng semantics. Không xóa API có lịch sử bền mà chưa đánh giá compatibility.
- Query nghiệp vụ không có hidden mutation hoặc cấp authority. ADR 042–043 đã chuyển Status/Inspect sang đường existing-current-schema chỉ đọc, kiểm RunId trước open và tách backup nguồn read-only; các thay đổi source này còn chờ Rust integration. Không quảng bá CQS tuyệt đối: command startup vẫn có thể migrate theo contract đã công bố, SQLite có thể duy trì WAL sidecars. Kiểm thử denied/invalid input và schema cũ trên binary hiện hành là bắt buộc.
- Các khoản nợ đã ghi nhận (Linux process contract, fixture composition, continuation chưa có live caller, module cohesion) phải được xử lý theo nhu cầu và acceptance; không che bằng wrapper, đổi tên hoặc chấm điểm hình thức.
- **Enforcement bên ngoài repository:** maintainer phải bật ruleset/branch protection cho nhánh chính, yêu cầu PR và ít nhất một approval độc lập, dismiss stale approvals, yêu cầu approval cho thay đổi mới nhất, require status checks trên merge candidate (`architecture`, các job `core` của cả ba OS, `supply-chain`), hạn chế bypass kể cả maintainer/agent. Thay đổi AGENTS/CLAUDE/quy chuẩn/ADR/guard/CI/migration phải được owner có thẩm quyền review. Không đặt CODEOWNERS giả hoặc suy diễn quyền admin; cấu hình cần người quản trị xác nhận trên repo thật.
- **Không có green check nào thay thế review ngữ nghĩa.** KISS/YAGNI/Rule of Three/SRP/cohesion/POLA không thể được chứng minh hoàn toàn bằng grep hoặc hash. CI và guard nằm trong chính PR có thể bị sửa, vì vậy phải có kiểm soát merge độc lập. Khi thiếu approval/evidence, giữ BLOCKED, không tự cấp ngoại lệ hoặc nâng trạng thái production.


**Evidence / POLA (ADR 043–044):** backup hiện hữu là read-only snapshot, không migrate ngầm; migration là command riêng. Receipt encode trả hash và exact bytes cùng lúc. Mỗi CI/benchmark run ghi vào thư mục hoặc tệp mới, giữ log thất bại. Native verification chỉ chạy với Cargo artifact của chính run đó; benchmark thiếu metric trọng yếu không được pass. Không thay đổi scoring anchors để hợp thức hóa evidence.


**Evidence / lifecycle (ADR 047):** Rust-dependent gate cần đúng toolchain đã pin; kiểm chứng lại version trong scorer. Receipt ghi gate đang chạy và giữ output khi timeout. Guardian controlled fixture phải bảo toàn worker exit status và thu hồi descendant đã nhận nuôi trước clean exit; không suy ra sandbox hoặc terminal acceptance từ process-group cleanup.


**CI execution boundary (ADR 048):** construct the concrete gate plan before receipt creation; validate the toolchain pin first. POSIX gate timeout/normal CLI interruption attempts cleanup of the owned, unreaped process group and retains failure/partial output. No claims about escaped groups, forced runner death or Windows process-tree cleanup. Preserve the same mandatory gates and require behavioral evidence.

Native benchmark (ADR 049): exit code alone is not acceptance. Verify the CLI and independent oracle reports for the same run/database and controlled profile, explicit completion/acceptance, migration-source binding and matching fixture accounting; reject ambiguous output or timeout even if exit is zero. Use the same postcondition for warmup, measured-error summaries and overall verification. Retain partial timeout logs and distinguish unconfirmed cleanup. This check complements, never replaces, the independent oracle and Rust behavioral tests.

### Frozen candidate observation (ADR 050)

Independent verification validates the manifest before filesystem IO, bounds resource use, rejects observed file/directory substitution and compares metadata after hashing. A query must not perform candidate mutation or infer that an observed snapshot remains immutable after observation. The Linux component tests run under the existing `benchmark_oracles` gate; other platforms do not inherit Linux evidence. This does not replace the frozen-candidate requirement, sandbox/containment or current-binary native verification.
