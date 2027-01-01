# Changelog

Mọi thay đổi đáng chú ý của LaraNAS được ghi ở đây. Định dạng dựa trên
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); phiên bản đánh theo
[Semantic Versioning](https://semver.org/lang/vi/).

Repo chưa gắn tag phát hành, nên các mục trước `[Chưa phát hành]` được đánh theo ngày các nhánh
`dev` được merge vào `master`. Khi gắn tag, đổi tiêu đề mục tương ứng thành số phiên bản.

## [Chưa phát hành]

Thay đổi trên nhánh `dev` sau lần merge cuối vào `master`
([so với `master`](https://github.com/TanNhatCMS/laranas/compare/master...dev)).

### Thêm mới

- Quyền trên thư mục và tệp chuyển sang quan hệ (ReBAC), lưu một lần ở nơi chia sẻ và kế thừa xuống khi
  kiểm tra, thay cho vai trò `Folder.{id}.*` chép vào từng thư mục con:
  - Chia sẻ từng tệp cho từng người (xem hoặc chỉnh sửa); tệp hiện ở "Được chia sẻ với tôi", tìm kiếm và
    ứng dụng Nextcloud của người nhận.
  - Nút "Giới hạn truy cập" trên thư mục con: chỉ người được chia sẻ riêng ở đó và quản trị thư mục cha vào được.
  - Đặt hạn cho mỗi lượt chia sẻ. Hộp thoại Chia sẻ và trang Quyền thư mục cho biết quyền kế thừa từ đâu.
  - API mới `POST /api/v1/access/{show,grant,revoke,restrict,candidates}`.
  - Cần bốn migration `2026_12_30_000100` đến `000400`. Vai trò `Folder.*` cũ được chuyển sang, không ai được
    thêm quyền, trừ admin thư mục cha luôn vào được thư mục con; thư mục con từng ẩn với người của thư mục cha
    được bật giới hạn. Các dòng cũ vẫn giữ trong bảng quyền nhưng không còn được đọc.
- Vai trò tùy chỉnh và quyền hệ thống gán cho người dùng đặt được hạn; quá hạn là mất hiệu lực ngay, tác vụ
  hằng giờ (`laranas:access:expire`) gỡ hẳn và ghi nhật ký.
- Nhật ký kiểm toán hiện giá trị trước → sau và địa chỉ IP cho mọi thay đổi về quyền và chia sẻ.
- Đếm lỗi 403 theo người và mạng: `/admin/health` cảnh báo khi vượt `ACCESS_DENIALS_WARN_PER_HOUR` (mặc định
  50 lần mỗi giờ) và liệt kê 24 giờ gần nhất cho người có quyền xem nhật ký.
- Vai trò và quyền hệ thống, tách khỏi quyền thư mục: `/admin/permissions` liệt kê danh mục quyền cố
  định (người dùng, drive dùng chung, ổ đĩa, giám sát, vận hành), `/admin/roles` gom quyền thành vai
  trò tùy chỉnh, `/admin/users` gán vai trò và quyền thêm cho từng người
  (`POST /api/v1/admin/users/access`, `.../access/update`). Người có quyền thấy đúng các mục quản trị
  tương ứng và API kiểm tra lại quyền đó; đường dẫn quản trị chưa được ánh xạ thì chỉ admin gọi được.
  Hai trang không còn hiện `Folder.*`. Bỏ `POST /api/v1/admin/permissions/{create,update}` vì quyền
  tự đặt tên không có tác dụng; quyền cũ như vậy chỉ còn xóa được. Không cần migration.
- Khu quản trị bổ sung các tính năng còn thiếu:
  - Khóa và mở khóa tài khoản trên `/admin/users` (`POST /api/v1/admin/users/lock`, `{user_id, locked}`).
    Khóa thì thu hồi mọi refresh token, xóa session của người đó, access token còn hạn bị từ chối;
    đăng nhập đúng mật khẩu trả 403. Cần migration `2026_12_25_000100_add_disabled_at_to_users_table`
    (cột `users.disabled_at`) chạy trước bản backend này. Ghi nhật ký `user_locked`/`user_unlocked`.
  - Xem, đặt và tính lại hạn mức dung lượng từng người trên `/admin/users`
    (`POST /api/v1/admin/quota/show` mới, dùng `quota/set` và `quota/recalculate` có sẵn).
  - Trang `/admin/audit-log`: nhật ký kiểm toán, lọc theo người, hành động, loại đối tượng, ngày.
  - Trang `/admin/shared-drives`: tạo drive dùng chung, thêm/đổi vai trò/gỡ thành viên, đặt hạn mức.
  - Trang `/admin/maintenance`: chạy ngay `chunks:gc`, `chunks:reconcile`, `chunks:tier` qua hàng đợi
    (`POST /api/v1/admin/maintenance/runs/create`) và xem lịch sử chạy (`POST /api/v1/admin/maintenance/runs`).
  - Trang `/admin/redirect-rules`: xem quy tắc chuyển hướng (chỉ đọc).
  - Admin thu hồi được liên kết chia sẻ của bất kỳ ai ngay trên `/manager/share-links`; quản lý vẫn chỉ xem.
- Xem trước file Word, Excel, PowerPoint (`docx`, `xlsx`, `pptx`) trong khung xem trước của
  `/my-drive`: `POST /api/v1/file/office-preview` (quyền như `getfile`) đọc nội dung ngay trên
  server bằng `zip` + `quick-xml` sẵn có, không gửi file ra ngoài, không cần LibreOffice. Giữ tiêu
  đề, chữ đậm/nghiêng/gạch chân, danh sách, bảng; trang tính hiện theo ô (ngày theo định dạng ô);
  trang chiếu hiện tiêu đề và chữ. Hình png/jpeg/gif/webp/bmp/svg trong tài liệu và trang chiếu
  được nhúng dạng `data:` (tối đa 40 hình, 8 MiB). Không giữ màu và bố cục. File trên 32 MiB trả
  413, file hỏng hoặc có mật khẩu trả 422; định dạng cũ `doc`/`xls`/`ppt` chưa xem trước được.
- Cùng endpoint xem trước file chữ: `txt`, `log`, `json`, `xml`, `yaml`, `ini` (UTF-8, UTF-16 có
  BOM), `csv`/`tsv` thành bảng (tự nhận dấu `,` `;` tab), Markdown thành tiêu đề, danh sách, bảng,
  khối mã (không bao giờ ra HTML, liên kết chỉ giữ chữ).
- Trang công khai `/s/{token}` cho link chia sẻ (trước đây link do hộp thoại Chia sẻ tạo ra đưa về
  trang đăng nhập): xem file, duyệt thư mục được chia sẻ, xem trước Office/chữ/ảnh, tải xuống khi
  link cho phép. Thêm `POST /api/v1/share/preview` (`{token, file_id?}`, công khai, miễn CSRF như
  các route share khác), cùng điều kiện với `share/content` chế độ xem; `block_download` vẫn xem được.
- Chỉ mục nội dung (`SEARCH_CONTENT_INDEX=true`) đọc thêm `xlsx`, `pptx`, `md`, `csv`, `tsv`, `log`;
  file đã có từ trước chỉ được chỉ mục khi tải lên hoặc ghi đè lần sau.
- AI SDK của Laravel (`laravel::ai`, feature `ai`): cấu hình provider qua các biến `AI_*` trong
  `.env.example`. Chưa có tính năng nào dùng; không có khóa API ứng dụng vẫn chạy bình thường.
- Thông báo trong app (kênh `database`, mỗi người nhận một dòng trong bảng `notifications`):
  `POST /api/v1/notifications` và `POST /api/v1/notifications/read`, hộp thư và widget trên
  dashboard. Gửi đồng bộ, không cần queue worker.
- Khối quản trị theo giao diện Soft UI và dashboard widget theo vai trò tại `/member/dashboard`,
  `/manager/dashboard`, `/admin/dashboard`.
- Ổ đĩa từ xa SFTP (qua `opendal`), đọc và ghi qua một ổ cache local: ghi về cache trước rồi
  `RemoteSyncJob` (mỗi phút) đẩy lên máy chủ từ xa; đọc qua cache, xóa vào hàng đợi. Vai trò
  `storage`/`cache` trên `storage_disks`, bảng `remote_syncs`. Thêm tại `/admin/disks` hoặc trong
  `DISK_SOURCES`: đăng nhập bằng mật khẩu hoặc tệp khóa riêng, chọn cách kiểm tra khóa máy chủ; khóa máy
  chủ không khớp được báo riêng, không lẫn với lỗi sai mật khẩu.
- Ổ đĩa từ xa WebDAV (Nextcloud, Synology, QNAP…) tại `/admin/disks` và trong `DISK_SOURCES`: HTTPS
  hoặc HTTP, cổng, đường dẫn, tài khoản hoặc ẩn danh, thời gian chờ. Dùng chung cache và
  `RemoteSyncJob` với SFTP; tệp được đẩy bằng một `PUT` stream từ đĩa; dung lượng đọc từ quota của máy
  chủ (RFC 4331) khi có.
- Ổ đĩa từ xa FTP tại `/admin/disks` và trong `DISK_SOURCES`: FTPS (explicit TLS, mặc định) hoặc FTP
  thường, cổng, đường dẫn, tài khoản hoặc ẩn danh, thời gian chờ. Dùng chung cache và `RemoteSyncJob`
  với SFTP; ghi đè được cả trên máy chủ không cho đổi tên đè lên tệp cũ.
- Nguồn ổ đĩa khai báo qua `DISK_SOURCES` và `POST /api/v1/admin/disk-sources`: admin chọn một
  nguồn có sẵn khi thêm ổ, khóa bí mật không bao giờ qua giao diện hay API. Các loại nguồn:
  `local`, `amazon_s3`, `s3_compatible`, `r2`, `idrive_e2`, `minio`, `rustfs`, `sftp`.
- Dung lượng thật của ổ S3 lấy từ API của nhà cung cấp (MinIO/RustFS Admin API, ký SigV4; Cloudflare
  R2 qua GraphQL Analytics). Lỗi mạng hay thiếu quyền chỉ ghi log, ổ vẫn dùng được.
- Thư mục gốc trên từng ổ đĩa kèm thành viên (`POST /api/v1/admin/disks/folders`,
  `/disks/folders/create`, `/disks/folders/members`): tệp trong thư mục được đặt lên ổ đó nhờ
  placement rule, quyền thành viên theo `Folder.{id}.{role}` như Drive dùng chung.
- Index thư mục, tệp có sẵn trên một ổ (local, S3 hoặc từ xa) và gán cho người dùng, ở nút **Index dữ
  liệu** của `/admin/disks` (`POST /api/v1/admin/disks/browse`, `/disks/indexes`,
  `/disks/indexes/create`, `/disks/indexes/cancel`; bảng `disk_indexes`, `DiskIndexJob`). Tệp giữ nguyên
  chỗ trên ổ; index lại chỉ thêm tệp mới, có thể chuyển tệp đã index sang người khác.
- `POST /api/v1/getfile` nhận thêm `id` và trả link `/view/file/{id}`, dùng được cho mọi đường dẫn trên
  mọi ổ; `path` vẫn chạy như trước.
- `MEDIA_DISK=disk_<id>` lưu thumbnail lên một ổ của `/admin/disks` (cần `spatie-laravel-medialibrary`
  0.1.14). Ổ còn thumbnail không xóa hay tắt được; di chuyển dữ liệu giữa hai ổ mang theo thumbnail.
- Quota và nhà cung cấp trên ổ đĩa; bảng `maintenance_runs` ghi lần chạy gần nhất của các tác vụ
  bảo trì chunk cho dashboard admin.

### Thay đổi

- Nâng `laravel-rust` (và `laravel-rust-database`) từ 0.5 lên 0.7, cùng các crate Spatie
  (permission 0.1.9, query-builder 0.1.4, responsecache 0.1.6, suspicious-login 0.1.9,
  missing-page-redirector 0.1.4). Từ 0.6 framework tự giới hạn 5 lần kiểm tra mật khẩu mỗi phút cho
  mỗi login và mạng client: lần thứ sáu `POST /api/v1/auth/login` trả 429 (trước đây trả nhầm 401),
  và `LOGIN_MAX_FAILED_ATTEMPTS_PER_MINUTE` lớn hơn 5 không còn tác dụng.
- Gộp 10 migration sửa bảng vào migration tạo bảng tương ứng (bỏ luôn bảng `personal_access_tokens`
  không dùng tới). Database đã có sẵn không bị ảnh hưởng: chỉ cần chạy `migrate` như thường.
- Tối ưu database: `files.size` và `file_versions.size` đổi từ chuỗi sang `BIGINT` (giá trị không phải
  số thành 0), nên quota, dashboard và dung lượng ổ đĩa được tính bằng một câu SQL thay vì đọc mọi
  dòng. Thêm index cho khóa ngoại, `files.path` và thùng rác; unique của `folders`/`files` đổi thứ tự
  thành `(folder_id, name)` để dùng luôn cho việc mở thư mục. API upload qua link chia sẻ
  (`file_requests`) trả `size` là số.
- Nâng `laravel-rust` 0.4.0 → 0.5.0 và đồng bộ theo skeleton v0.5.0 (skills, `APP_LOCALE`,
  `APP_FALLBACK_LOCALE`). Framework nay tự chạy lại một lần truy vấn ngoài transaction khi rớt kết
  nối database.
- Giới hạn đăng nhập sai và `POST /csp-report` tính theo mạng IPv6 `/64` thay vì từng địa chỉ; IPv4
  không đổi.
- Nâng `laravel-rust` 0.3 → 0.4.0 và đồng bộ theo skeleton v0.4.0 (`package.json`, `vite.config.ts`,
  `vitest.config.ts`).
- Gộp trang `/register` và `/user-manager` vào `/admin/users`.
- Handler delta sync (`file-commits`, `files/manifest`) chạy phần việc nặng trên một task riêng,
  tránh tràn stack khi lồng trong request.
- Cảnh báo lúc boot khi chưa nạp được ổ đĩa nêu luôn tên lệnh migrate.
- Test frontend (Vitest) chạy bằng runner của Vite Plus (`vp test`); CI dùng Bun 1.5.0.
- Nâng `spatie-laravel-health` lên 0.1.8 (tương thích `spatie-laravel-package-tools` 0.1.10) và gỡ
  bản vá cục bộ `patches/spatie-laravel-health`.
- Nâng phụ thuộc: Inertia `^3.12`, TypeScript `^7.1.2`, antd `^6.7.4`, `@vitejs/plugin-react`
  `^6.3.1`, Playwright `^1.66.1`, `fast-check` 5, `zip` 9.10.0 và các crate
  `spatie-laravel-*` (Renovate).

### Sửa lỗi

- Lớp tương thích Nextcloud: trang đồng ý của Login Flow v2 cảnh báo rõ khi yêu cầu đến từ mạng
  khác (chống bị lừa bấm "Cho phép" qua link người khác gửi), luồng hết hạn sau 20 phút thay vì 30
  (`NEXTCLOUD_LOGIN_FLOW_TTL_MINUTES`), và Basic auth sai quá 30 lần mỗi phút từ một mạng thì trả 429.
- Nhật ký kiểm toán ghi thêm việc tạo, đổi tên, gán quyền, xóa vai trò và tạo, đổi tên, xóa quyền
  (`role_*`, `permission_*`), hiện trên `/admin/audit-log`.
- Quản trị vai trò: không sửa được quyền của vai trò thư mục (`Folder.*`) qua
  `POST /api/v1/admin/roles/sync-permissions` (400; nút "Gán quyền" bị tắt cho loại vai trò này),
  `permission_ids` phải là quyền có thật và không phải quyền thư mục (400), và tạo vai trò kèm quyền
  chạy trong một transaction, tạo trùng tên cùng lúc trả 400 thay vì 500. Vai trò hệ thống
  (admin, manager, member) vẫn được gán quyền như trước.
- Bỏ file `.pyc` của Spec Kit bị commit nhầm và thêm `__pycache__/`, `*.pyc` vào `.gitignore`.
- Xóa vĩnh viễn một thư mục (kể cả khi dọn thùng rác) xóa tệp trên đúng ổ của từng tệp; trước đây luôn
  xóa theo đường dẫn trên ổ mặc định, nên tệp ở ổ khác bị bỏ lại.
- Ổ chỉ đọc: xóa vĩnh viễn hoặc chuyển tệp đi không còn xóa tệp gốc, và ghi đè nội dung bị từ chối (503).
- Chuyển thư mục: kiểm tra quyền `update` ở thư mục đích (đích không còn thì trả 404), chặn chuyển vào chính
  nó hoặc thư mục con, và báo trùng tên ở thư mục đích bằng 400 thay vì 500. Vai trò trùng với cha cũ được
  gỡ, thành viên của cha mới được thêm; dung lượng được chuyển đúng khi vào hoặc ra drive dùng chung.
- Tràn stack của job thumbnail trên Windows.
- CI sau khi nâng `laravel-rust` 0.4 và `fast-check` 5.

### Tài liệu

- Hướng dẫn cài đặt và vận hành ([`docs/setup.md`](docs/setup.md)), gồm quy trình phát triển hằng
  ngày theo hướng dẫn Development của framework và mục Cài đặt trên Windows (Rust qua rustup;
  PostgreSQL, Bun, Redis qua FlyEnv); file changelog này và README cập nhật theo trạng thái hiện tại.
- Đặc tả trong `.kiro/specs/`: Drive parity, feature proposals (R17/21, quản lý ổ đĩa).

## 2026-12-13 — merge `dev` → `master` (PR #27)

[So với lần merge trước](https://github.com/TanNhatCMS/laranas/compare/d1d320b...c8dc510).

### Thêm mới

- Delta sync ([kế hoạch](docs/ke-hoach-delta-sync.md)), bảy giai đoạn:
  1. Chunk store theo địa chỉ nội dung (`blobs`, `version_chunks`, `file_chunks`).
  2. Các phiên bản tệp lưu trong chunk store.
  3. Khóa lạc quan trên `files.version` và nhật ký `changes`; `POST /api/v1/changes` long-poll,
     `POST /api/v1/changes/cursor`; client có cursor quá cũ nhận `410`.
  4. API upload delta: `POST /api/v1/chunk-negotiations`, `PUT/POST /api/v1/chunks`,
     `POST /api/v1/file-commits`, `POST /api/v1/files/manifest`.
  5. Web upload file qua delta sync (FastCDC ở client); thư mục đang mở làm mới theo thời gian thực.
  6. Bảo trì chunk: `ChunkGcJob` hằng ngày, `ChunkReconcileJob` hằng tuần, `ChunkTierJob` chuyển
     chunk của phiên bản cũ sang ổ `tier=cold`; nén zstd khi tiết kiệm ≥ 10 %; lệnh `laranas:chunks:*`.
  7. Hoàn tất việc chuyển upload trên web sang delta sync; `/api/v1/upload/*` giữ lại cho các client
     API khác.
- Lưu trữ đa ổ đĩa: các bảng `storage_disks`, `disk_migrations`, `placement_rules`, cột `tier` và
  `files.disk_id`; trang `/admin/disks`; thêm, sửa, xóa, đặt ổ mặc định, quét lại, tình trạng sức
  khỏe (`DiskHealthCheckJob`), chuyển tệp giữa các ổ, quy tắc đặt tệp.
- Role toàn cục `manager` và middleware `require_manager_or_admin`; khu vực Manager.
- Chín crate Spatie Rust thành các module tính năng trong `src/modules/`: `response_cache`,
  `query_listing`, `suspicious_login`, `missing_pages`, `health`, `image_optimizer`, `url_signing`,
  `temp_dir`, `csp` (kèm `permission`, `medialibrary`, `activitylog` dùng trực tiếp).
- Giao diện kiểu Drive trên antd 6: trang chủ gợi ý thư mục và tệp, hành vi mục kiểu Drive
  (`Xem thêm` / `Ẩn bớt`), các trang `MyDrive`, `Recent`, `Starred`, `Shared with me`.
- Entry SSR cho Inertia, style antd dưới nonce CSP.

### Thay đổi

- Nâng `laravel-rust` 0.2 → 0.3; dùng meta tag `csp-nonce` của Vite cho nonce của antd.
- Thumbnail: ngừng đọc bản `thumbnails/{id}.png` kiểu cũ, thêm lệnh
  `laranas:thumbnails:regenerate` (chạy trên Tokio worker); dòng Default_Disk đồng bộ với
  `FILESYSTEM_DISK` ở mỗi lần boot.
- Test dùng factories và seed role; test frontend chuyển vào `tests/js`; cargo build trong thư mục
  `target/` của dự án.
- CI build asset frontend trước khi chạy test Rust (test CSP cần `public/build/manifest.json`).
- GitHub Action Claude cho mention `@claude` và chạy thủ công.

### Sửa lỗi

- `/view` trả `503` khi backend lưu trữ không trả lời.
- Xử lý review PR #27 về migration và thời hạn giữ activity log.

## 2026-12-04 — merge `dev` → `master` (PR #10, #15)

[So với commit đầu tiên](https://github.com/TanNhatCMS/laranas/compare/631c6be...d1d320b).

### Thêm mới

- Phiên bản tệp (giữ tối đa `FILE_VERSIONS_LIMIT`, khôi phục phiên bản) và link chia sẻ có token
  (`ShareLink`).
- Dọn thùng rác hằng ngày (`TrashPurgeJob`), response thùng rác kèm số ngày còn lại.
- Thumbnail tạo bằng queue job khi upload ảnh, endpoint thumbnail, bản dự phòng.
- Upload resumable theo phiên (`UploadSession`, `/api/v1/upload/*`), hết hạn phiên upload.
- Giao diện duyệt tệp: shell, lưới và danh sách, panel xem trước và chi tiết, đổi tên tại chỗ, phím
  tắt, kéo thả, hộp thoại xung đột khi upload, sao/chia sẻ và hành động hàng loạt vào thùng rác.
- Nhật ký hoạt động (audit log chỉ admin xem) và bình luận tệp kèm mention.
- Tìm kiếm nâng cao: bộ lọc loại, khoảng thời gian, chủ sở hữu; chỉ mục nội dung txt/pdf/docx lập
  sau khi upload (bật bằng `SEARCH_CONTENT_INDEX`).
- Dashboard admin.
- Drive dùng chung kèm quota và yêu cầu tệp (trang upload công khai `/file-request/{token}`).
- `Dockerfile` và `compose.yaml`; Playwright e2e; pre-commit hook; `.env.testing`.

### Thay đổi

- ID của model và khóa ngoại đổi sang `u64`.
- Test giao diện dùng Vitest.
- Dev script theo dõi cả migration và file SQL; CI dùng image Postgres 19.

## 2026-12-03 — commit đầu tiên

- Port trình quản lý tệp (Laravel PHP 11 + Angular) sang Laravel Rust với Inertia + React +
  TypeScript + Tailwind: thư mục, tệp, thùng rác, shortcut, phân quyền theo thư mục, tìm kiếm không
  phân biệt dấu tiếng Việt, link xem/tải có chữ ký, quản trị người dùng, disk local và S3.
- JWT hai token (access và refresh, xoay vòng, thu hồi cả family khi tái sử dụng refresh token);
  mọi API dưới tiền tố `/api/v1` trong nhóm `web`; guard trả `401` theo envelope của bản gốc.
- CI GitHub Actions (job Rust và job frontend), Renovate, README.
