# Bảo mật, tác động bên ngoài và phục hồi

> **Cập nhật ADR 057 — 30/11/2026.** V9 extends authority with immutable current-policy role routes and approved plans. Legacy start/attempt triggers block approved task versions; no exemption or plan dispatch yet. Local-owner CLI/DB paths are trusted, not a multi-user auth boundary. Plan handoff carries no credentials/permit. See threat model and atomic admission/recovery design in [ARCHITECTURE_HANDOVER](ARCHITECTURE_HANDOVER.md). No source security certification; old recovery data is historical.

## Native implementation hiện hành

Native journal giữ riêng process/effect/usage; unknown không được tự retry. Identity Linux gồm boot ID, PID namespace inode, start ticks và process group; khác namespace hoặc thiếu identity thì giữ Unknown. Inventory chỉ xác nhận phần process mà nó quan sát được. ReconciledStopped không thay receipt exit đã mất và không tự cho phép terminal/acceptance. Receipt redacted với preimage/hash nằm trong immutable artifacts; thiếu/corrupt bytes làm oracle từ chối.

Controlled fixture là trusted code chạy trong owned process group; không chịu được malicious setsid/escape như sandbox. Restricted backend dùng bubblewrap nhưng capability probe bị môi trường từ chối. Local controller có HMAC challenge, SO_PEERCRED, private token và singleton lock; socket integration chưa chạy được vì AF_UNIX bị cấm. Không suy unit tests thành security certification. Xem [báo cáo hiện hành](NATIVE_E2E_IMPLEMENTATION_REPORT.md).

## Lịch sử foundation và thiết kế bổ sung


**Compiled continuation (0006):** usage arithmetic, counter baseline và observed budget được bảo vệ bởi schema; lịch sử không nhất quán làm migration rollback. AccountingStore là trusted internal port, không cấp quyền execute hoặc chứng minh billing cuối phiên. Bounded admission giữ slot đến khi DB operation kết thúc, kể cả caller mất ACK. Các bảo đảm local này đã có Rust/SQLite tests; xem [review hiện hành](ROUND1_COMPILED_REVIEW.md). Claimed unknown, process termination và authority để retry native vẫn chưa được giải quyết.

**Round 1 continuation:** a QA lease is not a checker execution permit. Migration 0004 enforces one claim, protects active QA revision, and permits zero-effect abandonment only before claim. A policy rotation before claim blocks dispatch; after claim, a stale policy cannot commit a final decision. Automatic usage-session transfer to a different attempt is denied pending verified continuation. Claimed unknown outcomes still require a future explicit reconciliation transaction.

**Round 1 maintenance continuation (0005):** `MaintenanceStore::abandon_unclaimed_builder` may atomically record a no-effect failure and settle zero only before any durable claim, under the current project owner and epoch. Retry remains a separate explicit acknowledgement. `settle_synthetic_terminal_usage` records a manual owner attestation only for known-terminal synthetic execution on a quiescent run, preserving historical execution/decision records and the observed-usage lower bound. This is not a verified native billing receipt; no external transport exposes these commands. A claimed unknown process still needs actual termination, workspace and effect reconciliation.

**S1.1 addendum:** lease reload chỉ quan sát ownership; `inspect_dispatch` phân biệt Reserved/Claimed, claim không chứng minh process đã start/stop. `DispatchPermit` move-only sau claim atomically committed; native dispatch bị tắt vì chưa có supervisor xác thực sandbox. Policy rotation trước claim từ chối; final QA decision theo policy cũ bị chặn. Unknown phải reconcile; known no-effect retry cần operator acknowledgement và giữ budget/epoch. Dùng DB backup và migration runner, không sửa state bằng SQL để force retry. Xem [S1.1 review](S1_1_REVIEW.md).


Ngày thiết kế: **28/11/2026**. Đây là **kiến trúc mục tiêu**, không phải tuyên bố các bảo đảm dưới đây đã được hiện thực hoặc kiểm thử trong bộ khung. Xem thêm [ENGINE_SPEC.md](ENGINE_SPEC.md).

## Phần đã có ở S1

Policy repository và grant riêng tư đã hiện thực cho project/owner/engine/budget/boundary; transaction kiểm lại policy trước dispatch intent. Không còn client-supplied Policy trong run request. SQLite store dùng canonical contract hash, scope/invocation checks, artifact rehash và atomic verification commit. Store bật foreign_keys, recursive_triggers, WAL và synchronous FULL trên từng connection. Grant/receipt là barrier trong Rust control plane, không phải proof OS sandbox hay authentication của process ngoài.

Chưa có role/action policy engine đầy đủ, HTTP/MCP auth, process supervisor, credential broker, Git/deploy executor, approval dispatcher hoặc automatic reconciliation. Tables operation/outbox/approval mới có integrity constraints; chưa tạo bảo đảm external effects từ sự tồn tại của schema. Mất response của `spawn_blocking` transaction có thể xảy ra sau commit: phải reload run/candidate/decision trước retry; drop future không hủy transaction đã bắt đầu.

Gate trước commit là quyết định dự kiến. Chỉ sau `commit_verification` thành công mới công bố persisted acceptance. Collector demo và candidate source còn synthetic; digest được tính từ bytes thật nhưng không chứng minh repository/checker thật đã chạy. Artifact bytes ở S1 được lưu trong cùng SQLite transaction; object/file artifact store và retention là bước tiếp theo.

## 1. Mô hình tin cậy và mức bảo đảm

Control plane giữ policy, acceptance contract, approval, state và credentials của broker. Execution plane chạy agent, candidate, build, test và dependency. Dữ liệu repository, issue, prompt nhập ngoài và output agent là đầu vào chưa tin cậy; không được tự thay policy.

Hai chế độ cần công bố rõ:

| Chế độ | Bảo đảm mục tiêu |
|---|---|
| `native-owner` | Thuận tiện với CLI đăng nhập sẵn; chạy quyền người dùng, chủ yếu bảo vệ bằng quy ước và kiểm tra ứng dụng |
| `sandboxed` | Backend thực thi giới hạn quyền bằng OS/container/VM, xác minh khả năng trước dispatch |

**Thư mục riêng, file read-only hoặc process riêng không cô lập trusted state khỏi mã chạy cùng UID với quyền tương đương.** Worktree chỉ cách ly thay đổi nguồn; không phải security boundary. Nếu người dùng chọn native-owner, UI/report phải ghi mức bảo đảm thấp hơn. Policy yêu cầu cách ly nghiêm ngặt thì không được âm thầm hạ xuống native-owner.

Sandbox phải bao toàn cây process: coding CLI, shell, build script, test, package lifecycle, hooks, MCP và ứng dụng thử nghiệm. Claude sandbox tích hợp chỉ bao shell và children, không bao mọi file tool/MCP/hook; native Windows không có sandbox tích hợp [S1]. Vì vậy backend ngoài vẫn có vai trò riêng.

## 2. Process supervision và credentials

Windows dùng Job Objects để quản lý nhóm process; Unix dùng process group/session và cơ chế backend tương ứng. Đây là **quản lý vòng đời**, không tự tạo sandbox. Microsoft cũng tách security limits của process khỏi Job Objects [S2]. Phải kiểm tra breakaway, detached children và orphan cleanup; không báo cancelled chỉ vì gửi tín hiệu.

Worker không được mount toàn bộ home, keyring, Docker socket hoặc trusted state mặc định. Quyền đọc/ghi/network được cấp theo task, role, engine và backend. Test không chạy dưới identity của controller chỉ vì test do agent tạo ra.

Với CLI local, để engine dùng đăng nhập chính thức đang có; Harness không đọc token rồi đưa vào prompt. Chế độ isolated có thể cần auth profile riêng hoặc API key chính thức. Secret broker chỉ cấp credential cần thiết, thời hạn ngắn nếu provider hỗ trợ; không lưu secret trong SQLite, artifact hay handoff. Agy có keyring và API-key configuration riêng [S3].

Không tự sao chép OAuth credential sang remote worker. Model-network access khác GitHub/deploy access: Builder không cần token merge hoặc production secret. Logs redact trước khi lưu và trước khi phát tới TUI/Web/MCP.

## 3. Policy và approval phải gắn đúng thao tác

Quyết định có ba dạng `Allow`, `Deny`, `RequireApproval`. Deny bắt buộc ở cấp tổ chức/project không bị role, engine hay workflow ghi đè. Nguồn repository chỉ được đề xuất thay đổi; cập nhật policy cần principal được phép và revision mới.

Một action request bất biến gồm:

```text
operation_id, principal_id, project_id, action_type
target_resource, normalized_arguments_digest
candidate_digest, contract_digest, expected_head, expected_base?
policy_version, approval_revision, credential_profile_ref
expires_at, revocation_epoch, idempotency_key
```

Approval lưu toàn bộ binding trên, người duyệt và quyết định. Không dùng Boolean `approved=true` chung cho task. Push một branch, merge một PR và deploy một image là ba quyền khác nhau.

TUI, Web và MCP gửi command vào cùng application service. Service xác thực principal, quyền project, expected revision và binding; UI không ghi DB trực tiếp. API request phải có command identity để deduplicate. Localhost không mặc nhiên là trusted principal; server vẫn cần xác thực và hạn chế origin.

Trước dispatch, broker kiểm lại expiry, revocation, policy revision, candidate và remote head. Nếu candidate đổi khi người dùng đang duyệt, approval cũ hết hiệu lực; API trả conflict với trạng thái mới. Không chuyển approval qua attempt khác chỉ vì tên task giống nhau.

Revocation chặn thao tác chưa gửi. Thao tác đã được dịch vụ ngoài tiếp nhận có thể cần đối soát hoặc compensation; không hứa thu hồi được bằng thay một cờ local.

## 4. Persistence và ranh giới transaction

MVP có một controller sở hữu SQLite, một hàng ghi tuần tự và nhiều task I/O bất đồng bộ. SQLite chỉ hỗ trợ một write transaction đồng thời [S4]. TUI/Web đọc projection; workers gửi kết quả qua API, không mở DB chia sẻ.

Trong **một transaction trước I/O**, controller:

1. Kiểm tra expected task revision và lease epoch.
2. Cập nhật trạng thái hợp lệ.
3. Append event có sequence duy nhất.
4. Tạo operation/outbox intent bất biến.
5. Reserve budget và ghi approval binding cần thiết.
6. Commit; sau đó dispatcher mới thực hiện I/O.

Không giữ transaction trong lúc gọi LLM, chạy test hay chờ GitHub. Dispatcher claim operation bằng transaction riêng; ACK cập nhật operation, state, event và budget settlement cùng transaction. Unique constraints chống hai command tạo cùng logical operation.

WAL dùng trên ổ local; không đặt SQLite WAL trên network filesystem rồi cho distributed workers cùng truy cập [S5]. Backup dùng cơ chế snapshot nhất quán; quy định sync/durability, migration và restore drill phải được kiểm thử trên filesystem hỗ trợ. File artifact được ghi tạm, finalize rồi đăng ký digest; orphan artifact được dọn theo retention.

## 5. Không có exactly-once tự động

Transaction SQLite không bao Git, filesystem và API bên ngoài. Outbox bảo đảm ý định được giữ, không bảo đảm tác động ngoài chỉ xảy ra một lần. Retry có thể lặp side effect; mất acknowledgement là kết quả chưa biết [S6].

Operation lifecycle đề xuất:

```text
Prepared → Dispatched → Confirmed
                    → FailedKnown
                    → OutcomeUnknown → Reconciled | NeedsReview
```

`FailedKnown` chỉ dùng khi có bằng chứng thao tác chưa áp dụng hoặc bị từ chối rõ ràng. Timeout sau gửi request không đủ kết luận thất bại. Khi `OutcomeUnknown`, không chạy lại thao tác phá hủy, merge hoặc deploy trước đối soát.

Idempotency key được lưu trước lần gửi đầu và tái sử dụng khi retry; chỉ có tác dụng chống lặp nếu bên nhận thực thi semantics tương ứng. Nếu API không hỗ trợ, dùng resource identity, precondition và truy vấn trạng thái; vẫn giữ nhánh xử lý ambiguity.

## 6. Leases, fencing và stale workers

Mỗi assignment có lease và epoch tăng đơn điệu. Heartbeat kéo dài lease; mọi kết quả, evidence registration và operation request phải mang epoch. Controller từ chối write từ epoch cũ bằng compare-and-swap.

**Fencing trong DB không ngăn process cũ sửa filesystem hay gọi API trực tiếp.** Muốn giới hạn đó, phải khóa execution boundary, giữ credential bên broker và không cho worker tự thực hiện external mutation. Remote service không kiểm fencing token thì token không tạo bảo đảm tại service đó.

Khi mất heartbeat: đánh dấu suspected; ngừng cấp việc xung đột; yêu cầu backend dừng process; xác minh workspace trước khi cấp lại. Không thể xác nhận dừng thì quarantine workspace và dùng snapshot mới. Stale worker chỉ có thể trả dữ liệu bị từ chối, không được tái chiếm quyền.

Budget không reset sau restart/failover. Reservation chưa quyết toán giữ trạng thái chưa rõ tới khi đối soát usage hoặc áp dụng quy tắc bảo thủ đã định.

## 7. Git và deploy qua broker

Builder tạo candidate trong worktree, không nắm quyền merge/deploy. Broker bên control plane thực hiện commit/push/PR/merge/deploy theo policy, sau khi kiểm evidence và identity. Native-owner vẫn không có cách ly bảo mật mạnh nếu cùng người dùng có thể truy cập credential của broker.

Broker không được tin `.git`, hooks hoặc configuration do worker/repository kiểm soát. Dùng repository metadata/config do broker sở hữu; vô hiệu hóa hooks không được duyệt, chỉ cho phép filters, credential helpers, pager, fsmonitor, SSH command và transport/URL đã kiểm soát. `git push` có thể chạy `pre-push`; truyền argv đúng chưa loại bỏ code execution từ cấu hình Git. Hooks của dự án cần thiết cho kiểm chứng phải chạy trong execution boundary, không có delivery credentials. Có fault test cho hook/filter cố đọc token hoặc ghi trusted state. Nguồn: [Git hooks](https://git-scm.com/docs/githooks), [Git configuration](https://git-scm.com/docs/git-config).

Tương tự, broker deploy ưu tiên API/provider operation trên artifact digest. Không chạy deployment script do Builder sửa trong chính môi trường giữ quyền control-plane; script cần thiết phải thuộc workflow đã duyệt và môi trường giới hạn với credential scope riêng.

Merge gắn PR identity, expected head, base, checks và acceptance manifest. Nếu head/base thay đổi cần kiểm lại phạm vi ảnh hưởng; không dùng kết quả CI của commit cũ. Deploy gắn artifact digest, environment, release manifest và approval; không deploy mutable tag vừa bị thay.

Nhiều repository dùng release set chứa từng commit và compatibility evidence. Merge riêng lẻ không phải transaction toàn dự án. Có checkpoint từng repo, thứ tự tương thích và recovery/compensation cụ thể; không tự force-reset để giả lập rollback.

## 8. Trình tự recovery

Sau khởi động, controller nhận ownership, đọc operation chưa kết thúc và kiểm process/backend inventory. Đối chiếu task revision, worktree, candidate, remote resources, budget và approval trước khi resume.

Chỉ resume native session khi engine/auth/project/worktree còn khớp; session resume không thay workflow recovery. Evidence chỉ hợp lệ cho đúng candidate, contract và verification environment. Candidate thay đổi sau cleanup bắt buộc đánh giá lại các gate bị ảnh hưởng.

## 9. Gate bắt buộc trước production

- Crash trước/sau commit intent, sau external success nhưng trước ACK.
- Stale worker trả kết quả hoặc sửa workspace khi lease hết hạn.
- Hai client đồng thời approve; candidate đổi; expiry và revocation.
- Build hook/MCP/dependency cố đọc credential hoặc ghi trusted state.
- Timeout nhưng child process còn sống; restart không reset budget.
- Merge/deploy nhận request lặp; remote head hoặc artifact đổi.
- Restore từ backup, disk-full, malformed event và artifact thiếu.

Mỗi test phải quan sát state, tác động ngoài và evidence. Không đạt gate thì giới hạn chế độ phát hành; không gắn nhãn crash-safe hoặc sandboxed chỉ từ thiết kế.

## Nguồn chính thức

[S1]: https://code.claude.com/docs/en/sandboxing
[S2]: https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects
[S3]: https://antigravity.google/docs/install?tab=cli
[S4]: https://www.sqlite.org/lang_transaction.html
[S5]: https://www.sqlite.org/wal.html
[S6]: https://docs.langchain.com/oss/javascript/langgraph/fault-tolerance
