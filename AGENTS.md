# LaraNAS — File Manager (Laravel PHP 11 + Angular) ported to Laravel Rust

Full-stack Laravel for Rust application with an Inertia + React + TypeScript + Tailwind frontend.
Port of `~/workspace/projects/cloudnas-source/file-manager-main/` (see
`.bangiao/ke-hoach.md` for the port plan and `.bangiao/thay-doi.md` for the
Coder handoff, including every deliberate deviation from the original).

## Project Layout

- `src/app.rs` — Application configuration (`Application::configure()`), migrations, auth, routing, and middleware.
- `src/routes/` — Route definitions (`web.rs`, `api.rs`, `channels.rs`).
- `src/http/handlers/` — Request handlers organized by resource (`auth`, `folders`, `files`, `authorize`, `pages`, `common`).
- `src/http/middleware/` — Application middleware (`HandleInertiaRequests`, `require_admin`).
- `src/http/{respond,serialize,validate}.rs` — The original `{success, message?, data?}` envelope, JSON serializers, and manual body validation.
- `src/models/` — Database models and factories (`User`, `Folder`, `File`, `FolderShortcut`, `FileShortcut`, `Role`, `Permission`).
- `src/services/` — `permissions` (hand-rolled Spatie-style roles/permissions), `storage`, `messages` (Vietnamese strings), `accents` (diacritic-insensitive search).
- `src/config/` — Application configuration structs (`filesystems` incl. explicit S3 disk, `redis` gated on non-blank `REDIS_URL`).
- `src/console/` — Console commands (`laranas:seed-admin`).
- `src/events/` & `src/listeners/` — Application events and listeners.
- `database/migrations/` — SQL migrations (10, forward-only).
- `resources/js/pages/` — Inertia React page components (`Login`, `Register`, `Home`, `TrashList`, `UserManager`).
- `resources/js/components/` — `TopMenu`, `MobileNav`, `Spinner`, `MainList`.
- `tests/` — Feature tests (`#[laravel::test]`): `tests/auth.rs`, `tests/folders.rs`.

## Environment (local dev, VM)

- Rust 1.99.0, `laravel-rust` 0.1.4, Bun 1.4.5 (`~/.bun/bin/bun`; exec shells run `--norc`, so put `~/.bun/bin` on PATH first, and `source ~/workspace/devtools/env.sh` for cargo).
- PostgreSQL 16.2 on 127.0.0.1:5432 (installed from Ubuntu .deb via `~/workspace/devtools/pg-resolver.py` — apt is unreliable on this VM; script kept in devtools for reinstalls after a VM replace). User `laranas` / DBs `laranas`, `laranas_test` (test-only password, local only).
- Redis 7.4.12 via `~/workspace/bin/oci-run --host-net redis:7-alpine` on 127.0.0.1:6379 (entrypoint bypassed: run `redis-server` directly; see `.bangiao/thay-doi.md`). Registered only when `REDIS_URL` is non-blank; session/cache/queue default to `database`.
- S3 = RustFS 1.0.7 (`~/workspace/devtools/bin/rustfs`, data `~/workspace/devtools/rustfs-data`) on 127.0.0.1:9000/9001, bucket `laranas` (MinIO could not be fetched in this environment). Test creds `minioadmin` / `minioadmin123`, local only.
- `.env` is gitignored and holds the local test values; `.env.example` documents every variable with placeholders.

## Commands

- Run tests: `cargo test` (filter by name, e.g. `cargo test login`)
- Run app commands: `cargo run -- <command>` (e.g. `cargo run -- migrate`, `cargo run -- laranas:seed-admin` with `SEED_ADMIN_PASSWORD` set)
- Lint Rust: `cargo clippy --all-targets` (must be 0 warnings)
- Format Rust: `cargo fmt`
- Typecheck frontend: `bun run types:check`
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

- **All API routes live in the `web` group** (session + CSRF), registered under prefix `/api` from `src/routes/web.rs`. The framework's `api` group is stateless, so the session guard does not run there. `src/routes/api.rs` only *defines* the routes.
- **JWT is back (vong JWT, 2026-12-03).** Login/register/refresh return `respondWithToken` (`access_token`/`token_type:"bearer"`/`expires_in` = 8,640,000s). `/api/*` uses one dual-auth guard `JwtAuth` (`src/http/guards.rs`): Bearer present → JWT only (no session fallback on failure); no Bearer → session fallback. `POST /api/auth/refresh` sits OUTSIDE the guard group (the guard would 401 an expired token before the handler runs) and refreshes the access token itself (no separate refresh token), keeping the original `iat`. Logout blacklists the Bearer `jti` in the `jwt_blacklist` DB table (+ clears the session). CSRF is skipped only when a Bearer is present (`BearerSkipsForgery`, `src/app.rs`); `login` + `refresh` are exempt via `.without_middleware`. FE keeps the session and never stores/sends the token. `JWT_SECRET` (≥32 chars) is required — the app won't boot without it.
- **Manual validation, 400 envelope.** Handlers read `request.parse::<Value>()` and return `{success:false, message:<first error>}` with 400 — framework `Valid<T>` returns 422, which breaks the original contract. Exception: `POST /api/file/upload` must use `Valid<UploadInput>` because `request.parse()` only reads *non-file* input; malformed scalar types there return the framework's 422.
- **No `#[policy]`.** Framework policies are sync `-> bool` and cannot query the DB; Spatie-style permission checks are explicit in handlers via `check_folder_permission`.
- **CSRF:** the `XSRF-TOKEN` cookie holds the *encrypted* token; clients must send it back URL-decoded in `X-XSRF-TOKEN` (see `resources/js/lib/api.ts`). `curl` smoke tests must URL-decode the cookie value (`%3D` -> `=`), or send `Sec-Fetch-Site: same-origin`.
- **Signed file URLs:** `GET /api/getfile` takes the file's *basename* (FE strips `files/` first); the signed `/view/{base64}` route prepends `files/` again. Never double the prefix.
- **Soft-delete is manual:** `deleted_at` is just a column; models implement `soft_delete`/`restore`/`force_delete` themselves.
- **Raw `db::table().insert()` does NOT set timestamps** (unlike `create!`); pass `created_at`/`updated_at` explicitly or the next model read fails decoding a NULL `Timestamp`.
- **Schema builder differences from Laravel PHP:** `.constrained()` takes no table argument; `.index([...])` / `.primary([...])` take no name argument (chain `.name("...")`); foreign keys use `.references("table", ["id"])` (no `.on(...)`).
- **`#[laravel::input]` structs used with `Valid<T>` need `#[validate(authenticated)]`** (or another authorize rule) and must be `pub` when the handler is `pub`.
- **Migrations are forward-only**; `folders.permission` is a VARCHAR CSV (MySQL SET does not exist on PG).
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
