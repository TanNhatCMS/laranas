# Kế hoạch: Lớp API tương thích Nextcloud

Đặc tả: [spec-nextcloud-compat.md](spec-nextcloud-compat.md). Kế hoạch này bổ sung một lớp
API **song song** với `/api/v1`, không sửa hợp đồng hiện có.

Trạng thái: **đang triển khai** (bắt đầu 2026-12-26). Trạng thái từng nhiệm vụ ở mục 5.

## 0. Ràng buộc của framework (`laravel-rust` 0.5.0) và cách xử lý

| Ràng buộc | Bằng chứng | Cách xử lý |
| --- | --- | --- |
| Router chỉ nhận `GET/HEAD/POST/PUT/PATCH/DELETE/OPTIONS/TRACE/CONNECT`; method khác làm app không boot | `laravel-rust-http` `routing/router.rs` (`Router::on`), `routing/dispatch.rs` | Global middleware `DavMethods`: với path `/remote.php/dav/…`, đổi method mở rộng thành `POST` và giữ method gốc trong request extension. Handler DAV phân phối theo method gốc. |
| Global middleware chạy trước khi khớp route | `middleware.md` "Global middleware run before Laravel matches a route"; `Request::into_http`/`from_http` công khai | Đó là chỗ duy nhất có thể rewrite method |
| `Request` đọc **toàn bộ body vào RAM**; `LimitBody` mặc định 2 MB | `http/request.rs` `load_input` | `LimitBody::megabytes(32)` cho nhóm route DAV; quảng bá `files.chunked_upload.max_size = 15 MiB` để client tự cắt mảnh nhỏ |
| Timeout 30 giây/request, tính cả thời gian đọc body | `middleware.md` "Timeouts" | `Timeout::after(10.minutes())` cho nhóm route DAV |
| Nhóm `web` có session + CSRF; nhóm `api` stateless nhưng không đăng ký | `src/app.rs`, `src/routes/web.rs` | Dùng `routing.routes(…)` (không nhóm, không prefix) cho endpoint của client; chỉ trang flow/grant ở nhóm `web` |
| Dấu `/` cuối bị cắt **trước** khi route (không redirect) | `foundation/kernel.rs` `trim_trailing_slashes` | Cần route `/files/{user}` riêng bên cạnh `/files/{user}/{*path}`; handler không dựa vào `/` cuối |
| 405 tự động cho method không khớp; `OPTIONS` tự trả `Allow` | `routing/dispatch.rs` | Đăng ký `OPTIONS /remote.php/dav` tường minh để thêm `SEARCH` và header `DAV` |
| `UploadSessionService::init` từ chối kích thước 0 | `services/upload_sessions.rs` | File rỗng qua `PUT` đi đường riêng |

## 1. Quyết định thiết kế

| Vấn đề | Quyết định | Lý do |
| --- | --- | --- |
| Thông tin dài hạn cho client | Bảng `app_tokens` riêng (hash SHA-256) | **Đã duyệt.** JWT access 24 h không dùng được vì client không có luồng làm mới; tách khỏi `refresh_tokens` để không trộn ngữ nghĩa |
| Gốc DAV `/files/{user}/` | Folder `Home` chung, path là breadcrumb | **Đã duyệt.** Giữ đúng mô hình web: một cây, quyền theo folder |
| Phiên bản quảng bá | `31.0.0` | ≥ 30 để client không cảnh báo cũ; < 32 để client tự tạo thư mục cha khi `PUT` |
| Cỡ mảnh upload | 15 MiB (3 × 5 MiB) | Mảnh DAV khớp phần của `UploadSessionService`, tái dùng được ghép/quota/phiên bản; body luôn ≤ 15 MiB |
| Tải lên | Qua `UploadSessionService`, hậu kỳ như `uploads::complete` | Không viết đường tạo file thứ hai |
| OCS | Luôn JSON | Client luôn gửi `format=json` |
| Lỗi DAV | XML `d:error` + `s:message`, đúng mã HTTP | Client chỉ đọc mã; XML để client khác còn dùng được |
| Href | Tuyệt đối theo origin của request | Client tách href theo URL gốc nó đã gõ |
| Quyền khi liệt kê | Một truy vấn lấy toàn bộ permission của user | `folder_permissions` hỏi 5 lần mỗi folder; liệt kê 200 mục = 1000 truy vấn |
| Chia sẻ | Gắn vai trò folder; link = `share_links` | Đó là mô hình chia sẻ sẵn có của LaraNAS |
| Tag, trạng thái user, avatar, push, E2EE | Không hỗ trợ, trả rỗng/404 và không quảng bá capability | Không có dữ liệu tương ứng |
| Công tắc | `NEXTCLOUD_COMPAT` (mặc định bật) | Bề mặt xác thực mới, cần tắt được mà không deploy lại |
| Tên hàm handler | Theo method của giao thức (`propfind`, `mkcol`…) | Lệch có chủ ý so với luật CRUD: đây là lớp đế hợp đồng dây của một giao thức |

## 2. Lược đồ (migration mới, forward-only)

```
app_tokens
  id             BIGSERIAL PRIMARY KEY
  user_id        BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE
  token_hash     CHAR(64) NOT NULL UNIQUE      -- SHA-256 hex của app password
  login_name     VARCHAR NOT NULL              -- users.username lúc cấp
  name           VARCHAR NOT NULL              -- User-Agent của client
  last_used_at   TIMESTAMP NULL
  revoked_at     TIMESTAMP NULL
  created_at, updated_at
  INDEX (user_id)

login_flow_tokens
  id                BIGSERIAL PRIMARY KEY
  poll_token_hash   CHAR(64) NOT NULL UNIQUE   -- SHA-256 hex
  login_token_hash  CHAR(64) NOT NULL UNIQUE
  client_name       VARCHAR NOT NULL
  client_ip         VARCHAR NULL
  status            VARCHAR NOT NULL           -- pending | granted | declined | consumed
  user_id           BIGINT NULL REFERENCES users(id) ON DELETE SET NULL
  created_at, updated_at
  INDEX (status, created_at)

upload_sessions
  + dav_key VARCHAR(64) NULL                   -- khóa `uploads/{user}/{key}` của WebDAV
  UNIQUE (user_id, dav_key) WHERE dav_key IS NOT NULL
```

Không lưu giá trị thô của app password: token chỉ được sinh ở bước poll và trả về ngay.

## 3. Kiến trúc module

```
src/routes/nextcloud.rs                   route không nhóm: /status.php, /index.php/login/v2*, /ocs/v2.php/*, /remote.php/dav/*
src/routes/web.rs                         + trang flow/grant/decline (nhóm web)
src/http/guards.rs                        + AppPasswordGuard
src/http/middleware/dav_methods.rs        global: rewrite method WebDAV
src/http/handlers/nextcloud/
  mod.rs, status.rs                       status.php, HEAD/OPTIONS gốc DAV
  login_flow.rs                           init, poll, landing, grant_page, grant, decline
  account.rs                              apppassword delete, wipe/check
  ocs.rs                                  cloud/user, capabilities, notifications, user_status, search, shares…
  previews.rs                             core/preview, avatar
  dav/{mod.rs, files.rs, uploads.rs, trashbin.rs, versions.rs, comments.rs}
src/services/nextcloud/
  mod.rs                                  công tắc, phiên bản, instance id, hằng số
  app_tokens.rs, login_flow.rs            token và luồng đăng nhập
  capabilities.rs, ocs.rs                 JSON capabilities, envelope OCS
  dav/{mod.rs, access.rs, paths.rs, props.rs, xml.rs, upload.rs, trashbin.rs, versions.rs, search.rs}
  shares.rs, notifications.rs, activity.rs, mime.rs
src/models/{app_token.rs, login_flow_token.rs}
src/jobs/login_flow_cleanup.rs            dọn luồng cũ, chạy hằng ngày
resources/views/nextcloud/login-flow/{grant,done,declined,forbidden}.html
resources/js/pages/Login.tsx              nhận `redirect` sau đăng nhập
tests/nextcloud_*.rs                      feature test
```

## 4. Luồng chính

**Đăng nhập.** `POST /index.php/login/v2` tạo luồng → trình duyệt mở `GET …/flow/{token}`
(ghi token vào session, tạo state token) → chưa đăng nhập thì về `/login?redirect=…` → trang
đồng ý (view thường, không Inertia, có `csrf_field()`) → `POST …/grant` → app poll nhận
`{server, loginName, appPassword}`.

**PROPFIND.** Giải path từ `Folder::home()` → lấy tập permission của user một lần → kiểm đọc
→ dựng multistatus (depth 1: tải con, tổng kích thước cây bằng một `WITH RECURSIVE`, etag
folder bằng một truy vấn tổng hợp).

**PUT.** Giải path thành (folder cha, tên) → auto-MKCOL nếu có header → quyền `create`/
`update` → body `Bytes` → `UploadSessionService` → hậu kỳ → đặt mtime/ctime nếu header yêu
cầu → 201/204 + `ETag`.

**Chia mảnh.** `MKCOL uploads/{user}/{key}` kiểm key và đích → `PUT` mảnh đầu gọi
`UploadSessionService::init` với `dav_key`, chèn 3 phần 5 MiB mỗi mảnh → `PROPFIND` tổng hợp
danh sách mảnh từ các phần đã nhận → `MOVE .file` → `complete`.

**MOVE.** Giải `Destination` → cùng quyền với API update/move hiện có → `QuotaService::move_file`
hoặc `move_folder_tree` → 201/204.

**Thùng rác, phiên bản.** Đọc từ `deleted_at` và `file_versions`; mọi thao tác ghi gọi đúng
hàm của API hiện có để nhật ký, `changes` và quota không lệch.

## 5. Nhiệm vụ

Mỗi nhiệm vụ merge được, có test, `cargo clippy --all-targets` 0 cảnh báo.

### Giai đoạn 1 — Kết nối và thao tác cơ bản

| ID | Nội dung | Kiểm chứng | Trạng thái |
| --- | --- | --- | --- |
| T1.1 | Migration `app_tokens`, `login_flow_tokens`, cột `upload_sessions.dav_key`; model + factory | Test migration chạy trên schema cũ; factory tạo được hàng | Xong (test migration) |
| T1.2 | `AppTokenService` (cap, xác thực, thu hồi, `last_used_at`), `LoginFlowService` (tạo, poll, grant, decline, dọn) | Test unit/feature: sai hash → không tìm thấy; poll chỉ trả credentials một lần | Xong (test trong nextcloud_compat) |
| T1.3 | `AppPasswordGuard`, middleware `DavMethods`, đăng ký trong `app.rs` | Test: `PROPFIND` tới path DAV tới được handler; ngoài path DAV method lạ vẫn 405 | Xong |
| T1.4 | `routes/nextcloud.rs`; `status.php`; HEAD/OPTIONS gốc DAV; envelope OCS; `cloud/user`; capabilities; notifications rỗng; `wipe/check`; `DELETE core/apppassword`; avatar 404 | Test từng endpoint, kèm cả thiếu/sai Basic → 401 có `WWW-Authenticate` | Xong |
| T1.5 | Login Flow v2: init/poll; landing, trang đồng ý, grant, decline; view; `Login` nhận `redirect` | Test toàn luồng bằng cookie session; Vitest cho `Login` | Xong (kèm Vitest Login) |
| T1.6 | Lõi DAV: giải path, quyền theo lô, MIME, etag, dựng/đọc XML; `PROPFIND` depth 0/1 | Test multistatus: thứ tự, href, property, propstat 404; mục không đọc được → 404 | Xong (17 test hợp đồng xanh) |
| T1.7 | `HEAD`, `GET` tải xuống | Test body đúng, có `ETag`/`OC-ETag`/`Last-Modified`, ghi nhật ký | Xong (6 test download) |
| T1.8 | `PUT` (mới, ghi đè, `If-Match`, auto-MKCOL, mtime/ctime, file rỗng), `MKCOL` | Test đủ các trường hợp ở NC-6, NC-7 | Xong (20 test write) |
| T1.9 | `DELETE`, `MOVE`, `COPY` file, `PROPPATCH oc:favorite` | Test: xóa vào thùng rác, đổi tên, di chuyển giữa folder, 412 khi `Overwrite: F` | Xong (10 test ops) |
| T1.10 | Chia mảnh kiểu cũ | Test: file 40 MiB gồm 3 mảnh, `OC-Total-Length` sai → 400, resume sau 2 mảnh | Xong (6 test uploads; mảnh 6 chữ số từ 1, 15 MiB/mảnh = 3 phần 5 MiB) |
| T1.11 | `LoginFlowCleanupJob`; `AGENTS.md`, `.env.example`, `docs/setup.md` | `cargo clippy` 0 cảnh báo; tài liệu cập nhật | clippy lib 0 cảnh báo; còn fmt toàn cục + tài liệu |

### Giai đoạn 2 — Tiện ích

| ID | Nội dung | Kiểm chứng | Trạng thái |
| --- | --- | --- | --- |
| T2.1 | `core/preview` | Test: ảnh có thumbnail trả 200 đúng kiểu; không có → 404 | Xong (preview trả thumbnail, 404 khi chưa có) |
| T2.2 | `SEARCH` DASL | Test: yêu thích, theo tên bỏ dấu, gần đây, ảnh/video, chỉ mục đọc được | Đang chạy test (agent) |
| T2.3 | Thùng rác DAV | Test: liệt kê, khôi phục tại chỗ và về gốc, xóa vĩnh viễn, dọn rỗng | Xong (9 test trashbin) |
| T2.4 | Phiên bản DAV | Test: liệt kê, tải nội dung phiên bản, khôi phục | Xong (5 test versions) |
| T2.5 | Tìm kiếm thống nhất | Test provider và kết quả | Xong (tìm kiếm thống nhất, test trong nextcloud_compat) |

### Giai đoạn 3 — Chia sẻ và cộng tác

| ID | Nội dung | Kiểm chứng | Trạng thái |
| --- | --- | --- | --- |
| T3.1 | Shares OCS (user ↔ vai trò folder; link ↔ `share_links`) | Test: tạo, liệt kê, sửa, xóa hai loại; chia sẻ file → 400 | Xong (XML shares, id tổng hợp, quyền như web; 6 test shares) |
| T3.2 | Sharees | Test: tìm theo tên và username bỏ dấu, loại chính mình | Xong (sharees JSON bỏ dấu, loại chính mình) |
| T3.3 | Bình luận DAV + `oc:comments-unread` | Test: tạo, liệt kê, xóa, đánh dấu đọc | Xong (3 test comments; bảng comment_read_markers mới) |
| T3.4 | Thông báo OCS v2 | Test: liệt kê, đánh dấu đã đọc | Xong (list/get/dismiss/clear, test trong nextcloud_compat) |
| T3.5 | Trạng thái người dùng (rỗng) | Test: `null` và `[]` | Xong (statuses → null, predefined_statuses → []) |
| T3.6 | Hoạt động OCS; bật capability `activity` | Test: nhật ký của user, không thấy của người khác | Xong (feed riêng của user, since/limit, header X-Activity-Last-Given; capability activity bật) |

## 6. Kiểm thử

- **Trạng thái GĐ1 (2026-12-28):** T1.1–T1.9 xong, `cargo test` xanh cho
  `nextcloud_compat` (17), `nextcloud_dav_download` (6), `nextcloud_dav_write` (20),
  `nextcloud_dav_ops` (10); `cargo clippy --lib` 0 cảnh báo; vitest 405/405;
  `types:check` sạch. Các điểm lệch hợp đồng đã chốt nằm ở spec §7.1.
- **Trạng thái (2026-12-28, cập nhật 2):** T1.1–T1.10, T2.1, T2.3–T2.5, T3.4–T3.6 xong —
  compat 22, uploads 6, download 6, write 20, ops 10, trashbin 9, versions 5 test xanh;
  `clippy --lib` 0 cảnh báo; vitest 405/405; types:check sạch. T3.1/T3.2 xong (shares XML + sharees JSON; capability files_sharing bật).
  T2.2 SEARCH DASL (7 test) và T3.3 bình luận DAV (3 test) xong — **toàn bộ GĐ1–GĐ3 hoàn tất**
  (T1.11 gates đã chạy: clippy --all-targets 0 cảnh báo, fmt sạch, vitest 405/405,
  types:check sạch). Điểm lệch hợp đồng: spec §7.1.
- Feature test theo `testing-laravel-rust-apps`: `#[laravel::test] async fn x(app: Application)`,
  `refresh_database()`, `seed_once(seeders::roles)`, dữ liệu từ factory và `assign_role`.
- Test gọi method WebDAV như client thật (qua `DavMethods`), header Basic thật.
- Chưa có emulator nên **chưa** kiểm trên app thật. Khi có: chạy 9 kịch bản ở mục 8 của spec.

## 7. Rủi ro và điểm lệch so với Nextcloud

1. **Header do thư viện nhị phân phát ra.** `jackrabbit-webdav` và `commons-httpclient` không
   có source cục bộ; `Destination`, `Overwrite`, `Depth` là suy luận đúng chuẩn WebDAV. Nếu app
   thật gửi khác, sửa ở lớp đọc header.
2. **Body `SEARCH` của client** bind prefix `oc` sai namespace (`nextcloud.com`). Server phải
   so theo namespace URI khi đọc.
3. **Mở rộng `upload_sessions`** bằng `dav_key`: các truy vấn hiện có không lọc cột này nên
   không đổi hành vi; job hết hạn 24 giờ có sẵn nên mảnh bỏ dở tự được dọn.
4. **Href theo origin của request:** proxy không cấu hình trusted proxy sẽ sinh sai host.
5. **Ghi đè file trên 64 MiB** vẫn bị 413 (giới hạn sẵn của `FileVersionService`).
6. **Link chia sẻ tạo từ web** không lấy được `url` qua API Nextcloud (chỉ lưu hash token).
7. **`COPY` thư mục** trả 403 ở giai đoạn 1.

## 8. Đã duyệt (2026-12-26)

| Câu hỏi | Quyết định |
| --- | --- |
| Phạm vi | Làm hết: spec → kế hoạch → nhiệm vụ → triển khai cả ba giai đoạn |
| App password | Bảng `app_tokens` riêng |
| Gốc DAV | Folder `Home` chung |
| Tài liệu | Lưu trong `docs/` |
