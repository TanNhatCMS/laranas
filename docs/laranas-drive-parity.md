# LaraNAS → thay thế Google Drive: phân tích khoảng trống tính năng

Ngày: 2026-12-03. Nguồn: đọc trực tiếp code LaraNAS tại `~/workspace/projects/laranas`
(routes `src/routes/api.rs`, handlers, models, migrations, FE `resources/js`) + đối chiếu
tính năng Google Drive 2026 qua trang Workspace và các bài đánh giá (workspace.google.com,
thegeeksclub, toolpilot, saascrmreview). Mọi khẳng định về LaraNAS đều kiểm chứng từ code;
mọi khẳng định về Drive đều có nguồn 2026.

## 1. LaraNAS hiện có gì (đã kiểm chứng)

- Auth: login/logout/refresh JWT 2-token (access 1 ngày, refresh 14 ngày), register, profile.
- File/folder: tạo, sửa, xóa mềm, khôi phục, xóa vĩnh viễn, shortcut file/folder, URL xem/tải
  có ký (`/view/{base64}`), upload tối đa 100 MiB (mặc định, chỉnh bằng `UPLOAD_MAX_SIZE_MB`).
- Tìm kiếm: chỉ theo tên/đường dẫn (substring, không phân biệt dấu); không tìm nội dung file,
  không OCR, không lọc theo loại/chủ sở hữu/ngày.
- Phân quyền: role/permission kiểu Spatie, gán user vào folder (admin: add/remove/list-user),
  quyền trả kèm từng item; chưa có share link, chưa có hạn dùng, chưa có chặn tải/xem.
- Admin: list/edit/delete user, list folder của user, chặn bằng `require_admin`.
- FE: Home, TrashList, UserManager, Login, Register; TopMenu, MobileNav, MainList, Spinner.
- Không có: versions, quota/dung lượng, starred/recent/shared-with-me, thumbnail/preview,
  comments, activity log, client đồng bộ, app mobile, sửa tài liệu online, AI.

## 2. Ma trận đối chiếu

| Nhóm | Google Drive | LaraNAS hiện tại | Khoảng trống | Spatie Rust áp dụng được | Ưu tiên |
|---|---|---|---|---|---|
| Lưu trữ & quota | 15 GB miễn phí (tài khoản mới 5 GB tới khi xác minh SĐT), tới 5 TB/user trả phí; đồng hồ dung lượng | Không có quota, không có đồng hồ dung lượng, không có giới hạn theo user | Bảng quota + tính dung lượng đã dùng + chặn upload khi đầy | `health` — `UsedDiskSpaceCheck` gắn với đồng hồ dung lượng (gián tiếp); quota/chặn upload vẫn tự viết | P0 |
| Upload | Kéo thả, upload cả thư mục, nối lại khi đứt, file tới 5 TB | Upload đơn, tối đa 100 MiB | Upload thư mục, chunked/resumable upload, tăng giới hạn | `temporary-directory` — thư mục tạm cho các part upload chunked (hạ tầng, gián tiếp) | P0 |
| Chia sẻ link | Link cho người cụ thể / cả tổ chức / anyone with link; hạn dùng; chặn tải/in/copy | Không có share link | Bảng `share_links` (token, scope, role, expires_at, chặn download) + endpoint tạo/thu hồi + trang quản lý link | `url-signer` — trùng cơ chế ký URL đã có; chỉ dùng nếu chuẩn hóa lại cách ký | P0 |
| Quyền trên file | Viewer / Commenter / Editor từng file/folder; kế thừa từ folder cha | Gán user vào folder (admin/editor/viewer kiểu Spatie); chưa có quyền riêng từng file | Mở rộng `check_folder_permission` xuống file + vai trò commenter + hết hạn quyền | `permission` — thay lớp tự viết, không thêm tính năng; mới test trên SQLite | P0 |
| Shared drives | Ổ nhóm thuộc về team (tới 600 thành viên, 500k item), file không mất khi người rời đi | Chưa có; shortcut chỉ trỏ tới file/folder cá nhân | Loại folder `shared_drive` sở hữu bởi team + quyền quản trị riêng | — | P1 |
| Versions | Lưu mọi phiên bản, đặt tên version, khôi phục bất kỳ bản nào | Không có bảng versions; upload đè là mất bản cũ | Bảng `file_versions` (file_id, version, size, hash, created_by) + giữ N bản + khôi phục | — | P0 |
| Thùng rác | Tự xóa sau 30 ngày | Xóa mềm + khôi phục + xóa vĩnh viễn bằng tay; không tự xóa | Job dọn rác 30 ngày + hiển thị ngày còn lại | — | P0 |
| Chế độ xem | My Drive, Shared with me, Recent, Starred, Trash, tìm kiếm | Chỉ Home + TrashList + UserManager | Trang Starred, Recent, Shared with me (bảng `file_stars`, truy vấn theo `updated_at`/quyền) | — | P0 |
| Preview | Xem ảnh/video/PDF/Office ngay trong trình duyệt, thumbnail | Chỉ URL có ký mở file gốc; không thumbnail, không preview | Thumbnail (ảnh/video/PDF) + panel preview dùng `@harryy/react-file-browser` | `medialibrary` — conversions sinh thumbnail (trực tiếp) + `image-optimizer` — tối ưu ảnh (gián tiếp) | P0 |
| Tìm kiếm | Full-text trong nội dung, OCR ảnh/PDF, lọc loại/chủ/ngày; Gemini tìm + tóm tắt | Chỉ tên/đường dẫn | Lọc theo loại/ngày/chủ + tìm nội dung (text extraction cho txt/pdf/docx, FTS Postgres) + OCR sau; AI để P2 | `query-builder` — lọc theo loại/ngày/chủ (gián tiếp); không làm full-text/OCR | P1 |
| Bình luận & hoạt động | Comment, gợi ý, @mention, activity dashboard, thông báo | Không có comment, không có activity log | Bảng `comments` + `activity_log` (upload/sửa/share/xóa) + feed Hoạt động | `activitylog` — ghi `activity_log` + observer tự động (trực tiếp, khớp nhất) | P1 |
| Đồng bộ & offline | Drive for desktop (stream/mirror, tới 4 tài khoản), app mobile, scan tài liệu thành PDF tìm được | Không có client; chỉ web | App desktop sync (Tauri/Electron, dùng API + delta sync) + PWA offline cơ bản; app mobile để sau | — | P2 |
| Sửa tài liệu | Docs/Sheets/Slides sửa chung thời gian thực | Không có | KHÔNG tự build — tích hợp OnlyOffice hoặc Collabora qua WOPI | — | P2 |
| Admin | Admin Console, Vault, DLP, phát hiện ransomware, mã hóa phía client | UserManager + gán user vào folder | Dashboard admin (dung lượng, user, file), audit log xem được, chính sách chia sẻ | `health` — dashboard dung lượng (trực tiếp) + `activitylog` — audit log xem được + `suspicious-login` — phát hiện đăng nhập lạ (gián tiếp) | P1 |
| AI | Gemini trong Drive: tìm, tóm tắt, phân tích file | Không có | Để sau khi xong P0/P1; dùng VLM/model local đã có trên flex làm bước đầu | — | P2 |
| Khác | File request (nhờ người khác upload vào folder), eSignature, labels | Không có | File request là P1 rẻ (link upload không cần đăng nhập + giới hạn folder); eSignature bỏ | — | P1/P2 |

## 3. Lộ trình đề xuất

### Giai đoạn 1 — parity lõi (để dùng thay Drive cá nhân được)
1. Share link + quyền file (viewer/editor, hạn dùng, chặn download) — bảng `share_links`. (`url-signer` trùng cơ chế ký đã có, chỉ dùng nếu chuẩn hóa lại.)
2. File versions (giữ 10–30 bản, khôi phục).
3. Quota + đồng hồ dung lượng (mặc định 15 GB/user như Drive, chỉnh được). (`health` check dung lượng đĩa gắn với đồng hồ dung lượng.)
4. Starred / Recent / Shared with me + trash tự xóa 30 ngày.
5. Thumbnail + preview (dùng `@harryy/react-file-browser` đã đánh giá 03/12, hoặc panel preview riêng). (`medialibrary` conversions sinh thumbnail + `image-optimizer` tối ưu ảnh.)
6. Upload thư mục + chunked/resumable upload (nâng trần 100 MiB lên theo quota). (`temporary-directory` làm thư mục tạm cho các part upload.)

### Giai đoạn 2 — làm việc nhóm
7. Shared drives (ổ nhóm).
8. Comments + @mention + activity feed + thông báo. (`activitylog` ghi bảng `activity_log`.)
9. Tìm kiếm nâng cao (lọc loại/ngày/chủ + full-text nội dung). (`query-builder` cho phần lọc theo loại/ngày/chủ.)
10. File request + dashboard admin (audit log xem được). (`health` check dung lượng + `activitylog` audit log.)

### Giai đoạn 3 — hệ sinh thái
11. App desktop đồng bộ (Tauri, delta sync qua API) + PWA offline.
12. OnlyOffice/Collabora sửa tài liệu online.
13. AI tìm/tóm tắt file (tận dụng VLM local đã có).

## 4. Cái KHÔNG nên làm giống

- **Docs/Sheets/Slides sửa chung thời gian thực tự build:** quá sức một team nhỏ; tích hợp
  OnlyOffice/Collabora là đường duy nhất hợp lý.
- **eSignature, Vault, DLP enterprise:** ngoài phạm vi thay thế Drive cá nhân/nhóm nhỏ.
- **Gemini AI:** để cuối cùng; AI local chỉ nên làm tìm/tóm tắt sau khi search lõi xong.

## 5. Thay đổi kỹ thuật cụ thể (để giao dây chuyền 4 chặng)

- Migration mới: `share_links`, `file_versions`, `file_stars`, `comments`, `activity_log`,
  `user_quotas` (hoặc cột `quota_bytes`/`used_bytes` trên users + job tính lại).
- Route mới dưới `/api/v1`: share tạo/thu hồi/list, versions list/khôi phục, star/unstar,
  comments, activity, storage/usage, upload chunked (init/part/complete).
- FE mới: pages `Starred`, `Recent`, `SharedWithMe`, `Activity`; components `ShareDialog`,
  `PermissionDialog`, `VersionHistory`, `StorageMeter`, `PreviewPane`; mở rộng `MainList`.
- Thứ tự làm: share + versions + quota trước (3 cái này chạm cùng tầng storage/permission),
  rồi tới views + preview, cuối cùng mới comments/activity.
- Áp dụng Spatie Rust (nghiên cứu, chưa gắn vào code — xem Phụ lục): `activity_log` →
  `activitylog`; thumbnail → `medialibrary` conversions (+ `image-optimizer`); `storage/usage` →
  `health` checks; lọc/sắp xếp danh sách → `query-builder`; thư mục tạm cho chunked upload →
  `temporary-directory`. Các mục còn lại tự viết (quota, `share_links`, versions, comments,
  permission giữ lớp tự viết).

## Quyết định thumbnail: do code LaraNAS tạo

Theo `docs/laranas-compatibility-report.md` (mục laravel-medialibrary-rust, khuyến nghị
`build in LaraNAS`), **thumbnail được tạo bởi code LaraNAS** (job trong hàng đợi `jobs` +
`storage`), không dùng conversions của `laravel-medialibrary-rust`. Lý do chính: package đòi
`laravel-rust =0.1.0` trong khi LaraNAS khóa 0.1.5, schema `media` không được docs mô tả, và
package lưu thêm một bản file riêng. Các câu ở §2, §3 và §5 nói `medialibrary` conversions sinh
thumbnail chỉ là kết quả đối chiếu ban đầu, nay được thay bằng quyết định này (Requirement 10.7,
không áp dụng 10.6). `image-optimizer` vẫn chỉ là tùy chọn tối ưu ảnh, không sinh thumbnail.

## Phụ lục: các package Spatie Rust đối chiếu (nghiên cứu, chưa áp dụng)

Đọc ngày 2026-12-03 từ 12 trang docs chính thức tại `spatie.be/docs/*-rust` + trang tổng quan
`spatie.be/open-source/rust`. Cả 12 trang đều đọc được, không trang nào lỗi. Spatie tự ghi về
loạt port này: "We used AI to make the first versions", "We've published 27 crates at version
0.1.0. Some of the other ports are still only on GitHub. Try them in a side project first,
expect changes, and check each package's docs before you start."

**Quyết định đang giữ (03/12, không đổi): đừng gắn package Spatie Rust nào vào LaraNAS lúc này.**
Tất cả còn 0.1.x, mới soát API công khai, Spatie khuyên thử ở side project trước vì API còn đổi.
Mục này chỉ ĐỐI CHIẾU package nào có thể lấp mục parity nào trong file này — đã áp dụng vào
ma trận §2 (cột "Spatie Rust áp dụng được"), lộ trình §3 và thay đổi kỹ thuật §5. Không phải đề
xuất cài đặt, không sửa code LaraNAS. Version dưới đây là version ghi trên chính trang docs của từng
package ngày 03/12 (một số đã lên 0.1.1/0.1.2, không còn đồng loạt 0.1.0 như ghi nhận ban đầu);
chỗ nào docs không ghi version thì ghi rõ "chưa xác minh".

- **laravel-medialibrary-rust** — crate `spatie-laravel-medialibrary`, version chưa xác minh
  (trang docs không ghi số version; truy vấn crates.io lúc đọc trả 404, README repo ghi
  `cargo add spatie-laravel-medialibrary`). Gắn file vào model, tổ chức theo collection,
  sinh conversions (vd crop thumbnail 160×100), `add_media` / `get_url`, conversions chạy qua
  queue worker, có temporary uploads. **Map trực tiếp: §2 Preview (thumbnail)** — conversions
  là cách sinh thumbnail; **gián tiếp: §2 Upload, §3 GĐ1 mục 5.** Lưu ý: chỉ là thư viện media,
  không kèm panel preview; bản thân LaraNAS vẫn cần FE preview riêng.
- **laravel-permission-rust** — crate `spatie-laravel-permission` **0.1.1** (docs yêu cầu
  laravel-rust 0.1.0; ghi rõ **"Only SQLite is currently tested"**). Role/permission lưu DB,
  gán + kiểm tra quyền, policies, console commands, bulk assignment. **Map: §1 Phân quyền,
  §2 "Quyền trên file"** — nhưng LaraNAS đã tự viết lớp phân quyền kiểu Spatie rồi nên package
  này không thêm tính năng mới, chỉ là phương án thay thế lớp tự viết. Rào cản: LaraNAS dùng
  Postgres, package mới test trên SQLite.
- **laravel-activitylog-rust** — crate `spatie-laravel-activitylog` **0.1.1**. Ghi activity vào
  bảng `activity_log` bằng fluent builder async; observer tự động nghe create/update/delete và
  lưu old/new values. **Map trực tiếp: §2 "Bình luận & hoạt động" (activity log), §2 Admin
  (audit log xem được), §3 GĐ2 mục 8, §5 migration `activity_log`.** Đây là package khớp nhất
  với một mục parity còn thiếu.
- **laravel-responsecache-rust** — crate `spatie-laravel-responsecache` **0.1.1**. Cache toàn bộ
  HTTP response qua middleware + named store, profiles chọn request/response, xóa cache theo
  nhóm sau khi nội dung đổi. **Chưa liên quan trực tiếp tới mục parity nào** — chỉ là hiệu
  năng chung (có thể dùng cho trang preview/share public sau này, không phải tính năng Drive).
- **laravel-package-tools-rust** — crate `spatie-laravel-package-tools` **0.1.2**. Công cụ cho
  tác giả package: `ServiceProvider`, migrations nhúng, commands, views, routes. **Chưa liên
  quan tới tính năng Drive** — chỉ hữu ích nếu tự đóng gói code LaraNAS thành package riêng.
- **laravel-query-builder-rust** — crate `spatie-laravel-query-builder` **0.1.0**. Filter/sort/
  include kiểu JSON:API trên query (`filter[name]=...`, `sort=-score`, `AllowedFilter::partial`,
  `allowed_sorts`). **Map gián tiếp: §2 "Tìm kiếm" (lọc theo loại/ngày/chủ)** — hỗ trợ xây API
  lọc/sắp xếp cho danh sách file; không làm full-text nội dung hay OCR.
- **laravel-suspicious-login-rust** — crate `spatie-laravel-suspicious-login` **0.1.1**
  (features sqlite/mysql/postgres). Ghi login thành công/thất bại, chấm điểm, phát hiện đăng nhập
  lạ theo thiết bị/IP (cookie thiết bị 365 ngày), mail cảnh báo qua queue. **Map gián tiếp:
  §2 Admin (phát hiện bất thường)** — gần nhất với ý "phát hiện ransomware" ở cột Admin nhưng
  chỉ là phát hiện đăng nhập lạ, không phải chống ransomware. Lưu ý: phải gọi helper trong mọi
  login handler (framework 0.1.0 chưa có auth lifecycle hook); mặc định bật geolocation lookup
  gửi IP ra ipinfo — cần cân nhắc privacy trước khi dùng.
- **laravel-missing-page-redirector-rust** — crate `spatie-laravel-missing-page-redirector`
  **0.1.1**. Middleware `RedirectsMissingPages`, redirect 404 theo rule tĩnh/config/DB, chỉ
  GET/HEAD. **Chưa liên quan trực tiếp tới mục parity nào** — hữu ích khi đổi URL (vd giữ link
  cũ sau khi đổi prefix), không phải tính năng Drive.
- **laravel-health-rust** — crate `spatie-laravel-health` **0.1.0** (theo bài Oh Dear 03/12;
  docs chính không ghi version). Đăng ký các check sức khỏe (vd `UsedDiskSpaceCheck` ngưỡng
  warning 70% / error 90%), thông báo qua mail/Slack/Teams, trang overview. **Map trực tiếp:
  §2 Admin (dashboard admin: dung lượng, user, file), §3 GĐ2 mục 10** — check dung lượng đĩa
  gắn thẳng với mục quota/dung lượng.
- **image-optimizer-rust** — crate `spatie-image-optimizer`, version chưa xác minh (docs không
  ghi). Tối ưu PNG/JPG/WEBP/AVIF/SVG/GIF bằng CLI tools của hệ thống (`OptimizerChainFactory`,
  `optimize(path)` ghi đè file gốc). **Map gián tiếp: §2 Preview (thumbnail)** — chỉ tối ưu
  ảnh đã có cho nhẹ, không sinh thumbnail (việc đó thuộc medialibrary conversions). Cần cài
  CLI tools ngoài trước khi dùng.
- **url-signer-rust** — crate `spatie-url-signer`, version chưa xác minh (docs không ghi số
  version; README có badge crates.io nhưng không hiện số). Tạo URL có hạn dùng + chữ ký SHA-256
  (`Sha256UrlSigner::sign(url, giây)`, `validate()`), tương thích với package PHP cùng tên.
  **Map: §1 URL xem/tải có ký (`/view/{base64}`), §2 "Chia sẻ link"** — nhưng trùng chức năng
  LaraNAS đã tự viết; chỉ liên quan nếu chuẩn hóa lại cơ chế ký URL hiện tại, không thêm tính
  năng mới.
- **temporary-directory-rust** — crate `spatie-temporary-directory`, version chưa xác minh
  (docs không ghi). Tạo/dùng/xóa thư mục tạm (`TemporaryDirectory::new().create()`,
  `path_for()`, `delete()`; tự xóa khi drop, mặc định tắt). **Map gián tiếp: §2 Upload
  (chunked/resumable upload)** — chỉ là hạ tầng thư mục tạm cho các part upload, không phải
  tính năng người dùng thấy.

Tóm tắt verdict: map trực tiếp — medialibrary (thumbnail), activitylog (activity/audit log),
health (dashboard admin/dung lượng); map gián tiếp — query-builder (lọc tìm kiếm),
suspicious-login (phát hiện đăng nhập lạ), image-optimizer (tối ưu ảnh thumbnail),
temporary-directory (hạ tầng upload chunked), url-signer (trùng URL có ký đã có);
chưa liên quan tới mục parity nào — responsecache, package-tools, missing-page-redirector;
thay thế lớp tự viết chứ không thêm tính năng — permission (lưu ý chỉ test trên SQLite).
