# LaraNAS — File Manager (Laravel PHP 11 + Angular) ported to Laravel Rust

Full-stack Laravel for Rust application with an Inertia + React + TypeScript + Tailwind frontend.
Port of `~/workspace/projects/cloudnas-source/file-manager-main/` (see
`.bangiao/ke-hoach.md` for the port plan and `.bangiao/thay-doi.md` for the
Coder handoff, including every deliberate deviation from the original).

## Project Layout

- `src/app.rs` — Application configuration (`Application::configure()`), migrations, auth, routing, and middleware.
- `src/routes/` — Route definitions (`web.rs`, `api.rs`, `channels.rs`).
- `src/http/handlers/` — Request handlers organized by resource (`auth`, `folders`, `files`, `authorize`, `pages`, `common`).
- `src/http/middleware/` — Application middleware (`HandleInertiaRequests`, `require_admin`, `require_manager_or_admin`, `BearerSkipsForgery`).
- `src/http/{respond,serialize,validate}.rs` — The original `{success, message?, data?}` envelope, JSON serializers, and manual body validation.
- `src/models/` — Database models and factories (`User`, `Folder`, `File`, `FolderShortcut`, `FileShortcut`, `Role`, `Permission`).
- `src/services/` — `permissions` (wrapper over `spatie-laravel-permission`, crates.io `spatie-laravel-permission` 0.1.3; `spatie-laravel-medialibrary` 0.1.6 stores thumbnails only; `permissions/{mod,library}.rs`), `role_policy` (`GlobalRole`/`RolePolicy`, global role of a user), `storage`, `messages` (Vietnamese strings), `accents` (diacritic-insensitive search).
- `src/config/` — Application configuration structs (`filesystems` incl. explicit S3 disk, `redis` gated on non-blank `REDIS_URL`).
- `src/console/` — Console commands (`laranas:seed-admin`).
- `src/events/` & `src/listeners/` — Application events and listeners.
- `database/migrations/` — migrations (26 files, forward-only; exception: the permission migration, see rules).
- `resources/js/pages/` — Inertia React page components (`Login`, `Register`, `Home`, `TrashList`, `UserManager`).
- `resources/js/components/` — `TopMenu`, `MobileNav`, `Spinner`, `MainList`.
- `resources/js/` — frontend source only (pages, components, lib, types). It holds no tests and must never import from `tests/`.
- `tests/js/` — frontend tests (vitest), source must not import tests. Mirrors `resources/js/`; import app code via `@/...`, run with `bun run test`.
- `tests/` — Feature tests (`#[laravel::test]`): `tests/auth.rs`, `tests/folders.rs`.
- `tests/unit/` — Rust unit tests, one crate (`cargo test --test unit`) that calls the public API of the `app` lib; `src/` has no test code (no `#[cfg(test)]`). Integration tests are `tests/*.rs`.

## Environment (local dev, VM)

- Rust 1.99.0, `laravel-rust` 0.1.4, Bun 1.4.5 (`~/.bun/bin/bun`; exec shells run `--norc`, so put `~/.bun/bin` on PATH first, and `source ~/workspace/devtools/env.sh` for cargo).
- PostgreSQL 16.2 on 127.0.0.1:5432 (installed from Ubuntu .deb via `~/workspace/devtools/pg-resolver.py` — apt is unreliable on this VM; script kept in devtools for reinstalls after a VM replace). User `laranas` / DBs `laranas`, `laranas_test` (test-only password, local only).
- Redis 7.4.12 via `~/workspace/bin/oci-run --host-net redis:7-alpine` on 127.0.0.1:6379 (entrypoint bypassed: run `redis-server` directly; see `.bangiao/thay-doi.md`). Registered only when `REDIS_URL` is non-blank; session/cache/queue default to `database`.
- S3 = RustFS 1.0.7 (`~/workspace/devtools/bin/rustfs`, data `~/workspace/devtools/rustfs-data`) on 127.0.0.1:9000/9001, bucket `laranas` (MinIO could not be fetched in this environment). Test creds `minioadmin` / `minioadmin123`, local only.
- `.env` is gitignored and holds the local test values; `.env.example` documents every variable with placeholders.

## Commands

- Run tests: `cargo test` (filter by name, e.g. `cargo test login`). Tests read the gitignored `.env.testing` instead of `.env`: it sets only `DATABASE_URL` (→ `laranas_test`), a test `JWT_SECRET` and `FILESYSTEM_DISK=local`, mirroring CI. Without it, a dev `.env` with `FILESYSTEM_DISK=s3` sends uploads to the real RustFS bucket and storage tests fail (`dot(27).png`).
- Run app commands: `cargo run -- <command>` (e.g. `cargo run -- migrate`, `cargo run -- laranas:seed-admin` with `SEED_ADMIN_PASSWORD` set)
- Lint Rust: `cargo clippy --all-targets` (must be 0 warnings)
- Format Rust: `cargo fmt`
- Typecheck frontend (app + `tests/js`): `bun run types:check`
- Run frontend tests: `bun run test` (vitest)
- Lint/format frontend: `bun run check` / `bun run check:fix`
- Build frontend assets: `bun run build` (or `bun run build:ssr` for SSR)
- Dev server: `cargo run` (http://127.0.0.1:8000); S3 disk: `FILESYSTEM_DISK=s3 AWS_ENDPOINT=http://127.0.0.1:9000 AWS_BUCKET=laranas AWS_ACCESS_KEY_ID=minioadmin AWS_SECRET_ACCESS_KEY=minioadmin123 AWS_DEFAULT_REGION=us-east-1 AWS_USE_PATH_STYLE_ENDPOINT=true cargo run`

## Conventions

- Check the installed framework docs first. Never guess Laravel for Rust APIs from Laravel PHP or other Rust frameworks—use the `writing-laravel-rust-apps` skill to locate and read the exact Markdown docs for the installed `laravel-rust` version.
- Check sibling files before adding new code and match the application's existing patterns. Be disciplined about creating new folders—organize cleanly by domain, keep a model's factory and policy in the same file as the model, and group small sets of events or listeners together rather than splitting every type into its own file.
- Keep handlers lean and resource-oriented, using standard CRUD actions (`index`, `show`, `create`, `store`, `edit`, `update`, `destroy`). When an operation doesn't fit those verbs, create a focused sub-resource handler module rather than adding custom verb functions to an existing resource.
- Write expressive, direct, idiomatic Rust. Favor clear domain names, short cohesive functions, and shallow structure over layers of indirection (no speculative repositories or abstract wrappers). Use comments sparingly—only for a non-obvious *why*, never to narrate what the code does.
- Keep tests straightforward and focused on app behavior. Write HTTP feature tests (`app.get`, `app.post`, etc.) with subsystem fakes (`queue::fake`, `mail::fake`, etc.), and test jobs, listeners, and scheduled logic directly in their own test files. Verify changes with real tests rather than throwaway scripts, and do not test framework behavior itself.

## LaraNAS-specific rules (learned while porting)

- **All API routes live in the `web` group** (session + CSRF), registered under prefix `/api/v1` from `src/routes/web.rs`. The framework's `api` group is stateless, so the session guard does not run there. `src/routes/api.rs` only *defines* the routes.
- **JWT 2-token (vong 2-token, 2026-12-03).** Login/register/refresh return `respondWithTokenPair` (`access_token` + `refresh_token` / `token_type:"bearer"` / `expires_in` = 86.400s). Access TTL 1440 phút (1 ngày), refresh TTL 20160 phút (14 ngày, mốc tuyệt đối từ login, không trượt khi xoay vòng). Claims thêm `typ: "access"|"refresh"` + `sid` (uuid v4, chung cho cặp token, giữ nguyên qua xoay vòng); token cũ thiếu 2 claim này decode fail → 401. Refresh token lưu DB bảng `refresh_tokens` chỉ dưới dạng SHA-256 hex của `jti` (không lưu token thô); `POST /api/v1/auth/refresh` chỉ nhận refresh token, xoay vòng, tái sử dụng token đã thu hồi thì thu hồi cả family `sid`. `/api/v1/*` uses one dual-auth guard `JwtAuth` (`src/http/guards.rs`): Bearer present → JWT only (no session fallback on failure) + chỉ chấp nhận `typ == "access"`; no Bearer → session fallback. `POST /api/v1/auth/refresh` và `POST /api/v1/auth/logout` sit OUTSIDE the guard group (the guard would 401 an expired token before the handler runs); logout tự xác thực: Bearer access → blacklist `jti` + thu hồi refresh theo `sid`, Bearer refresh → thu hồi trực tiếp row đó, Bearer sai → 401 không xóa session, guest → 401 — nhờ đó logout bằng access token hết hạn vẫn 200 (F1 đã giải quyết). CSRF is skipped only when a Bearer is present (`BearerSkipsForgery`, `src/app.rs`); `login` + `refresh` are exempt via `.without_middleware`, `logout` KHÔNG miễn (session logout vẫn cần XSRF). FE keeps the session and never stores/sends the token. `JWT_SECRET` (≥32 chars) is required — the app won't boot without it.
- **Manual validation, 400 envelope.** Handlers read `request.parse::<Value>()` and return `{success:false, message:<first error>}` with 400 — framework `Valid<T>` returns 422, which breaks the original contract. Exception: `POST /api/v1/file/upload` must use `Valid<UploadInput>` because `request.parse()` only reads *non-file* input; malformed scalar types there return the framework's 422.
- **No `#[policy]`.** Framework policies are sync `-> bool` and cannot query the DB; Spatie-style permission checks are explicit in handlers via `check_folder_permission`.
- **Tạo user test qua đường của app, KHÔNG insert tay vào `model_has_roles` (vụ tester_tmp 403, 2026-12-03).** Mọi truy vấn quyền đều lọc đúng 3 trường: `role_id` của dòng role có `guard_name='api'`, `model_type` đúng `App\Models\User` (một gạch chéo — trong code Rust ghi `"App\\Models\\User"`), `model_id` đúng id user. Insert tay bằng SQL dễ lệch một trong ba (hai gạch chéo trong `model_type`, `role_id` trỏ sang dòng role trùng tên khác guard — migration chỉ unique `(name, guard_name)`, hoặc insert nhầm DB `laranas` vs `laranas_test`) → user nhìn bằng mắt vẫn có role nhưng mọi check quyền đều không nhận ra, upload 403 trong khi `check_folder_permission` không sai. Tạo user test bằng `assign_role` hoặc `laranas:db-seed --demo` (user1 → Folder.2.admin, user2 → Folder.3.editor, user3 → Folder.4.viewer). Câu kiểm chứng: `SELECT r.name, r.guard_name, m.model_type FROM model_has_roles m JOIN roles r ON r.id = m.role_id WHERE m.model_id = <id>` — phải ra `guard_name='api'` và `model_type='App\Models\User'`.
- **Permissions = wrapper over `spatie-laravel-permission` (crates.io 0.1.3).** Code chỉ gọi `src/services/permissions/mod.rs`; `library.rs` gọi thư viện. Backend `legacy` và công tắc `PERMISSIONS_BACKEND` đã được gỡ (Task 17.2); rollback nay là khôi phục `legacy.rs` từ git. Giữ guard `api` và `model_type = "App\\Models\\User"`; tạo user test qua `assign_role` / `laranas:db-seed --demo` (xem rule trên). **Ghi vào 5 bảng permission (`roles`, `permissions`, `model_has_roles`, `model_has_permissions`, `role_has_permissions`) chỉ qua wrapper**; gate test: `tests/permissions_p55_single_writer.rs`. Fixture duy nhất được ngoại lệ: `tests/migration_preservation_prop.rs`, `tests/permissions_old_schema.rs`. Migration `2024_07_18_205049` gọi `spatie_permission::migrate(tx)`: ngoại lệ của luật forward-only (user đã xác nhận). Migration nào đọc `laravel::config()` phải chạy trong app scope đã boot.
- **CSRF:** the `XSRF-TOKEN` cookie holds the *encrypted* token; clients must send it back URL-decoded in `X-XSRF-TOKEN` (see `resources/js/lib/api.ts`). `curl` smoke tests must URL-decode the cookie value (`%3D` -> `=`), or send `Sec-Fetch-Site: same-origin`.
- **Signed file URLs:** `POST /api/v1/getfile` takes the file's *basename* (FE strips `files/` first); the signed `/view/{base64}` route prepends `files/` again. Never double the prefix.
- **Activity log = write path via `spatie-laravel-activitylog` 0.2.4.** `ActivityLogService::insert_row` ghi qua `ActivityLog`; provider đăng ký với `.without_migrations()` (bảng `activity_log` do migration LaraNAS sở hữu, migration thư viện không bao giờ chạy); đọc/lọc giữ SQL riêng; `activitylog:clean` giữ 3650 ngày (`src/app.rs`); bản ghi không có properties lưu `[]`.
- **Activity log = write path via `spatie-laravel-activitylog` 0.2.4.** `ActivityLogService::insert_row` ghi qua `ActivityLog`; provider đăng ký với `.without_migrations()` (bảng `activity_log` do migration LaraNAS sở hữu, migration thư viện không bao giờ chạy); đọc/lọc giữ SQL riêng; `activitylog:clean` giữ 3650 ngày (`src/app.rs`); bản ghi không có properties lưu `[]`.
- **Medialibrary = thumbnails only** (collection `thumbnail` of `File`, `src/services/thumbnails.rs`): every permanent delete calls `ThumbnailService::forget_media` in its transaction; cleanup jobs run on `MEDIA_QUEUE` (default `default`), thumbnail objects on `FILESYSTEM_DISK` (`MEDIA_DISK` only sets the package default; unset = `FILESYSTEM_DISK`).
- **Soft-delete is manual:** `deleted_at` is just a column; models implement `soft_delete`/`restore`/`force_delete` themselves.
- **Raw `db::table().insert()` does NOT set timestamps** (unlike `create!`); pass `created_at`/`updated_at` explicitly or the next model read fails decoding a NULL `Timestamp`.
- **Schema builder differences from Laravel PHP:** `.constrained()` takes no table argument; `.index([...])` / `.primary([...])` take no name argument (chain `.name("...")`); foreign keys use `.references("table", ["id"])` (no `.on(...)`).
- **`#[laravel::input]` structs used with `Valid<T>` need `#[validate(authenticated)]`** (or another authorize rule) and must be `pub` when the handler is `pub`.
- **Migrations are forward-only** (trừ migration permission ở trên); `folders.permission` is a VARCHAR CSV (MySQL SET does not exist on PG).
- **Commit identity (global law):** every commit in every repo is `KietNT <113796420+TanNhatCMS@users.noreply.github.com>` — never the Jarvis identity. This repo has no commits yet; do not commit/push unless the user asks.

## Skills

Load the relevant skill under `.agents/skills/` when working on these areas:

- `writing-laravel-rust-apps` — Locating version-matched framework docs, application structure, resource handlers, action functions, and Rust style.
- `database-and-models` — Models, typed queries, relationships, forward-only migrations, schema builder, and factories.
- `validation-and-input` — Typed request bodies (`Valid<T>`), query structs (`Query<T>`), authorization hooks, and custom rules.
- `auth-and-authorization` — Session/request authentication, auth pages, `#[policy]` structs, and permission checks.
- `queues-and-workflows` — Queued jobs, durable workflows, events, listeners, and scheduled tasks.
- `testing-laravel-rust-apps` — Writing feature tests, database/factory/seeder setup, faking subsystems, and testing jobs and scheduled code directly.
- `inertia-frontend` — Building Inertia v3 + React + TypeScript pages, forms, shared props, and Vite Plus assets.
- `upgrading-laravel-rust` — Upgrading `laravel-rust` to the latest release and applying applicable changes from the bundled `docs/upgrade.md`.
