# LaraNAS

[![CI](https://github.com/TanNhatCMS/laranas/actions/workflows/ci.yml/badge.svg)](https://github.com/TanNhatCMS/laranas/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)

File manager kiểu NAS, dùng qua giao diện web: quản lý file, thư mục, chia sẻ và phân quyền. File nằm trên ổ local, S3 tương thích (MinIO, RustFS, Cloudflare R2, iDrive e2) hoặc ổ từ xa SFTP, WebDAV, FTP. Xây bằng [Laravel Rust](https://laravel.com/rust/docs/) (Inertia + React), là bản port của file manager Laravel PHP + Angular.

- Cài đặt và vận hành: [docs/setup.md](docs/setup.md)
- Lịch sử thay đổi: [CHANGELOG.md](CHANGELOG.md)

## Tính năng

- File và thư mục: tạo, đổi tên, di chuyển, xóa, thùng rác (tự xóa vĩnh viễn sau 30 ngày), khôi phục, xóa vĩnh viễn; shortcut cho file và thư mục.
- Giao diện kiểu Drive: lưới và danh sách, xem trước, panel thông tin, kéo thả, phím tắt, đổi tên tại chỗ; các trang `Home`, `MyDrive`, `Recent`, `Starred`, `Shared with me`.
- Upload delta sync: file được cắt theo nội dung (FastCDC), chỉ gửi các chunk còn thiếu; nội dung lưu theo địa chỉ nên trùng lặp giữa các phiên bản chỉ giữ một bản, nén zstd khi tiết kiệm đáng kể; thay đổi được đẩy tới các tab đang mở. Nút Mới và kéo-thả dùng delta sync; form tải lên cũ và tạo mục link vẫn gửi multipart lên `POST /api/v1/file/upload`.
- Phiên bản file (mặc định giữ 20) và khôi phục phiên bản cũ.
- Chia sẻ: link có token, có thể đặt hạn dùng; Drive dùng chung (thành viên, vai trò, quota); trang yêu cầu upload công khai `/file-request/{token}`; comment kèm @mention; gắn sao.
- Tìm kiếm không phân biệt dấu tiếng Việt, lọc theo loại, thời gian, chủ sở hữu; chỉ mục nội dung txt/pdf/docx (tùy chọn).
- Thumbnail và xem trước ảnh, tạo bằng queue và tối ưu PNG.
- Lưu trữ nhiều ổ đĩa: local, S3 tương thích, SFTP, WebDAV, FTP; quy tắc đặt file, chuyển file giữa các ổ, index dữ liệu có sẵn trên ổ và gán cho user, phân tầng `hot`/`cold`, kiểm tra sức khỏe, quota theo user và theo Drive dùng chung (`/admin/disks`).
- Phân quyền: vai trò toàn cục `member` / `manager` / `admin` và quan hệ trên từng thư mục và tệp (xem, chỉnh sửa, quản trị; có thể đặt hạn), kế thừa xuống bên dưới trừ khi thư mục con bật "Giới hạn truy cập".
- Bảo mật: JWT hai token cho API kèm session cho web; CSRF; CSP; phát hiện đăng nhập khả nghi kèm lịch sử đăng nhập; nhật ký hoạt động và audit log; health check `/up` và `/health`.
- Quản trị: user, ổ đĩa, health, dashboard widget theo vai trò, thông báo trong app.

## Công nghệ

- Backend: Laravel Rust 0.4, Rust 1.99+, PostgreSQL, Redis (tùy chọn), S3 tương thích.
- Frontend: Inertia v3 + React 19 + TypeScript + Tailwind CSS 4 + antd 6, build bằng Vite Plus.
- Thư viện Spatie Rust cho quyền, activity log, medialibrary, CSP, health, response cache, query builder, suspicious login, redirector, image optimizer, URL signer và temp directory (xem `src/modules/` và `Cargo.toml`).
- Tooling: Bun 1.5, `cargo test`, clippy, rustfmt, Vitest (chạy qua Vite Plus), Playwright.
- CI: GitHub Actions — job Rust (fmt, clippy, test trên PostgreSQL; build asset frontend trước) và job Frontend (bun: install, typecheck, lint/format, build).

## Bắt đầu nhanh

Cần Rust 1.99+, Bun 1.5 và PostgreSQL. Role PostgreSQL cần `CREATEDB` vì `cargo test` tự tạo các database test. `bun run dev` cần thêm Node; không có Node thì chạy tay ba lệnh ở mục [Vận hành](#vận-hành).

Tạo database, chạy bằng tài khoản superuser của PostgreSQL:

```sql
CREATE ROLE laranas LOGIN PASSWORD '<mật-khẩu>' CREATEDB;
CREATE DATABASE laranas      OWNER laranas ENCODING 'UTF8' TEMPLATE template0;
CREATE DATABASE laranas_test OWNER laranas ENCODING 'UTF8' TEMPLATE template0;
```

Rồi:

```bash
git clone https://github.com/TanNhatCMS/laranas.git && cd laranas
bun install
cp .env.example .env        # điền DATABASE_URL, JWT_SECRET, URL_SIGNER_KEY, SEED_ADMIN_PASSWORD, SEED_DEMO_PASSWORD
cargo run -- key:generate   # ghi APP_KEY vào .env
bun run build               # cần cho cargo test và khi chạy tay; bun run dev thì không cần
cargo run -- migrate
cargo run -- laranas:db-seed --demo
bun run dev                 # cần Node; thêm `cargo run -- schedule:work` ở terminal khác
```

Mở [http://127.0.0.1:8000](http://127.0.0.1:8000) và đăng nhập bằng user `admin`, mật khẩu là `SEED_ADMIN_PASSWORD`. Hướng dẫn đầy đủ — các biến bắt buộc, disk S3, Redis, Docker, triển khai, môi trường test, xử lý sự cố — nằm ở [docs/setup.md](docs/setup.md). Chạy `cargo test` cần `.env.testing`: xem [Kiểm thử](#kiểm-thử). Trên Windows, cách cài Rust qua rustup và PostgreSQL, Bun, Redis qua FlyEnv ghi ở mục [Cài đặt trên Windows](docs/setup.md#cài-đặt-trên-windows).

`bun run dev` chạy server, queue worker và Vite dev server. Một bản chạy đầy đủ còn cần scheduler (`cargo run -- schedule:work`, hoặc cron gọi `schedule:run` mỗi phút trên server): thiếu nó thì thùng rác không được dọn, ổ đĩa không được kiểm tra và `/admin/health` báo lỗi.

### Biến bắt buộc khi khởi động

| Biến | Yêu cầu |
| --- | --- |
| `APP_URL` | Origin tuyệt đối, ví dụ `http://localhost:8000` (`.env.example` đã đặt sẵn); dùng để dựng link có chữ ký và làm gốc cho redirect |
| `APP_KEY` | Khóa mã hóa cookie và session; framework cũng dùng nó để ký link xem file (`/view`). Sinh bằng `cargo run -- key:generate` |
| `DATABASE_URL` | `postgres://laranas:<mật-khẩu>@127.0.0.1:5432/laranas` |
| `JWT_SECRET` | ≥ 32 ký tự, `openssl rand -hex 32`; thiếu là app không khởi động |
| `URL_SIGNER_KEY` | ≥ 32 ký tự, `openssl rand -hex 32`; chỉ dùng cho module `url_signing` (link xem lại đăng nhập trong mail cảnh báo), không dùng chung với `APP_KEY` hay `JWT_SECRET` |

`SEED_ADMIN_PASSWORD` chỉ cần khi chạy lệnh seed, không cần khi khởi động. Phần lớn biến khác được
chú giải trong [`.env.example`](.env.example). Các biến chưa có trong file đó
(`SEARCH_CONTENT_INDEX`, `DASHBOARD_DISK_PATH`, `DB_PASSWORD`, `DISKS_MAX_LOCAL_MOUNT_ROOT`) được
nêu trong [docs/setup.md](docs/setup.md).

### Seed database (`laranas:db-seed`)

`laranas:db-seed` seed phần base: role `admin` + user admin + folder gốc `Home` (id=1); `laranas:seed-admin` làm đúng việc đó. Với flag `--demo` (chỉ dùng cho dev), `laranas:db-seed` seed thêm 10 folder con `Demo 1`…`Demo 10` (id 2..11) và 3 user demo `user1`/`user2`/`user3` (lần lượt có role `Folder.2.admin` / `Folder.3.editor` / `Folder.4.viewer`).

- `SEED_ADMIN_PASSWORD` bắt buộc; `SEED_DEMO_PASSWORD` bắt buộc khi có `--demo`, không có mật khẩu mặc định. Đặt trong `.env` hoặc truyền trước lệnh; thiếu thì lệnh dừng trước khi ghi database.
- Chạy lại không đổi số lượng và **không đổi mật khẩu user đã tồn tại** (kể cả admin lẫn user demo); user demo chỉ tồn tại khi chạy với `--demo`. App chưa có lệnh đặt lại mật khẩu riêng.

### Xác thực JWT hai token

API dùng JWT HS256. Login, register và refresh trả một cặp `access_token` + `refresh_token` (`token_type: "bearer"`, `expires_in` tính bằng giây). Access token sống `JWT_TTL` phút (mặc định 1440 = 1 ngày); refresh token sống `JWT_REFRESH_TTL` phút (mặc định 20160 = 14 ngày), tính từ lúc login và không trượt khi xoay vòng.

- Mỗi lần refresh xoay vòng: refresh token cũ bị thu hồi, DB chỉ lưu SHA-256 của `jti`. Tái sử dụng một refresh token đã thu hồi thì thu hồi cả họ token cùng `sid`.
- Logout đưa `jti` của access token vào blacklist trong database và thu hồi refresh token của phiên đó; logout bằng access token đã hết hạn vẫn trả 200.
- Token thiếu claim `typ` (`access`/`refresh`) hoặc `sid` bị từ chối với 401.

### Lưu trữ

`FILESYSTEM_DISK` chọn disk mặc định: `local` (file trong `storage/app/private`) hoặc `s3` (các biến `AWS_*`). App không tự tạo bucket S3. Thêm ổ đĩa, quy tắc đặt file và phân tầng tại `/admin/disks`. Ví dụ `.env` cho disk S3 và cách thêm ổ: [docs/setup.md › Lưu trữ](docs/setup.md#lưu-trữ).

Để trống `REDIS_URL` là tắt Redis: session, cache và queue dùng database.

### Image optimizer (tùy chọn)

Thumbnail PNG được tối ưu qua `spatie-image-optimizer` bằng công cụ dòng lệnh bên ngoài. `Dockerfile` đã cài `optipng` và `pngquant` trong image runtime. Thiếu công cụ nào thì app ghi log và lưu thumbnail chưa tối ưu, không lỗi. Các công cụ còn lại chỉ cần khi mở rộng sang định dạng khác; cài thủ công nếu cần:

| Công cụ | Định dạng | Cài đặt (Debian/Ubuntu) |
| --- | --- | --- |
| `jpegoptim` | JPEG | `apt-get install jpegoptim` |
| `optipng` | PNG | `apt-get install optipng` (đã có trong Dockerfile) |
| `pngquant` | PNG | `apt-get install pngquant` (đã có trong Dockerfile) |
| `svgo` | SVG | `npm install -g svgo` |
| `gifsicle` | GIF | `apt-get install gifsicle` |
| `cwebp` | WebP | `apt-get install webp` |
| `avifenc`, `avifdec` | AVIF | `apt-get install libavif-bin` |

Biến môi trường: `IMAGE_OPTIMIZER_ENABLED`, `IMAGE_OPTIMIZER_TIMEOUT_SECONDS`, `IMAGE_OPTIMIZER_BINARY_PATH` (thư mục chứa các công cụ).

## Module Spatie (`src/modules/`)

Mỗi crate Spatie có một thư mục riêng trong `src/modules/`; `src/app.rs`, `src/console/mod.rs` và `src/routes/areas.rs` chỉ gọi các hàm module xuất ra (`provider`, `configure`, `schedule`, `install`, `routes`).

- `response_cache` — middleware nhóm `web` đặt trước Inertia, chỉ cache `GET /login`, bỏ qua người đã đăng nhập và request có `X-Inertia`. Công khai.
- `query_listing` — danh sách link chia sẻ (Member: của mình; Manager: tất cả, chỉ đọc) và người dùng (Admin), có filter/sort/include theo allowlist.
- `suspicious_login` — đăng nhập đi qua monitor (cookie thiết bị, chấm điểm rủi ro, chặn khi `SUSPICIOUS_LOGIN_BLOCK_ON_HIGH`); job `suspicious-login:prune` chạy hằng ngày; lịch sử cho Member (của mình), Manager, Admin.
- `missing_pages` — quản trị quy tắc chuyển hướng tại `/admin/redirect-rules`; quy tắc lưu trong bảng `redirect_rules` và được đọc khi xử lý trang thiếu. Admin có thể tạo, sửa, xóa qua `/api/v1/admin/redirect-rules/{create,update,delete}`; đích ngoài ứng dụng phải thuộc `MISSING_PAGE_REDIRECTOR_EXTERNAL_ORIGINS`, API không bị chuyển hướng. Chạy migration khi triển khai.
- `health` — `GET /health` (công khai, chỉ trạng thái), `GET /health/json` (cần header `X-Secret-Token`), trang `/admin/health` (Admin). Luôn `only_on_failure=true`; check `crashed` được listener `health/crash.rs` gửi như check lỗi.
- `image_optimizer` — tối ưu thumbnail PNG trong `ThumbnailService`; lỗi hoặc timeout thì giữ bản chưa tối ưu. Không có route.
- `url_signing` — ký URL HMAC-SHA256; dùng cho link xem lại đăng nhập trong mail cảnh báo. **`APP_URL` và `URL_SIGNER_KEY` (≥32 ký tự) bắt buộc khi boot**; test tự dựng app phải đặt cả hai.
- `temp_dir` — thư mục tạm tự xóa khi drop, gốc `TEMP_DIR_ROOT` (mặc định `storage/app/tmp`). Không có route.
- `csp` — crate thứ chín (`spatie-laravel-csp`). Middleware toàn cục đầu tiên, chính sách `Basic` + `fonts.bunny.net` (style/font) + ảnh `blob:`/`data:`. `POST /csp-report` công khai, miễn CSRF, không ghi DB, chỉ ghi log; giới hạn `CSP_REPORT_RATE_LIMIT_PER_MINUTE` mỗi IP. Biến `CSP_REPORT_*` không khai báo thì mặc định `{APP_URL}/csp-report`; khai báo (kể cả rỗng) sẽ ghi đè, rỗng là tắt.

Bốn khu vực (`AREA_ROUTES` trong `src/routes/areas.rs`; component trang nằm ở `resources/js/pages/{member,manager,admin}/`):

| Khu vực | Guard | Trang | API |
| --- | --- | --- | --- |
| Public | không | `/login`, `/health`, `/up`, `/file-request/{token}`; `POST /csp-report` | — |
| Member | `JwtAuth` (API), `Authenticate` (trang) | `/member/dashboard`, `/share-links`, `/security/logins` | `/api/v1/share-links`, `/api/v1/security/logins` |
| Manager | `require_manager_or_admin` | `/manager/dashboard`, `/manager/share-links`, `/manager/login-attempts` | `/api/v1/manager/*` |
| Admin | `require_admin` | `/admin/dashboard`, `/admin/users`, `/admin/login-attempts`, `/admin/health`, `/admin/disks` | `/api/v1/admin/*` |

Lưu ý khi triển khai (cache trang `/login`, bật CSP lần đầu, reverse proxy) nằm ở [docs/setup.md › Đưa lên server](docs/setup.md#đưa-lên-server).

## API

Mọi route API nằm trong nhóm `web` (session + CSRF), tiền tố `/api/v1` — xem `src/routes/web.rs` và `src/routes/api.rs`. Response theo envelope của bản gốc:

```json
{ "success": true, "data": { "..." : "..." } }
```

Lỗi validation trả 400 với `{ "success": false, "message": "..." }`. Route `/api/v1/*` chấp nhận Bearer JWT; không có Bearer thì fallback sang session. `POST /api/v1/auth/refresh` và `POST /api/v1/auth/logout` nằm ngoài nhóm guard để token hết hạn vẫn dùng được.

Upload file từ web (nút Mới, kéo-thả) đi qua delta sync: `POST /api/v1/chunk-negotiations` → `PUT /api/v1/chunks?hash=` → `POST /api/v1/file-commits`; client giữ đồng bộ bằng `POST /api/v1/changes` (long-poll). Upload resumable theo phiên (`/api/v1/upload/*`) dành cho các client API khác. Thiết kế và các giai đoạn nằm ở [docs/ke-hoach-delta-sync.md](docs/ke-hoach-delta-sync.md).

## Kiểm thử

```bash
cargo test                  # feature test và test unit, chạy trên PostgreSQL
cargo test --test unit      # chỉ test unit của src/
cargo clippy --all-targets -- -D warnings  # 0 warning
cargo fmt --check
bun run types:check         # tsc --noEmit
bun run test                # Vitest qua runner Vite Plus, source ở tests/js
bun run check               # lint/format frontend
bun run build
bun run test:e2e            # Playwright: tự `cargo run` nếu chưa có app ở cổng 8000
```

`cargo test` đọc `.env.testing` thay cho `.env` khi file này tồn tại: nó trỏ `DATABASE_URL` sang database test riêng, đặt `JWT_SECRET` và `FILESYSTEM_DISK=local`, giống CI. Thiếu file này thì test chạy với `.env` của dev. Framework tạo bản sao đánh số của database test cho từng test, nên role cần `CREATEDB`. Cần `bun run build` ít nhất một lần vì test CSP render tag Vite. Chi tiết: [Môi trường test](docs/setup.md#môi-trường-test).

## Vận hành

Ba tiến trình của cùng một binary:

| Tiến trình | Dev | Server |
| --- | --- | --- |
| Server | `cargo run` | `./laranas` dưới process manager |
| Queue worker | `cargo run -- queue:work` | `./laranas queue:work` dưới process manager (tùy chọn `--concurrency=N`) |
| Scheduler | `cargo run -- schedule:work` | cron gọi `./laranas schedule:run` mỗi phút |

Chạy tay thì mỗi tiến trình một terminal, và cần `bun run build` trước. Lệnh riêng của app:
`laranas:seed-admin`, `laranas:db-seed`, `laranas:thumbnails:regenerate`,
`laranas:chunks:{gc,reconcile,tier,backfill}`. `cargo run -- list` liệt kê mọi lệnh;
`cargo run -- schedule:list -v` in lịch trình.

Quy trình phát triển hằng ngày (hot reload, lệnh kiểm tra trước khi gửi pull request, quản lý
`target/` và dung lượng ổ đĩa, làm việc với AI agent), checklist deploy, Docker và xử lý sự cố nằm ở
[docs/setup.md](docs/setup.md).

## Trạng thái

- Giới hạn upload: đường multipart (`POST /api/v1/file/upload`) bị chặn trên `UPLOAD_MAX_SIZE_MB` (mặc định 100 MiB, tính trên cả body) với 413. Đường delta sync: mỗi lần gửi tối đa 8 MiB, file mới ghi theo luồng không giới hạn ngoài quota, ghi đè file đã có tối đa 64 MiB.
- Request tới được guard trên `/api/v1/*` luôn trả 401 JSON dạng envelope `{success:false, message:...}` kể cả khi client không gửi `Accept: application/json` (không còn redirect về `/login`); request không có Bearer, không có token XSRF và không gửi `Sec-Fetch-Site: same-origin` sẽ chạm CSRF trước và trả 419 — dạng HTML nếu thiếu `Accept: application/json`, dạng JSON nếu có.
- App chưa khai báo `trust_proxies`: đứng sau reverse proxy, IP của client là IP của proxy.

## Tài liệu

- [docs/setup.md](docs/setup.md) — cài đặt (kèm mục riêng cho Windows), quy trình phát triển hằng ngày, Docker, triển khai, môi trường test, xử lý sự cố
- [CHANGELOG.md](CHANGELOG.md) — lịch sử thay đổi
- [docs/ke-hoach-delta-sync.md](docs/ke-hoach-delta-sync.md) — thiết kế delta sync
- [docs/laranas-drive-parity.md](docs/laranas-drive-parity.md) — so sánh tính năng với Google Drive
- [docs/laranas-compatibility-report.md](docs/laranas-compatibility-report.md) — báo cáo tương thích các thư viện Spatie Rust
- [docs/spatie-rust/](docs/spatie-rust/README.md) — tài liệu tham chiếu các gói Spatie Rust
- [AGENTS.md](AGENTS.md) — quy ước code và các quy tắc riêng của dự án

Chi tiết kế hoạch, thay đổi, kết quả test và phán quyết review nằm trong `.bangiao/` — thư mục nội bộ trên máy người duy trì dự án, không có trong repo.

## Cấu trúc

```
src/app.rs              Cấu hình app, provider, middleware, CSRF
src/routes/             web.rs, api.rs, areas.rs (Area_Route_Map), channels.rs
src/http/handlers/      Handler theo resource: auth, folders, files, drive, share_links, admin_disks, chunk_*, …
src/http/guards.rs      Guard dual-auth JwtAuth
src/http/middleware/    HandleInertiaRequests, require_admin, require_manager_or_admin, BearerSkipsForgery
src/models/             User, Folder, File, Role, Permission, StorageDisk, ShareLink, UploadSession, …
src/services/           permissions, storage, chunk_store, disk_registry, search, quota, thumbnails, …
src/jobs/               thumbnail, content_index, trash_purge, disk_*, chunk_maintenance, remote_sync
src/modules/            Chín crate Spatie Rust, mỗi crate một module
src/config/             filesystems (local/S3), redis, jwt, uploads, sync, disk_sources
database/migrations/    Migration (forward-only)
resources/js/           Trang Inertia React + components
tests/                  Feature test; tests/unit/ test unit; tests/js/ test frontend
e2e/                    Playwright
docs/                   Tài liệu
```

## Giấy phép

MIT — xem [LICENSE.md](LICENSE.md).
