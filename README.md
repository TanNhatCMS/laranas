# LaraNAS

[![CI](https://github.com/TanNhatCMS/laranas/actions/workflows/ci.yml/badge.svg)](https://github.com/TanNhatCMS/laranas/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)

File manager kiểu NAS, chạy trên disk S3 — quản lý file, thư mục, chia sẻ và phân quyền qua giao diện web, xây bằng [Laravel Rust](https://laravel.com/rust/docs/) (Inertia + React).

## Tính năng

- Quản lý file và thư mục: tạo, đổi tên, di chuyển, xóa, thùng rác, khôi phục, xóa vĩnh viễn.
- Shortcut cho file và thư mục.
- Phân quyền theo thư mục (kiểu Spatie): vai trò `viewer` / `editor` / ..., quyền kế thừa xuống thư mục con.
- Tìm kiếm không phân biệt dấu tiếng Việt.
- Link xem/tải file có chữ ký, hết hạn theo thời gian.
- Quản trị người dùng: tạo/sửa/xóa user, phân trang, gán vai trò trong thư mục.
- Lưu trữ: disk local hoặc S3 tương thích (MinIO / RustFS), chuyển đổi bằng `FILESYSTEM_DISK`.
- Xác thực kép: JWT (Bearer) cho API + session cho giao diện web.

## Công nghệ

- Backend: Laravel Rust 0.1.4, Rust 1.99, PostgreSQL 16, Redis (tùy chọn), S3.
- Frontend: Inertia v3 + React 19 + TypeScript + Tailwind CSS 4, Vite Plus.
- Tooling: Bun 1.4.5, `cargo test` / clippy / rustfmt.
- CI: GitHub Actions — job Rust (fmt, clippy, test trên PostgreSQL) và job Frontend (bun: install, typecheck, check, build).

Các crate Spatie bổ sung (responsecache, query-builder, suspicious-login, missing-page-redirector, health, image-optimizer, url-signer, temporary-directory, csp) đều khai báo `laravel-rust >=0.1.0, <1.0` (riêng `spatie-laravel-csp`: `>=0.1.4, <1.0`), nên không có xung đột khoảng phiên bản với `laravel-rust` 0.2.

## Yêu cầu

- Rust 1.99+ (`rustup` toolchain stable mới nhất dùng được)
- Bun 1.4.5
- PostgreSQL 16 (tạo database + user riêng, xem `.env.example`)
- Tùy chọn: Redis 7+ và S3 tương thích (MinIO hoặc RustFS) nếu muốn dùng disk S3.

## Chạy local

```bash
git clone https://github.com/TanNhatCMS/laranas.git
cd laranas

cp .env.example .env
# Sửa .env: DATABASE_URL trỏ PostgreSQL của bạn,
# và đặt JWT_SECRET (xem mục dưới) — thiếu là app không boot.

bun install
bun run build

cargo run -- migrate
SEED_ADMIN_PASSWORD=<mat-khau-manh> cargo run -- laranas:seed-admin

cargo run
# Mở http://localhost:8000
```

### Seed database (`laranas:db-seed`)

`laranas:seed-admin` (trên) chỉ seed base: role `admin` + user admin + folder gốc `Home` (id=1). Lệnh đầy đủ `laranas:db-seed` làm đúng việc đó, và với flag `--demo` (chỉ dùng cho dev) thì seed thêm 10 folder con `Demo 1`…`Demo 10` (id 2..11) + 3 user demo `user1`/`user2`/`user3` (lần lượt có role `Folder.2.admin` / `Folder.3.editor` / `Folder.4.viewer`):

```bash
SEED_ADMIN_PASSWORD=<mat-khau-manh> cargo run -- laranas:db-seed
SEED_ADMIN_PASSWORD=<mat-khau-manh> SEED_DEMO_PASSWORD=<mat-khau-manh> cargo run -- laranas:db-seed --demo
```

- `SEED_ADMIN_PASSWORD` bắt buộc; `SEED_DEMO_PASSWORD` bắt buộc khi có `--demo`, không có mật khẩu mặc định. Thiếu thì lệnh dừng trước khi ghi database.
- Chạy lại không đổi số lượng và **không đổi mật khẩu user đã tồn tại** (kể cả admin lẫn user demo); user demo chỉ tồn tại khi chạy với `--demo`.

### JWT_SECRET (bắt buộc)

App dùng JWT HS256 cho API. `JWT_SECRET` phải có ít nhất 32 ký tự, sinh bằng:

```bash
openssl rand -hex 32
```

Đặt giá trị đó vào `.env`. Mặc định theo bản gốc: access token sống 144000 phút (100 ngày), refresh 20160 phút (14 ngày, tính từ `iat` gốc). Đăng xuất đưa `jti` của token vào blacklist trong database.

### Dùng disk S3

```bash
FILESYSTEM_DISK=s3 \
AWS_ENDPOINT=http://127.0.0.1:9000 \
AWS_BUCKET=laranas \
AWS_ACCESS_KEY_ID=<key> \
AWS_SECRET_ACCESS_KEY=<secret> \
AWS_DEFAULT_REGION=us-east-1 \
AWS_USE_PATH_STYLE_ENDPOINT=true \
cargo run
```

Để trống `REDIS_URL` là tắt Redis (không tự fallback về `127.0.0.1:6379`); session/cache/queue khi đó dùng database.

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
- `missing_pages` — redirect URL cũ qua middleware toàn cục; `GET /api/v1/admin/redirect-rules` (Admin, chỉ đọc). `LEGACY_REDIRECTS` hiện **để trống**.
- `health` — `GET /health` (công khai, chỉ trạng thái), `GET /health/json` (cần header `X-Secret-Token`), trang `/admin/health` (Admin). Luôn `only_on_failure=true`; check `crashed` được listener `health/crash.rs` gửi như check lỗi.
- `image_optimizer` — tối ưu thumbnail PNG trong `ThumbnailService`; lỗi hoặc timeout thì giữ bản chưa tối ưu. Không có route.
- `url_signing` — ký URL HMAC-SHA256; dùng cho link xem lại đăng nhập trong mail cảnh báo. **`APP_URL` và `URL_SIGNER_KEY` (≥32 ký tự) bắt buộc khi boot**; test tự dựng app phải đặt cả hai.
- `temp_dir` — thư mục tạm tự xóa khi drop, gốc `TEMP_DIR_ROOT` (mặc định `storage/app/tmp`). Không có route.
- `csp` — crate thứ chín (`spatie-laravel-csp`). Middleware toàn cục đầu tiên, chính sách `Basic` + `fonts.bunny.net` (style/font) + ảnh `blob:`/`data:`. `POST /csp-report` công khai, miễn CSRF, không ghi DB, chỉ ghi log; giới hạn `CSP_REPORT_RATE_LIMIT_PER_MINUTE` mỗi IP. Biến `CSP_REPORT_*` không khai báo thì mặc định `{APP_URL}/csp-report`; khai báo (kể cả rỗng) sẽ ghi đè, rỗng là tắt.

Bốn khu vực:

| Khu vực | Guard | Trang (`resources/js/pages/`) |
| --- | --- | --- |
| Public | không | `/login`, `/health`, `/health/json`, `POST /csp-report` |
| Member | `JwtAuth` (API), `Authenticate` (trang) | `member/ShareLinks`, `member/LoginHistory` |
| Manager | `require_manager_or_admin` (`/api/v1/manager/*`) | `manager/ShareLinks`, `manager/LoginAttempts` |
| Admin | `require_admin` (`/api/v1/admin/*`) | `admin/Users`, `admin/LoginAttempts`, `admin/Health` |

Bảng route đầy đủ nằm ở `src/routes/areas.rs`.

Lưu ý khi triển khai:

- Chạy `responsecache:clear` mỗi lần deploy đổi giao diện trang `/login` hoặc asset frontend, vì HTML `/login` được cache tối đa `RESPONSE_CACHE_LIFETIME_SECONDS`.
- CSP: khi lần đầu bật, đặt `CSP_REPORT_ONLY=true` để chỉ báo cáo (không chặn), xem log `csp violation reported`, chỉnh chính sách rồi mới chuyển về `false`.
- Nonce và cache: khi nonce CSP đang bật, `response_cache` không cache trang (nonce nằm trong HTML và header, cache sẽ phát lại nonce cũ). Không đặt cache ở reverse proxy cho HTML có nonce.
- Reverse proxy nên giới hạn body của `POST /csp-report` (giới hạn mặc định của framework là 2 MB; handler từ chối trên 16 KiB bằng 413).
- URL S3 presigned ở origin khác cần thêm `media-src`/`frame-src`/`connect-src` vào `EXTRA_SOURCES`.
- Tiến trình bị chết giữa chừng có thể để lại thư mục trong `storage/app/tmp` (đã gitignore); xóa tay được khi không có request đang chạy.

## API

Mọi route API nằm trong nhóm `web` (session + CSRF), tiền tố `/api/v1` — xem `src/routes/web.rs` và `src/routes/api.rs`. Response theo envelope của bản gốc:

```json
{ "success": true, "data": { "..." : "..." } }
```

Lỗi validation trả 400 với `{ "success": false, "message": "..." }`. Route `/api/v1/*` chấp nhận Bearer JWT; không có Bearer thì fallback sang session. `POST /api/v1/auth/refresh` nằm ngoài nhóm guard để token hết hạn vẫn refresh được.

## Kiểm thử

```bash
cargo test            # 59 test, chạy trên PostgreSQL thật
cargo clippy --all-targets   # phải 0 warning
cargo fmt --check
bun run types:check   # tsc --noEmit
bun run check         # lint/format frontend
bun run build
```

Test đọc `.env` local (không dùng `.env.testing`); cần `JWT_SECRET` và `DATABASE_URL` hợp lệ thì test mới chạy được.

## Cấu trúc

```
src/app.rs            Cấu hình app, middleware, CSRF
src/routes/           web.rs, api.rs, channels.rs
src/http/handlers/    auth, folders, files, authorize, pages
src/http/guards.rs    Guard dual-auth JwtAuth
src/models/           User, Folder, File, Shortcut, Role, Permission
src/services/         permissions, storage, messages, accents
src/config/           filesystems (local/S3), redis, jwt
database/migrations/  10 migration, forward-only
resources/js/         Pages Inertia React + components
tests/                auth, folders, files, jwt, admin, search
```

Chi tiết kế hoạch, thay đổi, kết quả test và phán quyết review nằm trong `.bangiao/` — thư mục này không commit lên GitHub.

## Trạng thái

Laravel Rust vẫn đang beta (0.1.x), nên một số giới hạn của framework còn nguyên: upload multipart tối đa 100 MiB (mặc định, chỉnh bằng `UPLOAD_MAX_SIZE_MB`; vượt quá sẽ bị từ chối 413). Request tới được guard trên `/api/v1/*` luôn trả 401 JSON dạng envelope `{success:false, message:...}` kể cả khi client không gửi `Accept: application/json` (không còn redirect về `/login`); request không có Bearer, không có token XSRF và không gửi `Sec-Fetch-Site: same-origin` sẽ chạm CSRF trước và trả 419 — dạng HTML nếu thiếu `Accept: application/json`, dạng JSON nếu có.

## Giấy phép

MIT — xem [LICENSE.md](LICENSE.md).
