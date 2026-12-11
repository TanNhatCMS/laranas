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
- `src/modules/` — one Feature_Module per Spatie crate (see "Spatie Rust crates" below). `src/routes/areas.rs` holds the Area_Route_Map (`AREA_ROUTES`, `mount_api_*`, `mount_pages`).
- `database/migrations/` — migrations (26 files, forward-only; exception: the permission migration, see rules).
- `resources/js/pages/` — Inertia React page components (`Login`, `Register`, `Home`, `TrashList`, `UserManager`).
- `resources/js/components/` — `TopMenu`, `MobileNav`, `Spinner`, `MainList`.
- UI kit: `antd` 6 + `@ant-design/icons`, wrapped once in `AntdProvider` (inside `PersistentLayout`, locale `vi_VN`). antd injects CSS-in-JS `<style>` tags, so `AntdProvider` passes the CSP nonce read from `<meta property="csp-nonce" nonce="…">` in `resources/views/app.html` (Vite's convention; the `nonce` attribute is hidden from page scripts, unlike `content`); keep that meta tag — `tests/csp_nonce_prop.rs` relies on it when no Vite tags are rendered (CI builds no assets). Role dashboards (handlers in `src/http/handlers/dashboard.rs`, data from `RoleDashboard` in `src/services/dashboard.rs`): `/member/dashboard` (`personal`), `/manager/dashboard` (`team`), `/admin/dashboard` (`system` + `team`), all Area_Route_Map rows; `GET /dashboard` only redirects to the caller's page. Header nav is `NAV_GROUPS` in `TopMenu.tsx` (antd `Menu`, grouped dropdowns); add new pages there and to `ROUTE_LINKS` for `MobileNav`. antd tests in jsdom need `stubAntdBrowserApis()` from `tests/js/antdEnv.ts`. File pages (`/` Home, `/my-drive` MyDrive, `/recent`, `/starred`, `/shared-with-me`) share the Drive-style shell `components/drive/DriveLayout.tsx` (sidebar with Mới/nav/storage, top search); `/` is the welcome page (suggested folders/files from `POST /api/v1/recent`, `?q=` global search), the folder browser lives at `/my-drive` (`?folder=<id>`, `?view=trash`, `?new=folder|upload|link`). Drive-view items carry `location` (parent folder name). The ⓘ button toggles `components/drive/InfoPanel.tsx` (right column of `DriveLayout`, open state in localStorage `laranas.infoPanel`, Alt+V then D); `BrowserShell` drives it through `infoOpen`/`onInfoOpenChange`/`onSelectedItemChange` (without them it falls back to the old `DetailsPanel` overlay). Search `type` also accepts the extension categories `spreadsheet`, `presentation`, `pdf`, `archive` (`EXTENSION_CATEGORIES` in `src/services/search.rs`). Avoid antd components that use responsive hooks (`Avatar`, `Grid`) inside `ItemRow`/`MainList`: their many jsdom tests have no `matchMedia`. Avoid `to_char` in SQL: it fails on the Windows dev Postgres (locale); cast with `::date::text` instead.
- `resources/js/` — frontend source only (pages, components, lib, types). It holds no tests and must never import from `tests/`.
- `tests/js/` — frontend tests (vitest), source must not import tests. Mirrors `resources/js/`; import app code via `@/...`, run with `bun run test`.
- `tests/` — Feature tests (`#[laravel::test]`): `tests/auth.rs`, `tests/folders.rs`.
- `tests/unit/` — Rust unit tests, one crate (`cargo test --test unit`) that calls the public API of the `app` lib; `src/` has no test code (no `#[cfg(test)]`). Integration tests are `tests/*.rs`.

## Environment (local dev, VM)

- Rust 1.99.0, `laravel-rust` 0.3.0, Bun 1.4.5 (`~/.bun/bin/bun`; exec shells run `--norc`, so put `~/.bun/bin` on PATH first, and `source ~/workspace/devtools/env.sh` for cargo).
- PostgreSQL 16.2 on 127.0.0.1:5432 (installed from Ubuntu .deb via `~/workspace/devtools/pg-resolver.py` — apt is unreliable on this VM; script kept in devtools for reinstalls after a VM replace). User `laranas` / DBs `laranas`, `laranas_test` (test-only password, local only).
- Redis 7.4.12 via `~/workspace/bin/oci-run --host-net redis:7-alpine` on 127.0.0.1:6379 (entrypoint bypassed: run `redis-server` directly; see `.bangiao/thay-doi.md`). Registered only when `REDIS_URL` is non-blank; session/cache/queue default to `database`.
- S3 = RustFS 1.0.7 (`~/workspace/devtools/bin/rustfs`, data `~/workspace/devtools/rustfs-data`) on 127.0.0.1:9000/9001, bucket `laranas` (MinIO could not be fetched in this environment). Test creds `minioadmin` / `minioadmin123`, local only.
- **Reverse proxy:** the server closes connections idle for `SERVER_IDLE_TIMEOUT` seconds (default 75; `0` disables). Keep it above the upstream idle timeout of any reverse proxy or load balancer in front of LaraNAS, so the proxy never reuses a connection that is closing.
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
- **Permissions = wrapper over `spatie-laravel-permission` (crates.io 0.1.3).** Code chỉ gọi `src/services/permissions/mod.rs`; `library.rs` gọi thư viện. Backend `legacy` và công tắc `PERMISSIONS_BACKEND` đã được gỡ (Task 17.2); rollback nay là khôi phục `legacy.rs` từ git. Giữ guard `api` và `model_type = "App\\Models\\User"`; tạo user test qua `assign_role` / `laranas:db-seed --demo` (xem rule trên). **Ghi vào 5 bảng permission (`roles`, `permissions`, `model_has_roles`, `model_has_permissions`, `role_has_permissions`) chỉ qua wrapper**; gate test: `tests/permissions_p55_single_writer.rs`. Fixture duy nhất được ngoại lệ: `tests/migration_preservation_prop.rs`, `tests/permissions_old_schema.rs`, cùng ba fixture của scanner (chuỗi SQL thô và ghi model chỉ xuất hiện làm đầu vào cho scanner): `tests/modules_single_writer.rs`, `tests/modules_single_writer_prop.rs`, `tests/support/single_writer.rs`. Migration `2024_07_18_205049` gọi `spatie_permission::migrate(tx)`: ngoại lệ của luật forward-only (user đã xác nhận). Migration nào đọc `laravel::config()` phải chạy trong app scope đã boot.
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

## Spatie Rust crates (`src/modules/`)

Convention: one folder per crate (`mod.rs` exports `provider()`, `configure(config, env)`, `schedule(..)`/`install(..)`/`routes` as needed). `src/app.rs`, `src/console/mod.rs` and `src/routes/` name a module only through those exported functions. Writes to the permission tables and the activity log stay behind their wrappers (gate test `tests/modules_single_writer.rs`).

- `response_cache` (`spatie-laravel-responsecache` 0.1.4) — `CachePublic` is **web-group middleware** appended in `src/app.rs` *before* Inertia (not route-level). Caches only `GET /login` (`CACHEABLE_PATHS`), and bypasses signed-in users and requests with `X-Inertia`, and also bypasses (never caches) while a CSP nonce is active (`csp::nonce_active()`), since a cached body would replay a stale nonce. Public area.
- `query_listing` (`spatie-laravel-query-builder` 0.1.2) — provider + `configure` in `app.rs`; listing handlers behind `routes::{member,manager,admin}`: share links (Member own / Manager read-only all) and admin users. Member, Manager, Admin.
- `suspicious_login` (`spatie-laravel-suspicious-login` 0.1.3) — provider, `DeviceCookie` in the `web` group, `authenticate` used by the login handler, `suspicious-login:prune` daily in `src/console/mod.rs`; login-history routes for Member (own), Manager and Admin; warning mail carries a link signed by `url_signing`.
- `missing_pages` (`spatie-laravel-missing-page-redirector` 0.1.2) — provider + `install` (global middleware, nothing installed on invalid `APP_URL`); `GET /api/v1/admin/redirect-rules` read-only, Admin. `LEGACY_REDIRECTS` ships **empty**.
- `health` (`spatie-laravel-health` 0.1.6) — provider (`.without_migrations()`, table `health_history` is a LaraNAS migration), schedule via `modules::health::schedule`; `GET /health` and `GET /health/json` (token `X-Secret-Token`) are public, `/admin/health` page is Admin. `configure` forces `only_on_failure=true`; the library does not notify for `crashed` checks, so the LaraNAS listener `health/crash.rs` re-sends them as failed through the library throttle.
- `image_optimizer` (`spatie-image-optimizer` 1.0.3) — no provider; used by `ThumbnailService::generate` (`src/services/thumbnails.rs`) for PNG thumbnails only; falls back to the unoptimized bytes on any failure or timeout. Admin sees tool status on `/admin/health`.
- `url_signing` (`spatie-url-signer` 1.0.1) — `UrlSigning` singleton registered in `app.rs`, HMAC-SHA256 only; used by the `suspicious_login` review link. **`APP_URL` and `URL_SIGNER_KEY` (≥32 chars) are required at boot.** Tests that build their own app (not via `src/testing.rs`) must set both.
- `temp_dir` (`spatie-temporary-directory` 1.0.2) — `scratch()`/`scratch_in(root)` under `TEMP_DIR_ROOT` (default `storage/app/tmp`), deleted on drop; used by `image_optimizer`. No routes.
- `csp` (`spatie-laravel-csp`) — `provider()`, `configure` and `install` in `src/app.rs`; `install` adds `AddCspHeaders` as the **first global middleware**, wrapped by a guard that skips CSP (with a warning) when the provider is missing. Enforces `Basic` + `EXTRA_SOURCES` (`fonts.bunny.net` for style/font, `blob:` and `data:` for img). `CSP_REPORT_ONLY=true` moves the same policy to the report-only header. Absent `CSP_REPORT_*` vars default to `{APP_URL}/csp-report` (endpoint `laranas`); setting one, even empty, overrides it. `POST /csp-report` is Public, CSRF-exempt, rate limited per IP (`CSP_REPORT_RATE_LIMIT_PER_MINUTE`), logs via `tracing` and does no DB writes. `response_cache` bypasses while a nonce is active. `src/testing.rs` defaults `CSP_ENABLED=false`: tests that need CSP must set it. Presigned S3 URLs on another origin would need `media-src`/`frame-src`/`connect-src` additions to `EXTRA_SOURCES`.

Areas (Role_Guard → Area_Page location):

- Public — no guard (`/login`, `/health`, `/health/json`, `POST /csp-report`). 
- Member — `JwtAuth` for API; pages in `resources/js/pages/member/` (`ShareLinks`, `LoginHistory`).
- Manager — `/api/v1/manager/*` behind `require_manager_or_admin`; pages in `resources/js/pages/manager/` (`ShareLinks`, `LoginAttempts`).
- Admin — `/api/v1/admin/*` behind `require_admin`; pages in `resources/js/pages/admin/` (`Users`, `LoginAttempts`, `Health`).
- Page routes use `Authenticate` plus a role check inside each handler (redirect `/login` for guests, `/` for a missing role).

Deploy notes: run `responsecache:clear` on every deploy that changes the login page markup or the frontend assets (cached `/login` HTML is kept up to `RESPONSE_CACHE_LIFETIME_SECONDS`). A crashed process can leave scratch directories in `storage/app/tmp` (gitignored); they are safe to remove by hand when no request is running. The "Activity log" rule bullet above is currently duplicated; left as is.

## Testing

- Every test follows `.agents/skills/testing-laravel-rust-apps/SKILL.md`: `#[laravel::test] async fn x(app: Application)` on Postgres (`.env.testing`), one rolled-back transaction per test (`refresh_database()`), `seed_once(seeders::roles)` for the global roles `admin`/`manager` (`member` = neither). Never assert a hardcoded id; the Home folder is not seeded (`Folder::factory().root()`).
- Data comes from factories and named states in `src/models/*.rs`: `User::factory().admin()/.manager()/.member()/.with_password(..)`, `Folder::factory().root()/.child_of(&f)/.trashed()/.authored(&u)`, `File::factory().for_(File::folder, &f).for_(File::user, &u)` plus `.image()/.trashed()/.on_disk(&d)/.with_path(..)`, `StorageDisk`, `DiskMigration`, `PlacementRule`, `ShareLink`, `UploadSession`, `FileRequest` factories.
- Entities that are not models (shared drives, file versions, stars, comments, quotas, activity log) are created by helpers in `tests/support/mod.rs` that call the real services. Use them with `mod support;`. That file's doc comment holds the conversion pattern (including property tests inside one transaction).
- Documented exceptions (not converted): migration-on-old-schema tests, concurrency/race tests, pure-function tests, and the permissions metadata/static tests (`permissions_p55_single_writer`, `permissions_p56`..`p65`, `permissions_config`). `tests/regression_support/` stays until its users are converted.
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
