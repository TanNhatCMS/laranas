# LaraNAS → thay thế Google Drive: phân tích khoảng trống tính năng

Ngày: 2026-12-03 (cập nhật sau khi triển khai spec laranas-drive-parity). Nguồn: đọc trực tiếp
code LaraNAS tại `~/workspace/projects/laranas` (routes `src/routes/api.rs`, handlers, models,
migrations, FE `resources/js`) + đối chiếu tính năng Google Drive 2026 qua trang Workspace và các
bài đánh giá (workspace.google.com, thegeeksclub, toolpilot, saascrmreview). Mọi khẳng định về
LaraNAS đều kiểm chứng từ code; mọi khẳng định về Drive đều có nguồn 2026.

Verdict từng package Spatie Rust lấy từ `docs/laranas-compatibility-report.md`
(Compatibility_Report); version lấy từ `docs/spatie-rust/README.md`.

## 1. LaraNAS hiện có gì (đã kiểm chứng)

Phần nền có từ trước:

- Auth: login/logout/refresh JWT 2-token (access 1 ngày, refresh 14 ngày), register, profile.
- File/folder: tạo, sửa, xóa mềm, khôi phục, xóa vĩnh viễn, shortcut file/folder, URL xem/tải
  có ký (`/view/{base64}`).
- Phân quyền: role/permission kiểu Spatie tự viết (`src/services/permissions.rs`), gán user vào
  folder (admin: add/remove/list-user), quyền trả kèm từng item.
- Admin: list/edit/delete user, list folder của user, chặn bằng `require_admin`.

Đã triển khai trong spec laranas-drive-parity (route dưới `/api/v1`, xem `src/routes/api.rs`):

- **Share link** (`/share-links/create|list|revoke`, truy cập không cần tài khoản qua
  `/share/access`, `/share/content`, `/share/thumbnail`): token, vai trò, hạn dùng, chặn tải.
- **Versions** (`/file/versions`, `/file/versions/restore`): giữ nhiều bản, khôi phục bản cũ.
- **Quota** (`/storage/usage`, admin `/quota/set`, `/quota/recalculate`): dung lượng đã dùng,
  đồng hồ dung lượng, chặn upload khi đầy.
- **Starred / Recent / Shared with me** (`/stars/set`, `/starred`, `/recent`, `/shared-with-me`)
  và **trash purge** (xóa vĩnh viễn tự động theo hạn giữ thùng rác).
- **Thumbnail do code LaraNAS tạo** (`/file/thumbnail`, job trong hàng đợi) — xem mục quyết định
  thumbnail bên dưới.
- **Chunked/resumable upload** (`/upload/init|part|complete|status`) và **upload thư mục** bằng
  `relative_path` (server tạo thư mục con thiếu, `src/services/upload_paths.rs`).
- **Comments** (`/comments`, `/comments/create`) và **activity log** (`/activity`, admin
  `/audit-log`).
- **Tìm kiếm có bộ lọc** (`/file/search`, `/folders/file-search`).
- **Dashboard admin** (`/admin/dashboard`).
- **Shared drives** (`/admin/shared-drives/*`: tạo, thành viên, đổi vai trò, quota).
- **File request** (`/file-requests/create`, `/file-requests/upload` không cần đăng nhập).
- **Browser_Shell UI mới** ở FE (`resources/js`, thư viện `lib/browser`, `UploadMenu`...) thay
  cho giao diện cũ, gồm trang Starred/Recent/Shared with me, upload thư mục, quản lý share.

Vẫn chưa có: tìm nội dung file/OCR, client đồng bộ desktop, app mobile, sửa tài liệu online,
AI, eSignature.

## 2. Ma trận đối chiếu

Cột "Trạng thái LaraNAS" phản ánh code hiện tại. Cột Spatie ghi verdict của Compatibility_Report:
`blocked` = package đòi `laravel-rust =0.1.0` trong khi `Cargo.lock` khóa 0.1.5, không thêm được
vào `Cargo.toml`; `compatible` = không phụ thuộc `laravel-rust`; `keep` / `build in LaraNAS` =
khuyến nghị giữ/tự viết. Hiện không crate Spatie Rust nào được thêm vào `Cargo.toml`.

| Nhóm | Google Drive | Trạng thái LaraNAS | Còn thiếu | Spatie Rust (verdict Compatibility_Report) | Ưu tiên |
|---|---|---|---|---|---|
| Lưu trữ & quota | 15 GB miễn phí, tới 5 TB/user trả phí; đồng hồ dung lượng | **Đã có**: quota theo user, `/storage/usage`, chặn upload khi đầy, admin set/tính lại | Mặc định/chính sách quota theo gói nếu cần | `health` 0.1.2 — `blocked` (version); `UsedDiskSpaceCheck` chỉ liên quan gián tiếp, quota tự viết | P0 ✔ |
| Upload | Kéo thả, thư mục, nối lại khi đứt, file tới 5 TB | **Đã có**: chunked/resumable upload, upload thư mục (`relative_path`) | — | `temporary-directory` (version chưa nêu) — `compatible`, chỉ là hạ tầng thư mục tạm, chưa gắn | P0 ✔ |
| Chia sẻ link | Link người cụ thể / tổ chức / anyone with link; hạn dùng; chặn tải | **Đã có**: bảng `share_links`, tạo/liệt kê/thu hồi, truy cập không cần tài khoản, hạn dùng, chặn tải | — | `url-signer` (version chưa nêu) — `compatible` nhưng không cần cho `/view/{base64}`; chưa dùng | P0 ✔ |
| Quyền trên file | Viewer / Commenter / Editor từng file/folder; kế thừa | **Đã có** quyền theo folder và quyền qua share link; phân quyền vẫn trên `Permission_Service` | Quyền riêng từng file đầy đủ như Drive | `permission` 0.1.1 — **keep the Permission_Service** (cũng `blocked`: `=0.1.0`; Postgres chưa test runtime, thiếu `team_id`, morph alias khác) | P0 ✔ (một phần) |
| Shared drives | Ổ nhóm thuộc team, file không mất khi người rời đi | **Đã có**: shared drive sở hữu bởi team, thành viên/vai trò/quota (admin) | — | — | P1 ✔ |
| Versions | Lưu mọi phiên bản, khôi phục | **Đã có**: bảng `file_versions`, list + khôi phục | — | — | P0 ✔ |
| Thùng rác | Tự xóa sau 30 ngày | **Đã có**: xóa mềm, khôi phục, xóa vĩnh viễn tay + tự động purge | — | — | P0 ✔ |
| Chế độ xem | My Drive, Shared with me, Recent, Starred, Trash | **Đã có**: Starred, Recent, Shared with me, Trash trong Browser_Shell | — | — | P0 ✔ |
| Preview | Xem ảnh/video/PDF/Office trong trình duyệt, thumbnail | **Đã có thumbnail** do code LaraNAS tạo (job queue + storage), preview trong Browser_Shell | Preview Office | `medialibrary` 0.1.2 — **build in LaraNAS** (cũng `blocked`); `image-optimizer` 1.0.3 — `compatible`, chỉ tối ưu ảnh, cần encoder ngoài, chưa gắn | P0 ✔ |
| Tìm kiếm | Full-text nội dung, OCR, lọc loại/chủ/ngày; Gemini | **Đã có** lọc theo loại/ngày/chủ trên tên/đường dẫn | Tìm nội dung (text extraction/FTS), OCR; AI P2 | `query-builder` 0.1.0 — `blocked` (version); lọc tự viết | P1 ✔ (một phần) |
| Bình luận & hoạt động | Comment, @mention, activity dashboard, thông báo | **Đã có**: bảng `comments`, `activity_log`, feed hoạt động, audit log admin | @mention/thông báo nếu cần | `activitylog` 0.1.1 — `blocked` (version; Postgres chưa test runtime); `activity_log` tự viết | P1 ✔ |
| Đồng bộ & offline | Drive for desktop, app mobile, scan | Không có client; chỉ web | App desktop sync (Tauri/Electron), PWA offline, mobile | — | P2 |
| Sửa tài liệu | Docs/Sheets/Slides sửa chung | Không có | KHÔNG tự build — tích hợp OnlyOffice/Collabora qua WOPI | — | P2 |
| Admin | Admin Console, Vault, DLP, ransomware, mã hóa client | **Đã có**: dashboard admin (dung lượng, user, file), audit log xem được, quota, shared drives | Chính sách chia sẻ, DLP | `health` 0.1.2 và `suspicious-login` 0.1.1 — cùng `blocked` (version); `activitylog` — `blocked` | P1 ✔ |
| AI | Gemini trong Drive | Không có | Để sau; dùng VLM/model local | — | P2 |
| Khác | File request, eSignature, labels | **Đã có file request** (link upload không cần đăng nhập, giới hạn folder); eSignature bỏ | — | — | P1 ✔ / P2 |

Package không map tới mục nào: `responsecache` 0.1.1, `package-tools` 0.1.2,
`missing-page-redirector` 0.1.1 — đều `blocked` (version).

## 3. Lộ trình và trạng thái

### Giai đoạn 1 — parity lõi (đã xong)
1. ✔ Share link + quyền (viewer/editor, hạn dùng, chặn download) — bảng `share_links`.
2. ✔ File versions + khôi phục.
3. ✔ Quota + đồng hồ dung lượng.
4. ✔ Starred / Recent / Shared with me + trash purge tự động.
5. ✔ Thumbnail (code LaraNAS) + preview trong Browser_Shell.
6. ✔ Chunked/resumable upload + upload thư mục.

### Giai đoạn 2 — làm việc nhóm (đã xong phần lõi)
7. ✔ Shared drives (ổ nhóm).
8. ✔ Comments + activity feed (`activity_log`). @mention/thông báo: chưa.
9. ✔ Tìm kiếm có bộ lọc (loại/ngày/chủ). Full-text nội dung/OCR: chưa.
10. ✔ File request + dashboard admin (audit log xem được).

### Giai đoạn 3 — hệ sinh thái (chưa làm)
11. App desktop đồng bộ (Tauri, delta sync qua API) + PWA offline.
12. OnlyOffice/Collabora sửa tài liệu online.
13. AI tìm/tóm tắt file (tận dụng VLM local đã có).

## 4. Cái KHÔNG nên làm giống

- **Docs/Sheets/Slides sửa chung thời gian thực tự build:** quá sức một team nhỏ; tích hợp
  OnlyOffice/Collabora là đường duy nhất hợp lý.
- **eSignature, Vault, DLP enterprise:** ngoài phạm vi thay thế Drive cá nhân/nhóm nhỏ.
- **Gemini AI:** để cuối cùng; AI local chỉ nên làm tìm/tóm tắt sau khi search lõi xong.

## 5. Thay đổi kỹ thuật (đã thực hiện)

- Migration mới: `share_links`, `file_versions`, `file_stars`, `comments`, `activity_log`,
  quota (`quota_bytes`/`used_bytes`), upload sessions, shared drives, file requests; xem
  `database/migrations`.
- Route mới dưới `/api/v1`: share tạo/thu hồi/list, versions list/khôi phục, star, comments,
  activity, storage/usage, upload chunked (init/part/complete/status), thumbnail, dashboard,
  shared drives, file requests.
- FE mới: Browser_Shell với các trang Starred, Recent, Shared with me và các thành phần chia
  sẻ, lịch sử phiên bản, đồng hồ dung lượng, preview, `UploadMenu`.
- Spatie Rust: **không crate nào được thêm vào `Cargo.toml`**. Chín package `blocked` do
  `laravel-rust =0.1.0` so với 0.1.5 đã khóa; `activity_log`, quota, `share_links`, versions,
  comments, lọc/sắp xếp và phân quyền do code LaraNAS tự viết. Ba package `compatible`
  (`image-optimizer`, `url-signer`, `temporary-directory`) chưa được dùng.

## Quyết định thumbnail: do code LaraNAS tạo

Theo `docs/laranas-compatibility-report.md` (mục laravel-medialibrary-rust, khuyến nghị
`build in LaraNAS`), **thumbnail được tạo bởi code LaraNAS** (job trong hàng đợi `jobs` +
`storage`), không dùng conversions của `laravel-medialibrary-rust`. Lý do chính: package đòi
`laravel-rust =0.1.0` trong khi LaraNAS khóa 0.1.5, schema `media` không được docs mô tả, và
package lưu thêm một bản file riêng. Việc này đã được triển khai (Requirement 10.7, không áp
dụng 10.6). `image-optimizer` vẫn chỉ là tùy chọn tối ưu ảnh, không sinh thumbnail.

## Phụ lục: các package Spatie Rust đối chiếu (nghiên cứu, chưa áp dụng)

Đọc ngày 2026-12-03 từ 12 trang docs chính thức tại `spatie.be/docs/*-rust` + trang tổng quan
`spatie.be/open-source/rust` (xem `docs/spatie-rust/README.md`: 12 fetched, 0 failed; TinyFish
không dùng được nên lấy bằng PowerShell `Invoke-WebRequest`). Spatie tự ghi về loạt port này: "We
used AI to make the first versions", "We've published 27 crates at version 0.1.0. Some of the
other ports are still only on GitHub. Try them in a side project first, expect changes, and check
each package's docs before you start."

**Quyết định đang giữ: không gắn package Spatie Rust nào vào LaraNAS.** Compatibility_Report
(`docs/laranas-compatibility-report.md`) xác nhận: chín package `blocked` vì đòi
`laravel-rust =0.1.0` (health: 0.1.0, chưa rõ toán tử, cần kiểm manifest) còn `Cargo.lock` khóa
0.1.5; ba package `compatible`. Tính năng parity ở §1–§5 đã được tự viết trong LaraNAS. Mục này
chỉ ghi package nào có thể lấp mục parity nào và verdict của nó; không phải đề xuất cài đặt.
Version dưới đây theo `docs/spatie-rust/README.md` (ngày lấy 2026-12-03); chỗ docs không ghi thì
ghi "chưa xác minh".

- **laravel-medialibrary-rust** — crate `spatie-laravel-medialibrary` **0.1.2**. Verdict:
  **`build in LaraNAS`** (cũng `blocked`). Gắn file vào model, collection, conversions (vd crop
  thumbnail), temporary uploads. Lý do không dùng: lưu bản file thứ hai, schema `media` không
  được mô tả, không có soft delete gốc, cần Poppler/FFmpeg/ImageMagick và upload theo session
  thay vì JWT. Thumbnail đã do code LaraNAS tạo. Map với §2 Preview.
- **laravel-permission-rust** — crate `spatie-laravel-permission` **0.1.1**. Verdict: **keep the
  Permission_Service** (cũng `blocked`). Docs ghi "Only SQLite is currently tested"; LaraNAS
  dùng Postgres. Thiếu cột `team_id`, morph alias khác `App\Models\User`. Map với §2 "Quyền trên
  file"; không thêm tính năng, chỉ là phương án thay lớp tự viết.
- **laravel-activitylog-rust** — crate `spatie-laravel-activitylog` **0.1.1**. Verdict: `blocked`
  (version), Postgres chưa test runtime. Map với §2 "Bình luận & hoạt động" và Admin; LaraNAS tự
  viết bảng `activity_log` và feed.
- **laravel-responsecache-rust** — crate `spatie-laravel-responsecache` **0.1.1**. Verdict:
  `blocked`; không mục parity nào dùng.
- **laravel-package-tools-rust** — crate `spatie-laravel-package-tools` **0.1.2**. Verdict:
  `blocked`; không mục nào dùng (chỉ cho tác giả package).
- **laravel-query-builder-rust** — crate `spatie-laravel-query-builder` **0.1.0**. Verdict:
  `blocked`. Map với §2 "Tìm kiếm" (filter/sort); LaraNAS tự viết bộ lọc.
- **laravel-suspicious-login-rust** — crate `spatie-laravel-suspicious-login` **0.1.1**. Verdict:
  `blocked`. Map với §2 Admin (đăng nhập lạ); chưa dùng. Lưu ý privacy: mặc định gửi IP tới
  ipinfo.
- **laravel-missing-page-redirector-rust** — crate `spatie-laravel-missing-page-redirector`
  **0.1.1**. Verdict: `blocked`; không mục nào dùng.
- **laravel-health-rust** — crate `spatie-laravel-health` **0.1.2**. Verdict: `blocked`
  (version, báo cáo ghi cần xác nhận trong manifest vì docs nêu 0.1.0 và không nêu toán tử).
  Map với §2 Admin/dashboard và đồng hồ dung lượng; dashboard và quota đã tự viết.
- **image-optimizer-rust** — crate `spatie-image-optimizer` **1.0.3**. Verdict: `compatible`
  (không phụ thuộc `laravel-rust`); cần encoder binaries ngoài. Chỉ tối ưu ảnh, không sinh
  thumbnail. Chưa dùng.
- **url-signer-rust** — crate `spatie-url-signer`, version chưa xác minh (docs không ghi).
  Verdict: `compatible`, nhưng không cần cho `/view/{base64}`; chỉ hữu ích cho một họ link mới.
  Share link LaraNAS dùng token riêng. Chưa dùng.
- **temporary-directory-rust** — crate `spatie-temporary-directory`, version chưa xác minh.
  Verdict: `compatible`. Chỉ là hạ tầng thư mục tạm; upload chunked của LaraNAS tự quản lý phiên
  và part. Chưa dùng.

Tóm tắt verdict (Compatibility_Report): `blocked` — activitylog, responsecache, package-tools,
query-builder, suspicious-login, missing-page-redirector, health, kèm permission (`keep the
Permission_Service`) và medialibrary (`build in LaraNAS`) cũng `blocked`; `compatible` —
image-optimizer, url-signer, temporary-directory. Chín `blocked`, ba `compatible`; không crate
nào được thêm vào `Cargo.toml`.
