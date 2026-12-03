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
