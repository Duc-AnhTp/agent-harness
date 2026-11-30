# License và quản trị dependency

> **Cập nhật ADR 057 — 30/11/2026.** No Cargo manifest, Cargo.lock, license, notices or dependencies changed by ADR 057. [New public-source research](RESEARCH_REFRESH_2026-11-30.md) is documentation-only (no upstream code vendored); retain existing pin registry. Current supply-chain gate is unavailable without the pinned host, not a clean current advisory result.

**S1.1 addendum:** không thêm external dependency; workspace version tăng 0.2.1. Lockfile đã cập nhật version của năm crate nội bộ, nhưng cargo metadata/deny chưa chạy lại. Notices và source pins giữ nội dung inventory lịch sử. CI phải xác nhận resolved graph và lock trước release.


Ngày áp dụng: **28/11/2026 — S1 Foundation Hardening**.

## 1. Phạm vi và license dự án

Code mới của Rust Agent Harness dùng **Apache-2.0**, khai báo trong workspace và file `LICENSE`. Lựa chọn này áp dụng code của dự án; không thay license của dependency hoặc coding engine. Các crate giữ `publish=false` cho tới khi có quy trình phát hành. Không xem việc có license là bằng chứng đã sẵn sàng phát hành.

Các repository trong [upstream-lock.json](../references/upstream-lock.json) được dùng làm tài liệu tham khảo. Scaffold không vendored source/binary của Symphony, Codex, Goose, OpenHands, ACP hoặc LangGraph. Liên kết nguồn không tự làm code mới thành bản fork và không ngụ ý các tổ chức đó bảo trợ dự án.

Nếu một thay đổi thực sự sao chép/adapt source, người thực hiện phải ghi repository, commit, file nguồn, phạm vi sửa và notices vào PR/ADR; giữ notices phù hợp và phân phối license của phần đó. Với Apache-2.0, đối chiếu trực tiếp §4 của [giấy phép chính thức](https://www.apache.org/licenses/LICENSE-2.0). Không chép tên chủ sở hữu upstream vào phần code mới chỉ vì đã đọc thiết kế.

## 2. Hai loại khóa khác nhau

| Tệp | Sở hữu thông tin | Không chứng minh |
|---|---|---|
| `Cargo.lock` | Phiên bản/source/checksum dependency mà Cargo resolve | Dependency không có lỗ hổng; registry hoặc maintainer đáng tin tuyệt đối |
| `rust-toolchain.toml` | Toolchain được chọn cho build/test | Mọi OS đều đã chạy thành công |
| `references/upstream-lock.json` | Nguồn khảo sát, commit, file digest, license và phạm vi review | Upstream được build/test, hoặc trở thành dependency của Harness |
| `THIRD_PARTY_NOTICES.md` | Inventory dependency đã resolve và declared license; notices được ghi theo phạm vi phân phối | Audit pháp lý toàn bộ source hoặc license của binary ngoài workspace |

Cargo build/test/release trong CI dùng `--locked`. Không sửa checksum hoặc nội dung `Cargo.lock` bằng tay để bỏ qua mismatch. Cargo registry checksums giúp kiểm nội dung theo lockfile; chúng không thay provenance review hay vulnerability scan. Cargo Book giải thích vai trò của [lockfile](https://doc.rust-lang.org/cargo/guide/cargo-toml-vs-cargo-lock.html) và [`--locked`](https://doc.rust-lang.org/cargo/commands/cargo-fetch.html).

## 3. Thêm và cập nhật dependency

Mỗi dependency mới phải có lý do gắn với feature đang thực hiện, dependency boundary được phép, feature flags nhỏ nhất có thể, target OS cần hỗ trợ và tradeoff so với `std`/dependency đã có. Không thêm thư viện chỉ để chuẩn bị cho một milestone chưa dùng.

Quy trình cập nhật:

1. Xác định dependency trực tiếp/transitive và code path dùng nó; xem release notes, license và thay đổi build script/native library.
2. Resolve bằng Cargo và review diff của manifest/lockfile, gồm dependency mới, source URL, features và target/build/dev dependencies.
3. Chạy build/test/clippy và architecture/conformance tests bị ảnh hưởng. Khi thêm native code, kiểm cả toolchain và CI target tương ứng.
4. Chạy advisory/license/source checks; refresh notices từ metadata của lockfile hiện tại. Đính kèm command/version/kết quả vào validation.
5. Ghi ngoại lệ có phạm vi, lý do, người chịu trách nhiệm, hạn xem lại và issue. Ngoại lệ không có expiry không được tự phát sinh để làm CI xanh.

Registry mặc định là crates.io. Git dependency chỉ được dùng sau review có lý do và exact commit; không dùng branch/tag trôi như một pin. `[patch]`, alternate registries và source replacement cần cùng mức review. CI chạy trên đầu vào từ PR không được cấp secrets phát hành.

## 4. Automated gates và giới hạn

`deny.toml` định nghĩa gates cho **advisories, licenses, bans, sources**; workflow CI gọi phiên bản `cargo-deny` được pin. Cấu hình/gate được kiểm cùng code. Kết quả thực thi thật nằm trong `IMPLEMENTATION_STATUS.md` và `validation/`, không suy từ việc tồn tại workflow YAML.

Theo [cargo-deny](https://embarkstudios.github.io/cargo-deny/checks/index.html), các nhóm kiểm tra có vai trò khác nhau: advisory so với database; license theo metadata/source phù hợp; bans theo graph; sources theo nơi lấy crate. [License checker](https://embarkstudios.github.io/cargo-deny/checks/licenses/index.html) không duyệt hết mọi source file, vì vậy license metadata pass chưa đủ để kết luận mọi embedded/vendored component đã được rà soát.

Khi advisory database không lấy được hoặc quá cũ, ghi check là **blocked/unknown** và giữ release gate đóng; không chuyển thành pass bằng cách bỏ network check. Offline test chỉ dùng snapshot có provenance/ngày cập nhật và phải ghi rõ giới hạn độ mới. Danh sách advisory ignore phải hẹp, có lý do và thời hạn.

CI actions dùng commit SHA đầy đủ; tool được `cargo install` dùng version cố định và `--locked`. Thay pin là thay đổi dependency cần review. Không dùng script tải về rồi chạy trực tiếp từ nội dung mutable. Lưu artifacts/validation cho commit ứng viên, redaction secrets và giới hạn retention.

## 5. Notices, SBOM và phạm vi phân phối

Generator notices đọc `cargo metadata --locked` cho workspace, bao gồm build/dev/target dependencies có trong graph được resolve, ghi package/version/source/SPDX từ metadata. Nó phải báo lỗi khi thiếu thông tin, không tự đoán license từ tên package. Declared SPDX được ghi nguyên biểu thức; không tự gán rằng mọi nhánh `OR` đều phải áp dụng hoặc đã được lựa chọn pháp lý.

Một bảng metadata là inventory để review; khi phát hành binary hoặc vendored source, cần bổ sung đầy đủ license text/copyright/NOTICE cho những thành phần thực sự phân phối, kể cả native code được bundle bởi dependency và công cụ đi kèm. License của crate wrapper không tự đại diện cho bundled native library. Không gộp license MIT/Apache của thư viện thành license mới cho toàn bộ artifact.

Release gate phải xác định dependency/runtime thực sự được đóng gói cho từng target, tạo SBOM và notices phù hợp, lưu digest của artifact cùng build provenance. Những bước release này có thể còn planned ở S1; không ghi hoàn thành chỉ vì generator metadata chạy được.

Các CLI Codex/Claude/agy do người dùng cài/đăng nhập có điều kiện phân phối và sử dụng riêng. Harness không bundle hoặc cấp lại quyền truy cập các dịch vụ đó chỉ từ license scaffold. Adapter phải tuân thủ capability chính thức và credential scope của từng engine.

## 6. Definition of done cho F-013

F-013 ở mức nền tảng cần: license rõ; dependency source/version có khóa; governance được viết; automated gate được cấu hình và ghi mức kiểm chứng thật; inventory/notices được cập nhật theo dependency thực tế. Việc phát hành production còn cần supply-chain evidence trên commit phát hành và kiểm notices của artifact đã đóng gói.

Khi chưa chạy advisory check hoặc chưa chạy CI ba OS, trạng thái phải giữ **chưa xác minh**, dù local unit tests đã pass. Kiến trúc không được để một lời khai trong Markdown thay thế bằng chứng thực thi.
