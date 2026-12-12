# Design Document: spatie-rust-libs-integration

## Overview

This design adds eight Spatie Rust crates to LaraNAS (`laravel-rust` 0.2.0, Postgres, session plus JWT dual authentication, Inertia and React). Each crate is wired through one *Feature_Module* under `src/modules/`, mounted behind one of four Role_Guards, and covered by tests under `tests/`. No existing route, handler, migration or API contract is moved or renamed. Existing files change only at the wiring points named in this document.

The design is based on the requirements in `requirements.md` and on what the libraries actually do. Where the two disagree, section "Findings that change a requirement" states the decision and the reason.

A later update adds a ninth crate, `spatie-laravel-csp` 0.1.1 (Requirement 14), as the Feature_Module `csp`. Its decisions are findings F29 to F35, its module section is "Module: `csp`", and its properties are 28 and 29. Text about "the eight crates" elsewhere in this document refers to the first eight.

### Research method and scope of verification

| What | How it was checked | Result |
|---|---|---|
| Crate names and versions | crates.io sparse index (`index.crates.io`) for all eight crates | All eight names in the requirements exist. Latest versions differ from the documentation pages (table below). |
| Dependency ranges against `laravel-rust` 0.2.0 | Every crate declares `laravel-rust >=0.1.0, <1.0`. A scratch copy of `laranas/Cargo.toml` plus the eight crates was resolved with `cargo metadata` against the real registry. | Resolution succeeds. Cargo adds 14 packages and keeps a single `laravel-rust 0.2.0`. |
| Library behaviour | Read the docs (`docs/*.md`) and the sources (`src/*.rs`) of every crate on GitHub, including the pages the requirements phase skipped: query-builder filtering, sorting, includes, fields and pagination, suspicious-login detection and customization, and every health page used here. | Findings below. |
| Framework behaviour | Read `laravel-rust-0.2.0/docs` from the local cargo registry (middleware, rate limiting, scheduling, schema, migrations, configuration). | Findings below. |
| LaraNAS code | Read `src/app.rs`, `src/routes/{web,api}.rs`, `src/http/**`, `src/console/mod.rs`, `src/services/{thumbnails,activity_log,role_policy}.rs`, `src/models/{user,share_link,storage_disk}.rs`, `resources/js/components/{TopMenu,MobileNav}.tsx`, `Dockerfile`, `.env.example`. | Findings below. |

Not verified: that the eight crates compile together with LaraNAS. Only dependency resolution was run. The first implementation task is `cargo build` and `cargo clippy --all-targets`, and every API call in this document that is not quoted from a library source is marked "verify at compile time".

### Crates, versions and compatibility

The version column is the latest non-yanked release on crates.io on the day of research. `spatie-image-optimizer 2.0.0` exists but is yanked, so 1.0.3 is correct.

| Cargo package | Import path | Pin in `Cargo.toml` | Documentation page says | Cargo features needed | Notes |
|---|---|---|---|---|---|
| `spatie-laravel-responsecache` | `spatie_responsecache` | `"0.1.4"` | 0.1.2 | none | Requires `sha2 ^0.11.3`, same major as LaraNAS (`sha2 0.11`). |
| `spatie-laravel-query-builder` | `spatie_query_builder` | `"0.1.2"` | 0.1.0 | none (driver comes from LaraNAS `database-postgres`) | |
| `spatie-laravel-suspicious-login` | `spatie_suspicious_login` | `{ version = "0.1.3", features = ["postgres"] }` | 0.1.2 | `postgres` (no driver is enabled by default) | Brings `maxminddb`, `regex` and `sha2 0.10` (second major, harmless). |
| `spatie-laravel-missing-page-redirector` | `spatie_missing_page_redirector` | `"0.1.2"` | not stated | none | |
| `spatie-laravel-health` | `spatie_health` | `{ version = "0.1.6", features = ["database-postgres"] }` | 0.1.4 | `database-postgres`. Not `service-clients`. | Needs `spatie-laravel-package-tools >=0.1.6`; the lockfile already has 0.1.6. `service-clients` would add MySQL, SMTP and HMAC clients that LaraNAS does not need (see Health module). |
| `spatie-image-optimizer` | `spatie_image_optimizer` | `"1.0.3"` | 1.0.3 | none | `spatie-laravel-medialibrary` already depends on `^1.0.1`, so Cargo resolves to the same 1.0.3. An unrelated `0.1.0` copy in the lockfile comes from `spatie-image`. |
| `spatie-url-signer` | `spatie_url_signer` | `"1.0.1"` | not stated | none | `hmac 0.13` and `sha2 0.11`, same majors as LaraNAS. |
| `spatie-temporary-directory` | `spatie_temporary_directory` | `"1.0.2"` | not stated | none | Rust 1.89. |
| `spatie-laravel-csp` | `spatie_csp` | `"0.1.1"` | docs v1 (no version stated) | none | Ninth crate (Requirement 14). Depends on `laravel-rust >=0.1.4, <1.0` and `spatie-laravel-package-tools >=0.1.3, <1.0`. Both ranges accept `laravel-rust` 0.2.0 and the lockfile's `package-tools` 0.1.6, so there is no range conflict (Requirement 14.2). |

Resolution result (scratch project, locked to the current `Cargo.lock`): the lockfile gains `spatie-laravel-{responsecache,query-builder,suspicious-login,missing-page-redirector,health}`, `spatie-url-signer`, `spatie-temporary-directory`, plus `chrono`, `croner 5`, `fs2`, `glob`, `ipnetwork`, `maxminddb`, `sha2 0.10.9`. `laravel-rust` stays at 0.2.0. Duplicated majors in the final graph: `sha2` (0.10 and 0.11), `jiff` (0.2 and 1.x), `reqwest` (0.12 and 0.13). All are compile-compatible because they are separate crates in Cargo's model. Minimum Rust is 1.99, equal to `rust-version` in `Cargo.toml`.

Requirement 9.2 asks to record any conflicting `laravel-rust` range. There is none, so `README.md` gets one sentence saying so.

### Findings that change a requirement

Each row is a place where the literal requirement cannot be implemented as written, or where the library default would break an acceptance criterion. The "Decision" column is what this design does. Rows marked **Confirm** need the owner to accept the deviation.

| # | Requirement | What the library or code does | Decision |
|---|---|---|---|
| F1 | 1.5, 1.6, 1.9 | The response-cache env var is `RESPONSE_CACHE_LIFETIME`, not `RESPONSE_CACHE_LIFETIME_SECONDS`. | The module defines its own `RESPONSE_CACHE_LIFETIME_SECONDS` (default 3600) and writes it into the library `Config.lifetime` in `with_config`. The library variable is not documented in `.env.example`. A zero lifetime already disables read and write in the library. |
| F2 | 1.2 | `/login` is an Inertia page. Inertia XHR visits carry `X-Inertia`, which the library excludes by default. Shared props are `name`, `auth` (null user, role `member`) and `status` from the session. Nothing in LaraNAS writes `status`. The default `CsrfTokenReplacer` swaps the session CSRF token on every hit. | `CACHEABLE_PATHS = ["/login"]`. The condition "identical for all guests" holds, with the CSRF token handled by the replacer. A test pins that two guests get the same markup and different tokens. If a later change makes `/login` guest-specific, the constant goes back to empty. |
| F3 | 2.4, 2.6, 13.4 | Laravel model queries select every column and have no `select`. `allowed_fields` exists only on `db::table(...)` queries. A model-based list cannot do sparse columns. | Lists use model queries and the output goes through `serialize.rs` functions, which is where sensitive columns are dropped. The `fields` allowlist is declared and **empty**, so any `fields[...]` parameter returns 400. This is a deviation from "an explicit allowlist of fields". **Confirm.** Alternative: `db::table` queries with typed `FromRow` rows, at the cost of losing `include` and typed text filters. |
| F4 | 2.5 | `QueryBuilder::build()` returns `Error::NotAllowed` (unknown name), `InvalidFilterOperand`, `ExpectedScalar`, `ExpectedText`, `InvalidDynamicOperator`, `OrderedNullComparison`, `MalformedParameter`, `UnclosedParameter`, `ParameterNestingTooDeep`, `InvalidArrayIndex`, `ArrayIndexTooLarge`, `InvalidPagination`. `Framework` and `Json` are server faults. The env vars `QUERY_BUILDER_DISABLE_INVALID_{FILTER,SORT,INCLUDE}_QUERY_EXCEPTION` silently turn rejection off. | Every variant except `Framework` and `Json` maps to 400. The module forces the three `disable_invalid_*` flags to `false` after provider defaults, so a stray env var cannot widen access. |
| F5 | 2.9 | `paginate(per_page, page)` takes `u64` and rejects zero, but does not cap. | The module clamps `per_page` to 1..=100 (default 25) and `page` to at least 1 before calling it. Non-numeric values fall back to the defaults. |
| F6 | 3.7 | `SuspiciousLogin::attempt` does **not** return an attempt with `blocked` set. On a block it saves the flag, dispatches `SuspiciousLoginBlocked`, logs the session out and returns `Err(policy.blocked_response(..))`. The default response is a validation error on field `email`, which LaraNAS has no concept of. | `Policy.blocked_response` is replaced by a function returning `laravel::Error::new(403, LoginBlocked)`. The login handler detects `error.is::<LoginBlocked>()` and returns the 403 Envelope. No token is issued because the handler returns before `issue_pair`. |
| F7 | 3.7, 3.17 | The default `Policy` never blocks. `on_high = [Notify]`. | New env `SUSPICIOUS_LOGIN_BLOCK_ON_HIGH` (default `false`). When `true`, `on_high = [Notify, Block]`. Tests set it to `true`. |
| F8 | 3.4, 3.10 | `User` has no email column. Login is by `username`. | `suspicious_login_email` returns `Some(&username)` only when the username passes a basic email shape check, otherwise `None` (the library then skips the warning mail). Warning mails therefore reach only accounts whose username is an email address. **Confirm**, because Requirement 3.10 cannot reach other users without a schema change that is out of scope. |
| F9 | 3.11, 3.12 | The library default geolocation is `ipinfo`, which sends IPs to an external service when `SUSPICIOUS_LOGIN_GEOLOCATION` is unset. | In `with_config`, when the env var is not set the module installs `Geolocation::disabled()`. `.env.example` shows `SUSPICIOUS_LOGIN_GEOLOCATION=null`. Setting it to `ipinfo`, `cloudflare` or `maxmind` opts in. Reputation lookups default to `null` in the library and stay that way. |
| F10 | 3.16 | LaraNAS has **no** rate limiting on login today (no `Throttle`, no `rate_limit` call in `src/`). The suspicious-login docs say to keep application rate limiting enabled. | The login handler gets the documented failed-attempt limiter (`rate_limit::check`, `hit` on failure, `clear` on success), keyed `login:{username}|{ip}`, default 5 failures per minute (`LOGIN_MAX_FAILED_ATTEMPTS_PER_MINUTE`). Over the limit the handler returns a 429 Envelope. Success responses are unchanged. **Confirm**, because it adds a 429 to an existing endpoint. |
| F11 | 13.3, 13.4 | The default `suspicious_login_attempts` table indexes only `id, user_type, user_id, identifier, successful, blocked, observed_at`. IP address, score and reasons are inside the serialized `data` text column. | The module supplies its own `AttemptModel` (`LoginAttemptRow`) with two extra columns, `ip_address` and `risk_score`, added by the same migration. The library supports this ("Applications may add extra columns in their migration"). Filter `score` and field `ip_address` then work in SQL. `data` (which holds the device fingerprint) is never serialized to a client. |
| F12 | 4.4, 4.7 | The catch-all route in `src/routes/web.rs` answers every unknown non-`/api/` path with `302 /`, not 404. The middleware default only acts on 404, so no rule would ever fire. 404 is returned only for `/api/*`, which 4.7 excludes. | Eligible statuses default to `404,302` via `MISSING_PAGE_REDIRECTOR_STATUS_CODES` (the library's own variable, applied only when the variable is unset). Rules match exact legacy paths, so ordinary 302 responses are not affected. `/api/` exclusion is done by wrapping the redirector (below). **Confirm.** Alternative: change the catch-all to return 404 for paths that a rule matches, which touches an existing file. |
| F13 | 4.3, 13.8 | `RedirectRules` has no accessor, so the active rules cannot be listed from it. | LaraNAS keeps one `const LEGACY_REDIRECTS: &[LegacyRedirect]` table. It builds the `RedirectRules` and feeds `GET /api/v1/admin/redirect-rules`. The table ships empty. |
| F14 | 5.7, 5.8, 5.9, 5.10 | `spatie_health::web::{simple,json,page}` read one `EndpointOptions`; when `secret_token` is `Some`, **every** endpoint (including `simple`) requires the header. When `HEALTH_SECRET_TOKEN` is unset the token is `None` and nothing is protected. All three also honour `?fresh`, which runs all checks and sends notifications from an unauthenticated request. | LaraNAS does not mount the library handlers. The module has its own `simple` and `json` handlers that call `web::handle(...)` with per-endpoint options: `simple` gets no token and ignores `?fresh`; `json` returns 403 when the configured token is blank, and otherwise passes the token to the library for its constant-time comparison. `?fresh` is honoured only on `json` after the token check. |
| F15 | 5.11, 12.3 | `web::page` renders a view through an HTML engine (`minijinja` feature), which LaraNAS does not enable. The requirements also want `GET /admin/health` to be an Inertia page. | `GET /admin/health` is the Inertia page `admin/Health`, with the latest snapshot as a page prop. `web::page` is not used. This is the "where enabled" branch of 5.11. |
| F16 | 5.3 | `LaravelRedis` (the Redis probe) is behind the `service-clients` feature. `RedisCheck::new` takes any `Arc<dyn RedisDiagnostics>`, and that trait is public. | The module implements `RedisDiagnostics` itself (about 15 lines on `laravel::redis::connection`). LaraNAS already enables `laravel-rust/redis`. |
| F17 | 5.2 | `DebugModeCheck` fails when `APP_DEBUG` differs from the expected value (default `false`). `src/testing.rs` and local `.env` set `APP_DEBUG=true`, so `/health` would be 503 in dev and in tests. | The check is registered. Its expectation comes from `HEALTH_DEBUG_MODE_EXPECTED` (default `false`). Local `.env` sets it to `true`. Tests use `Health::fake("DebugMode", ...)` where they need a healthy runner. |
| F18 | 5.7 | `Endpoint::Simple` returns 503 until the first check run has stored a snapshot. | Documented. The scheduler runs `health:check` every minute, so the window after deploy is at most one minute. `/up` remains the liveness route. |
| F19 | 6.12 | `OptimizerChain` has no chain-level binary path. Only a `BinaryOptimizer` has `set_binary_path`. | The module builds its own PNG chain (`pngquant` then `optipng`, the same arguments as `OptimizerChainFactory`) and applies `IMAGE_OPTIMIZER_BINARY_PATH` to each tool. Tests point it at an empty directory. |
| F20 | 6.3, 6.5 | `tokio::task::spawn_blocking` does not carry the framework application scope. | The module reads its settings **before** spawning and moves a plain `OptimizerSettings` value into the closure. The closure never calls `laravel::config()`. |
| F21 | 7.6 | `UrlSigner::sign` does not reject fragments. It treats the input as text, so `#x` ends up inside the query. | `UrlSigning::sign` rejects any URL containing `#` with its own error. |
| F22 | 7.2 | A missing required env var stops startup (`#[env(..., required)]`, used by `JwtConfig`). A too-short value is not covered by `required`. | `URL_SIGNER_KEY` is `required` and parsed into a `SigningKey` newtype whose `FromStr` rejects fewer than 32 characters. The framework then refuses to start and lists the variable. Verify at compile time that a custom `FromStr` type is accepted by `#[derive(Section)]`; fallback is a check in a `Package::boot` hook, like suspicious-login uses. |
| F23 | 11.5, 12.12 | `require_admin` and `require_manager_or_admin` always answer with the 403 JSON Envelope. That is right for `/api/v1/*` but wrong for page routes. | API routes use the two middleware. Page routes use `Authenticate` plus a role check in the handler that redirects to `/`, the existing pattern of `pages::admin_disks`. |
| F24 | 12.10 | `HandleInertiaRequests` already shares `auth.role`, and the frontend already has `canSee(role, minRole)` and `ROUTE_LINKS` with `minRole`. | Nothing to add on the server. New links are new `ROUTE_LINKS` entries. |
| F25 | 7.9, 7.10 | The framework signed-route feature serves `/view/{path}` and `temporary_file_url`, which are file downloads bound to the application key. Share links, file requests and upload sessions use their own hashed tokens. None of them produces an absolute link that is placed in an e-mail, expires, and is validated by a page handler. | The use case is the **"review this login" link in the suspicious-login warning mail** (Requirement 3.10). The mail contains `APP_URL/security/logins?attempt={attempt_id}` signed by `UrlSigning` with a 24 hour lifetime (`SUSPICIOUS_LOGIN_REVIEW_LINK_SECONDS`, default 86400). The production call sites are `suspicious_login::mail` (signs) and `suspicious_login::handlers::member_history_page` (validates and, only when valid, passes `highlight_attempt` to the page). The previous "no call site" fallback is removed. See "Expiring review link". **Confirm** the use case, because it needs a LaraNAS-owned mail type (third type parameter of `Monitor`). |
| F27 | 3.13, 3.14 | `SuspiciousLoginDetected` and `SuspiciousLoginBlocked` are two events, and one listener per event would write two activity-log rows for one login. | The two listeners only add their data to a `LoginEventCollector` keyed by attempt id. `suspicious_login::authenticate` flushes the collector right after `attempt` returns (success or `LoginBlocked`) and writes one entry through `ActivityLogService`. Verify at compile time that the library dispatches both events synchronously inside `attempt`; if it queues them, the flush moves into a final listener ordered after both. |
| F28 | 6.13, 6.14 | `IMAGE_OPTIMIZER_TIMEOUT_SECONDS=0` could be read as "no limit", which is the opposite of 6.13. | A value of `0` is a real `Duration::ZERO` budget. `optimize_png` treats it as an immediate timeout: it does not start any tool, logs one `tracing::warn!`, and returns the unoptimized bytes. The same fallback applies to any real timeout. |
| F26 | 10.4 | Several modules need routes in more than one area (for example `suspicious_login` has Member, Manager and Admin routes), so a single `routes()` function cannot "choose no middleware". | Each module exports one function per area it serves: `routes::member`, `routes::manager`, `routes::admin`, and `routes::public` where it has them, each split into `api` and `pages`. Each is mounted under exactly one Role_Guard in the Area_Route_Map. |
| F29 | 1.2, 1.10, 14.14 | `/login` is on `CACHEABLE_PATHS`. With the CSP nonce active, the Inertia HTML carries a per-request nonce in every `nonce` attribute, and the header carries the same nonce. A cached body would be replayed with a stale nonce (blocked by the browser) or, if the header were cached too, with a nonce shared by all guests. The CSP docs say not to cache nonce-bearing HTML separately from its matching headers. | **User decision.** The allowlist constant stays `["/login"]` (Property 1 is unchanged), but `CachePublic` bypasses the cache whenever `view::csp_nonce()` returns `Some` for the request. Requirement 1.2 ("identical for all guests") and the test of Requirement 1.10 therefore apply only while the nonce is inactive: `CSP_ENABLED=false`, `CSP_NONCE_ENABLED=false`, the `csp` Provider removed, or `public/hot` present. F2 (replace the CSRF token in a cached body) stays valid for those cases. `AddCspHeaders` is the outermost middleware, so the nonce is registered before `CachePublic` runs. `src/testing.rs` sets `CSP_ENABLED=false`, so the existing `tests/modules_response_cache.rs` expectations stay unchanged. |
| F30 | 14.12, 14.13 | **Root template and nonce.** The Root_Template is `resources/views/app.html` (minijinja), the only view file found in `src/` and `resources/` (search excluded `node_modules` and `target`). It emits `{{ vite_react_refresh() }}`, `{{ vite("resources/js/app.tsx", "resources/js/pages/" ~ page.component ~ ".tsx") }}`, `{{ inertia_head }}` and `{{ inertia }}`. The framework docs (`laravel-rust-0.2.0/docs/templates.md`, "Content Security Policy nonces") say `vite(...)` and `vite_react_refresh()` add `nonce="..."` to every tag once a nonce is registered. `{{ inertia }}` renders `<script data-page="app" type="application/json">…</script><div id="app"></div>` (`inertia-laravel-rust-0.1.1/src/response.rs:305`). A script with a non-JavaScript type is a data block that the browser never executes, so `script-src` does not apply to it and it needs no nonce. The template has no other inline script, and SSR is not enabled. | No template change. The one remaining risk is a future inline `<script>`, which must use `{{ csp_nonce() }}` (Requirement 14.13). A test renders `/login` with CSP on and asserts that every Vite `<script>` and `<link>` carries the header nonce. In Vite dev (`public/hot`) the library skips the header by default, so the React refresh preamble and the dev server keep working. **Verify at compile time** that `AddCspHeaders` registers its nonce with `view::use_csp_nonce`. If it does not, `csp::install` adds a small LaraNAS middleware that does, placed before `AddCspHeaders` as the package requires for nonce producers. |
| F31 | 14.10, 14.12 | The `Basic` preset allows styles, fonts and images only from `self`. LaraNAS breaks under it in two known places: the Root_Template loads a stylesheet (and through it font files) from `https://fonts.bunny.net`, and `resources/js/lib/browser/thumbnails.ts` creates `blob:` URLs with `URL.createObjectURL`. `PreviewPane.tsx` uses `<iframe src={url}>` for `/view/...`, which is same-origin and allowed by `frame-src 'self'`. | `csp::configure` adds the constant `EXTRA_SOURCES` to the active policy's directives: `style-src` and `font-src` get `https://fonts.bunny.net`, `img-src` gets `blob:` and `data:`. The exact directive API is **verified at compile time**. **Confirm** `connect-src` for S3 presigned uploads and the file viewer behaviour with `object-src 'none'` by running in Csp_Report_Only_Mode before enforcing in production. |
| F32 | 14.10, 14.11 | The library allows an enforced `policy` and a `report_only` policy at the same time. | **User decision.** Default is enforcement of `Basic`. `CSP_REPORT_ONLY=true` (a LaraNAS variable, read in `csp::configure`) clears `policy.presets` and puts `Basic` in `report_only.presets`. An empty policy emits no header (library behaviour), so only `Content-Security-Policy-Report-Only` is sent. |
| F33 | 14.20 to 14.31 | The package sets the reporting headers but installs no receiver. `report-uri` sends `application/csp-report`; the Reporting API (`report-to`) sends `application/reports+json`, usually an array. Both are unauthenticated and come from untrusted clients. | **User decision.** LaraNAS adds `POST /csp-report` in the Public_Area: CSRF-exempt (`.without_middleware::<BearerSkipsForgery>()`, as for `login` and `refresh`), the two content types only (415 otherwise), body limit 16 KiB (413, checked on `Content-Length` and on the bytes read), per-IP rate limit through `laravel::rate_limit` (default 30 per minute, 429), no echo of input, one bounded sanitized `tracing::warn!` summary, 204. Invalid JSON returns 204 and logs nothing from the body. No DB write, so the single-writer gate is unaffected. `report_uri`, `report_to`, `report_only_uri`, `report_only_to` and one `reporting_endpoints` entry default to `{APP_URL}/csp-report`; `CSP_REPORT_URI` and its three siblings override their own field. |
| F34 | 14.18 | JSON responses under `/api/v1/*` are not rendered as a document, so a policy has no effect on them. | **Decision (recommended, adopted).** The middleware is global with no path exceptions. One rule is simpler to test than a path filter, the header is harmless on JSON, and `/view/{path}` file responses (which can be user-uploaded HTML or SVG opened in a tab) are protected as well. A response that already has a CSP header keeps it (Requirement 14.19). |
| F35 | 9.11, 11.13, 14.31, 14.34 | `AREA_ROUTES` rows are all `GET`, and the matrix tests match on `Kind::{Page, Api, Probe}`. Existing tests would see CSP headers if CSP were on in `src/testing.rs`. | `Kind::Report` is added to `src/routes/areas.rs` for the one `POST` row (`AreaRoute.method = "POST"`). `tests/area_route_matrix_prop.rs` and `tests/area_route_access.rs` gain one arm for `Kind::Report` (expected 204 for every Role_Tier with a valid report body). `src/testing.rs` sets `CSP_ENABLED=false`; CSP tests enable it explicitly. |

## Architecture

### Module layout

```
src/modules/
  mod.rs
  response_cache/    mod.rs  config.rs  service.rs
  query_listing/     mod.rs  service.rs  handlers.rs  routes.rs
  suspicious_login/  mod.rs  config.rs  service.rs  handlers.rs  routes.rs  events.rs
  missing_pages/     mod.rs  config.rs  service.rs  handlers.rs  routes.rs  events.rs
  health/            mod.rs  config.rs  service.rs  handlers.rs  routes.rs
  image_optimizer/   mod.rs  config.rs  service.rs
  url_signing/       mod.rs  config.rs  service.rs
  temp_dir/          mod.rs  config.rs  service.rs
src/routes/areas.rs            # Area_Route_Map: const table and the mount functions
```

One file per concern, as Requirement 10.10 asks. `mod.rs` holds the public API: `provider()`, `configure(..)`, and the schedule or middleware constructors the module needs. Models stay in the module that owns them (`LoginAttemptRow` lives in `suspicious_login/service.rs`).

Edits to existing files, and nothing else:

| File | Change |
|---|---|
| `Cargo.toml` | Eight dependencies (table above). |
| `src/lib.rs` | `pub mod modules;` |
| `src/app.rs` | Provider registrations, `with_config` calls, global middleware append, `web` group append. Each is one line that calls a module function. |
| `src/console/mod.rs` | Two schedule calls. |
| `src/routes/web.rs`, `src/routes/api.rs` | One call each into `routes/areas.rs`, plus the cache middleware on `/login`. |
| `src/http/handlers/auth.rs` | `login` calls the suspicious-login service (Requirements 3 and 10.9). |
| `src/services/thumbnails.rs` | `generate` calls the image optimizer (Requirements 6 and 10.9). |
| `src/http/serialize.rs`, `src/services/messages.rs` | New serializers and Vietnamese messages used by the listing and login code. |
| `src/testing.rs` | Test env overrides for the new variables. |
| `database/migrations/` | Two new forward-only files. |
| `.env.example`, `Dockerfile`, `README.md`, `AGENTS.md` | Documentation and the `optipng`, `pngquant` packages. |
| `resources/js/**`, `tests/js/**` | Seven pages, seven `ROUTE_LINKS` entries and menu tests. |

`src/services/storage.rs` is not edited, because no requirement needs a change there (Requirement 7.8).

### Wiring in `src/app.rs`

```mermaid
flowchart TD
    A[configure&#40;&#41;] --> P[with_providers]
    A --> C[with_config]
    A --> S[with_services]
    A --> M[with_middleware]
    A --> R[with_routing]
    P --> P1[responsecache::service_provider]
    P --> P2[query_builder::service_provider]
    P --> P3[suspicious_login::service_provider_with LoginAttemptRow]
    P --> P4[missing_page_redirector::service_provider]
    P --> P5["health::integration::service_provider(factory).without_migrations()"]
    C --> C1["modules::*::configure(config, env)<br/>runs after provider defaults"]
    M --> M1["global: append RedirectsMissingPages&lt;LaranasRedirector&gt;"]
    M --> M2["web group: append DeviceCookie<br/>(after EncryptCookies, StartSession)"]
    R --> R1["web.rs: /login + CachePublic; areas::mount_pages"]
    R --> R2["api.rs: areas::mount_api inside JwtAuth group"]
```

```rust
// src/app.rs (additions only)
.with_providers(|providers| {
    /* existing three providers */
    providers.add(modules::response_cache::provider());
    providers.add(modules::query_listing::provider());
    providers.add(modules::suspicious_login::provider());   // service_provider_with::<LoginAttemptRow, ..>
    providers.add(modules::missing_pages::provider());
    providers.add(modules::health::provider());             // .without_migrations() is inside
})
.with_config(|config, env| {
    /* existing media and activity-log config */
    modules::response_cache::configure(config, env);
    modules::query_listing::configure(config, env);
    modules::suspicious_login::configure(config, env);
    modules::missing_pages::configure(config, env);
    modules::health::configure(config, env);
})
.with_middleware(|middleware, config| {
    /* existing */
    modules::missing_pages::install(middleware, config);    // global append
    middleware.web(|web| { web.append(modules::suspicious_login::device_cookie()); });
})
```

Requirement 10.12 holds because nothing outside a module names a library type at compile time except through the module's functions. Dropping the `providers.add(..)` line for one module leaves the build intact.

Why `DeviceCookie` goes to the `web` group and `RedirectsMissingPages` goes global:

- `DeviceCookie` must run inside `EncryptCookies` (suspicious-login docs). `EncryptCookies` is a `web` group middleware that runs before `StartSession`, so appending to the group places it later in the same group.
- `RedirectsMissingPages` must see requests that match no route, and the framework docs say global middleware runs for those. It does not need the session. It is appended last among global middleware, so it wraps routing directly.

### Request pipeline for a cached public page

```mermaid
sequenceDiagram
    participant B as Browser (guest)
    participant G as Global middleware
    participant W as web group (cookies, session, CSRF)
    participant RA as RedirectIfAuthenticated
    participant C as CachePublic -> CacheResponse
    participant H as pages.show_login
    B->>G: GET /login
    G->>W: pass
    W->>RA: session started
    RA->>C: guest, continue
    alt cache hit
        C-->>B: stored body, CSRF token replaced with this session's token
    else miss
        C->>H: next
        H-->>C: Inertia page
        C-->>B: response, stored without Set-Cookie
    end
```

Authorization (`RedirectIfAuthenticated`) wraps the cache, which the library requires ("authentication and authorization must run before the cache"). Inertia XHR requests (`X-Inertia`) bypass the cache by library default.

### Login flow with suspicious-login

```mermaid
sequenceDiagram
    participant C as Client
    participant H as auth.login handler
    participant L as rate_limit
    participant S as suspicious_login.authenticate
    participant M as SuspiciousLogin.attempt
    participant J as jwt.issue_pair
    C->>H: POST /api/v1/auth/login
    H->>L: check(login:{user}|{ip})
    alt over limit
        H-->>C: 429 Envelope
    end
    H->>S: bounded identifier + password
    S->>M: attempt(auth, request, identifier, password, remember=false)
    alt credentials rejected (InvalidInput)
        M-->>S: failed attempt recorded, Err(InvalidInput)
        S->>L: hit(...)
        H-->>C: 401 credentials() Envelope (unchanged)
    else blocked by policy
        M-->>S: blocked saved, event, session logged out, Err(LoginBlocked)
        H-->>C: 403 Envelope, no tokens
    else success
        M-->>S: user, session started, attempt saved, events, mail queued
        S->>L: clear(...)
        H->>J: issue token pair (unchanged)
        H-->>C: 200 token-pair Envelope (unchanged)
    end
```

`attempt` already calls `auth.login`, so the existing `auth.login(&user)` line in the handler is removed. Refresh-token rotation and `register` do not touch the monitor (Requirement 3.6).

### Thumbnail pipeline with optimizer and temp dir

```mermaid
sequenceDiagram
    participant T as ThumbnailService.generate
    participant B as spawn_blocking closure
    participant O as image_optimizer.optimize_png
    participant D as temp_dir.scratch
    T->>T: read OptimizerSettings (config) before spawning
    T->>B: move (bytes, settings)
    B->>B: make_thumbnail(bytes) -> png
    B->>O: optimize_png(png, settings)
    O->>D: scratch() under TEMP_DIR_ROOT, delete_when_destroyed
    O->>D: path_for("in.png"), path_for("out.png")
    O->>O: write in.png, chain.optimize_to_with_report(in, out), safe_output(true)
    alt Written and smaller
        O->>O: read out.png into memory
    else Discarded, KeptOriginal, error, missing binary
        O->>O: log with tracing, keep original bytes
    end
    O-->>B: bytes (temp dir dropped here)
    B-->>T: png bytes
    T->>T: add_media_from_bytes (unchanged)
```

The stored original upload is never an input to the optimizer; only the generated thumbnail is.

### Single-writer rules (Requirements 9.7 and 9.15)

Two rules are independent. Breaking one is a violation even when the other holds, and fixing one does not excuse the other.

| Rule | Tables | Only allowed writer | Violation |
|---|---|---|---|
| Permission writes (9.7) | `roles`, `permissions`, `model_has_roles`, `model_has_permissions`, `role_has_permissions` | `src/services/permissions/` wrapper | `PermissionTableWrite` |
| Activity-log writes (9.15) | `activity_log` | `ActivityLogService` | `ActivityLogWrite` |

The eight modules write to neither set directly. They read roles with `RolePolicy::role_of` and write activity entries with `ActivityLogService::record_subject`. The existing gate `tests/permissions_p55_single_writer.rs` keeps covering the five permission tables, and a new gate `tests/modules_single_writer.rs` scans `src/modules/**` and the edited files for both rules. The scan is a pure function `find_writer_violations(source: &str) -> Vec<WriterViolation>` that reports each rule separately: a source with only a permission-table write yields only `PermissionTableWrite`, a source with only an `activity_log` write yields only `ActivityLogWrite`, and a source with both yields both. Read-only SQL (`SELECT`) is not a violation. Fixture exceptions stay as listed in `AGENTS.md`.

### Roles, areas and guards

```mermaid
flowchart LR
    G[Guest] -->|no guard| PUB["Public_Area<br/>/login /file-request/{token} /view/{path}<br/>GET /health GET /health/json (token)"]
    M[Member] -->|"Authenticate (pages)<br/>JwtAuth (API)"| MEM["Member_Area<br/>/share-links /security/logins<br/>/api/v1/share-links /api/v1/security/logins"]
    MG[Manager] -->|"+ require_manager_or_admin (API)<br/>+ handler role check, redirect / (pages)"| MAN["Manager_Area<br/>/manager/share-links /manager/login-attempts<br/>/api/v1/manager/*"]
    A[Admin] -->|"+ require_admin (API)<br/>+ handler role check, redirect / (pages)"| ADM["Admin_Area<br/>/admin/users /admin/login-attempts /admin/health<br/>/api/v1/admin/*"]
```

Role_Tier is read with `RolePolicy::role_of` on every request. Nothing about the tier is stored in the session. A user with both `admin` and `manager` is an Admin, because `from_role_names` checks `admin` first (Requirement 11.11).

## Components and Interfaces

### Area_Route_Map (`src/routes/areas.rs`)

The map is a `const` table that both documents the routes and drives the access-matrix tests. The mount functions call the module functions inside the right guard group. `web.rs` mounts the page rows and `api.rs` mounts the API rows. Handlers and routes still live in their modules.

| Method | Path | Kind | Area | Guard | Module | Handler |
|---|---|---|---|---|---|---|
| GET | `/login` (existing) | page | Public | `RedirectIfAuthenticated` + `CachePublic` | response_cache | `pages::show_login` |
| GET | `/health` | probe | Public | none | health | `handlers::simple` |
| GET | `/health/json` | probe | Public | `X-Secret-Token` checked in handler | health | `handlers::json` |
| GET | `/share-links` | page | Member | `Authenticate` | query_listing | `handlers::member_share_links_page` |
| GET | `/security/logins` | page | Member | `Authenticate` | suspicious_login | `handlers::member_history_page` |
| GET | `/manager/share-links` | page | Manager | `Authenticate` + role check | query_listing | `handlers::manager_share_links_page` |
| GET | `/manager/login-attempts` | page | Manager | `Authenticate` + role check | suspicious_login | `handlers::manager_attempts_page` |
| GET | `/admin/users` | page | Admin | `Authenticate` + role check | query_listing | `handlers::admin_users_page` |
| GET | `/admin/login-attempts` | page | Admin | `Authenticate` + role check | suspicious_login | `handlers::admin_attempts_page` |
| GET | `/admin/health` | page | Admin | `Authenticate` + role check | health | `handlers::admin_page` |
| GET | `/api/v1/share-links` | API | Member | `JwtAuth` | query_listing | `handlers::member_share_links` |
| GET | `/api/v1/security/logins` | API | Member | `JwtAuth` | suspicious_login | `handlers::member_history` |
| GET | `/api/v1/manager/share-links` | API | Manager | `JwtAuth` + `require_manager_or_admin` | query_listing | `handlers::manager_share_links` |
| GET | `/api/v1/manager/login-attempts` | API | Manager | same | suspicious_login | `handlers::manager_attempts` |
| GET | `/api/v1/admin/users` | API | Admin | `JwtAuth` + `require_admin` | query_listing | `handlers::admin_users` |
| GET | `/api/v1/admin/login-attempts` | API | Admin | same | suspicious_login | `handlers::admin_attempts` |
| GET | `/api/v1/admin/redirect-rules` | API | Admin | same | missing_pages | `handlers::admin_rules` |
| POST | `/csp-report` | report | Public | none (CSRF-exempt, body limit, per-IP rate limit) | csp | `handlers::report` |

URL signing, temp dir and the image optimizer have no routes. The optimizer's tool status is shown on the Admin `admin/Health` page as a prop, which covers the "Image optimizer status" row of the access matrix without a new endpoint.

```rust
pub struct AreaRoute { pub method: &'static str, pub path: &'static str, pub kind: Kind,
                       pub area: Area, pub module: &'static str }
pub const AREA_ROUTES: &[AreaRoute] = &[ /* rows above */ ];
pub fn mount_api_member(route: &mut Router);   // calls query_listing::routes::member::api, suspicious_login::routes::member::api
pub fn mount_api_manager(route: &mut Router);  // prefix("/manager").middleware(require_manager_or_admin)
pub fn mount_api_admin(route: &mut Router);    // inside the existing /admin group (require_admin)
pub fn mount_pages(route: &mut Router);
```

`mount_api_member` and `mount_api_manager` are called inside the existing `Authenticate::via::<JwtAuth>()` group in `api.rs`, so Bearer and session callers are both authenticated (Requirement 2.11). `mount_api_admin` is called inside the existing `route.prefix("/admin").middleware(require_admin)` group.

### Module: `response_cache`

Purpose: cache `GET /login` for guests.

```rust
// mod.rs
pub fn provider() -> impl ServiceProvider { spatie_responsecache::service_provider() }
pub fn configure(config: &mut ConfigBuilder, env: &Env);   // same args as the with_config closure
pub use service::{CachePublic, is_cacheable, clear, CACHEABLE_PATHS};

// service.rs
pub const CACHEABLE_PATHS: &[&str] = &["/login"];
const NEVER_CACHE_PREFIXES: &[&str] = &["/api/v1", "/view/", "/file-request/"];
pub fn is_cacheable(path: &str) -> bool;          // in CACHEABLE_PATHS and no NEVER_CACHE prefix
pub struct CachePublic { path: &'static str }     // implements Middleware
impl CachePublic { pub fn new(path: &'static str) -> Self }
pub async fn clear() -> laravel::Result<()>;      // resolve::<ResponseCache>().clear(), log then return the error
```

- `CachePublic` implements `Middleware`. When `is_cacheable(self.path)` is true it delegates to `CacheResponse::new()`, otherwise it calls `next`. The allowlist is therefore one constant, and adding a route to a handler without adding it to the constant has no effect (Requirement 1.2, 1.3).
- Attachment: `route.get("/login", pages::show_login)` inside the existing `RedirectIfAuthenticated` group, with `.middleware(CachePublic::new("/login"))`. Route-level middleware runs after group middleware, which gives the required order (Requirement 1.4).
- `configure` builds the library `Config`: `store` = `RESPONSE_CACHE_DRIVER`, else `CACHE_STORE`, else `database`; `namespace` = `RESPONSE_CACHE_NAMESPACE`, else `laranas-public`; `lifetime` = `RESPONSE_CACHE_LIFETIME_SECONDS` (default 3600); `max_body_bytes` = 2 MiB; `enabled` follows `RESPONSE_CACHE_ENABLED`. Production must use a shared store (`database` or Redis). The memory store is per process, so invalidation by a second process would not reach it. The cache key length rule (application cache prefix at most 152 bytes for a `VARCHAR(255)` key) is noted in the README.
- `clear` has no call site today, because `/login` renders no data an admin can change (Requirement 1.7). Deploys that change the frontend bundle run `cargo run -- responsecache:clear`, and the README says so. `clear` exists so that a future cacheable page has the documented post-commit call, and it satisfies 1.8: it logs with `tracing::error!` and returns the error.

### Module: `query_listing`

Purpose: `GET` list endpoints with allowlisted filter, sort and include.

```rust
// service.rs
pub const DEFAULT_PER_PAGE: u64 = 25;
pub const MAX_PER_PAGE: u64 = 100;
pub struct PageParams { pub per_page: u64, pub page: u64 }
pub fn page_params(request: &Request) -> PageParams;          // clamp, never fails
pub fn listing_request(request: &Request) -> Result<QueryBuilderRequest, ListingError>;
pub fn into_response(error: spatie_query_builder::Error) -> Result<Response, laravel::Error>; // 400 or propagate
pub async fn run<M: Model>(qb: QueryBuilder<M>, p: PageParams) -> Result<Paginator<M>, spatie_query_builder::Error>;
```

- `configure` copies the provider's `Config`, forces the three `disable_invalid_*` flags to `false`, and stores it. Handlers read it with `laravel::config().section::<Config>().clone()` and call `.config(cfg)` on each builder, because the builder never reads global config by itself.
- Every handler builds `QueryBuilder::new(<scoped model query>, request).config(cfg)`. The scoped query is applied **before** the request, so a filter can only narrow it (Requirement 2.3, 2.17).
- Errors: the builder error is mapped by `into_response`. All client faults (F4) become `respond::bad_request(messages::invalid_query(kind))`, a Vietnamese message added to `src/services/messages.rs` that names the category (`filter`, `sort`, `include`, `fields`, `paging`) and does not echo the allowlist. `Framework` and `Json` propagate as 500 through `?`.
- Output goes through `serialize.rs`: `user_json` (exists), `share_link_json` (new, no `token_hash`), `login_attempt_json` (new, in `suspicious_login`). The Envelope key is `users`, `share_links` or `attempts`, and the value is `Paginator::new(items, total, per_page, page)`, the same shape `auth::list_users` returns today.

Endpoints:

| Endpoint | Scope applied first | Filters | Sorts | Includes | Fields |
|---|---|---|---|---|---|
| `GET /api/v1/admin/users` (handler also calls `has_role("admin")`) | `User::query()` | `name` (partial), `username` (partial), `id` (exact, `parse_strings_as::<i64>`) | `id`, `name`, `username`, `created_at`; default `-created_at`, tie-break `id` | none (`User` declares no relations) | `[]` |
| `GET /api/v1/manager/share-links` | `ShareLink::query()` | `shareable_type`, `role`, `block_download`, `created_by` (exact), `revoked` (callback: true means `revoked_at` is not null) | `id`, `created_at`, `expires_at`; default `-created_at`, tie-break `id` | `creator` (`BelongsTo<User>`, serialized with `user_json`) | `[]` |
| `GET /api/v1/share-links` | `ShareLink::created_by == caller.id` | `shareable_type`, `role`, `block_download`, `revoked` | same as above | none | `[]` |

`filter[created_by]` is accepted only on the manager endpoint. On the member endpoint it is not on the allowlist and returns 400, so a member cannot widen the scope, and the scope filter would cut it back anyway. The manager endpoint has no create, update or revoke route (Requirement 2.15); the existing `POST /api/v1/share-links/*` endpoints are unchanged (Requirement 2.16).

Name filter case: Postgres `contains` maps to `ILIKE` in `laravel-rust` (`like` ignores case with each database's default settings, and `contains` is `like` with escaping), so `filter[name]=jo` matches `John` (Requirement 2.8).

### Module: `suspicious_login`

Purpose: score and react to logins, and expose login history.

```rust
// service.rs
#[model(table = "suspicious_login_attempts")]
pub struct LoginAttemptRow {
    pub id: String, pub user_type: String, pub user_id: Option<String>, pub identifier: Option<String>,
    pub successful: bool, pub blocked: bool, pub observed_at: i64, pub data: String,
    pub ip_address: Option<String>, pub risk_score: Option<i32>,
}
impl AttemptModel for LoginAttemptRow { /* insert_attempt, mark_blocked, attempts_query, attempt */ }
pub type Monitor = SuspiciousLogin<LoginAttemptRow, CookieFingerprinter, SuspiciousLoginMail>;

impl LoginUser for User { fn suspicious_login_email(&self) -> Option<&str>; }   // F8
pub struct LoginBlocked;                                                       // error type, status 403
pub enum LoginFailure { Invalid, Blocked, Throttled, Other(laravel::Error) }

pub fn bounded_identifier(raw: &str) -> Option<&str>;   // trimmed, non-empty, at most 64 chars (same bound as validate::check_username)
pub async fn authenticate(auth: &Auth<User>, monitor: &Monitor, request: &Request,
                          username: &str, password: &str) -> Result<User, LoginFailure>;
pub fn device_cookie() -> DeviceCookie;
pub fn schedule(schedule: &mut Schedule);               // prune daily, name "suspicious-login:prune"
```

`provider()` calls `spatie_suspicious_login::service_provider_with::<LoginAttemptRow, CookieFingerprinter, SuspiciousLoginMail>(CookieFingerprinter)`. Handlers inject `Inject<Monitor>`.

`configure(config, env)` starts from the provider's `Config` (already read from env) and:

1. If `SUSPICIOUS_LOGIN_GEOLOCATION` is unset, sets `geolocation = Geolocation::disabled()` (F9).
2. If `SUSPICIOUS_LOGIN_BLOCK_ON_HIGH` is true, sets `policy.on_high = [Action::Notify, Action::Block]` (F7). Notify first, then block, as the docs advise.
3. Sets `policy.blocked_response = |_| laravel::Error::new(403, LoginBlocked)` (F6).
4. Leaves thresholds, retention (default 365 days) and queue settings to the library env variables.

`authenticate` does, in order: bound the identifier (`None` returns `Invalid` without recording, so unbounded garbage never reaches the table, Requirement 3.9); `rate_limit::check`; `monitor.attempt(auth, request, identifier, &Password::from(password), false)`; map `Err` by type (`InvalidInput` to `Invalid`, `LoginBlocked` to `Blocked`, anything else to `Other`); `hit` on `Invalid`, `clear` on success. The handler in `auth.rs` keeps its token code unchanged.

The password is only ever passed as `&Password` to `attempt`, which documents that passwords never enter observation or event payloads. The module adds no logging of request bodies.

Listeners (auto-registered with `#[listener]`, like `src/listeners/mod.rs`) in `events.rs`:

| Event | Action written with `ActivityLogService::record_subject` |
|---|---|
| `SuspiciousLoginDetected(attempt)` | action `suspicious_login_detected`, causer and subject = the user id parsed from `attempt.user_id`, properties `{attempt_id, risk_score, risk_level, reasons: [check names]}` |
| `SuspiciousLoginBlocked(attempt)` | action `suspicious_login_blocked`, same shape |

Replace the table above by this rule (F27). Each listener only calls `LoginEventCollector::add(attempt_id, event)`. After `monitor.attempt` returns, `authenticate` calls `collector.flush(attempt_id)`, which writes **one** entry per login event with `record_subject`: action `suspicious_login`, causer and subject = the user, properties `{attempt_id, detected: {risk_score, risk_level, reasons} | null, blocked: bool}`. When only one of the two events was raised, the other part is `null` or `false`. When both were raised, the single entry carries both. When neither was raised (a familiar login) nothing is written. The collector is a request-scoped value, so entries of two logins never merge.

Properties contain no IP address and no fingerprint. `record_subject` swallows and logs its own errors, so a failed log write cannot fail a login.

Read endpoints in `handlers.rs`:

| Endpoint | Scope | Filters | Sorts | Fields returned |
|---|---|---|---|---|
| `GET /api/v1/security/logins` | `user_type == type_name::<User>()` and `user_id == caller.id` (JSON-encoded key) and `successful` or not, all rows | none. A `filter[user_id]` in the request is **removed** before building (Requirement 13.5), and any other filter returns 400 | `created_at` (`observed_at`), default `-created_at` | `id, ip_address, score, blocked, created_at` |
| `GET /api/v1/manager/login-attempts` | all rows | none (read-only) | `created_at`, default `-created_at` | `id, user_id, ip_address, score, blocked, created_at` |
| `GET /api/v1/admin/login-attempts` | all rows | `user_id` (exact), `blocked` (exact bool), `score` (`FilterOperator::Dynamic`, `parse_strings_as::<i64>`, column `risk_score`) | `created_at` | same as manager |

`created_at` is rendered from `observed_at` (Unix seconds) with the same timestamp JSON format other models use. The member endpoint returns only the caller's rows, including failed attempts that were linked to the user.

Every call to the manager and admin endpoints writes one activity entry: action `login_attempts_viewed`, causer and subject = the caller, properties `{route, filters}` where `filters` is the parsed `filter` object. No row data and no IP address is recorded (Requirement 13.9).

### Module: `missing_pages`

Purpose: redirect legacy URLs.

```rust
// service.rs
pub struct LegacyRedirect { pub from: &'static str, pub to: &'static str, pub status: u16 }
pub const LEGACY_REDIRECTS: &[LegacyRedirect] = &[];            // ships empty (Requirement 4.3)
pub fn rules() -> Result<RedirectRules, spatie_missing_page_redirector::Error>;

#[derive(Debug, Clone)] pub struct LaranasRedirector { rules: RedirectRules }
impl Redirector for LaranasRedirector {
    async fn redirects(&self, req: &RedirectRequest) -> laravel::Result<RedirectRules> {
        if req.path().starts_with("/api/") { return Ok(RedirectRules::default()); }   // Requirement 4.7
        Ok(self.rules.clone())
    }
}
// mod.rs
pub fn provider() -> impl ServiceProvider { spatie_missing_page_redirector::service_provider() }
pub fn configure(config, env);   // default status codes 404,302 when env unset (F12); rules stay in code
pub fn install(middleware: &mut MiddlewareStack, config: &Config);   // append RedirectsMissingPages
```

- `install` reads `APP_URL` and `MISSING_PAGE_REDIRECTOR_EXTERNAL_ORIGINS` (comma separated, default empty) from a `MissingPagesConfig` section. It builds `RedirectsMissingPages::new(LaranasRedirector, app_url)` and calls `allow_external_origin` for each listed origin. If `APP_URL` is not a bare http(s) origin, or an origin is invalid, it logs `tracing::error!` and installs nothing, so the application still serves requests. A test pins both outcomes.
- Everything else the requirements ask for is library behaviour and is tested rather than reimplemented: GET and HEAD only (4.6), no match leaves the response untouched (4.5), external targets need the allowlist (4.8), no `Host` or `Forwarded` use (4.9), `MISSING_PAGE_REDIRECTOR_ENABLED=false` skips lookup and events (4.10), loops and targets over 8192 bytes leave the original response (4.12).
- `events.rs`: `#[listener]` on `RouteWasHit` logs `missing_url` and `route` with `tracing::info!` (Requirement 4.11).
- `GET /api/v1/admin/redirect-rules` returns `LEGACY_REDIRECTS` as `{from, to, status}` rows in the Envelope. There is no write endpoint (Requirement 13.8).

### Module: `health`

Purpose: scheduled checks, stored history, probe endpoints, admin page.

```rust
// mod.rs
pub fn provider() -> impl ServiceProvider {
    spatie_health::integration::service_provider(service::factory()).without_migrations()   // F: app migration owns health_history
}
pub fn configure(config, env);                  // HealthSettings, EndpointOptions.secret_token = None (F14)
pub fn schedule(schedule: &mut Schedule) { spatie_health::integration::register_schedule(schedule); }

// service.rs
pub fn factory() -> HealthFactory;              // Arc::new(|| build_health())
fn build_health() -> spatie_health::Result<Health>;
pub struct StorageDisksCheck;                   // custom Check (Requirement 5.13)
pub struct LaravelRedisProbe;                   // RedisDiagnostics (F16)
pub async fn latest_snapshot() -> laravel::Result<Option<Snapshot>>;
```

`build_health()` starts with `Health::configured()` (history store `HealthHistory` for five days, mail, Slack and Teams channels from env) and registers, in this order:

| Check | Setting |
|---|---|
| `UsedDiskSpaceCheck` | warn above 70, fail above 90 (Requirement 5.4); path `.` |
| `DatabaseCheck::new(Arc::new(LaravelDatabase))` | default connection |
| `CacheCheck` | default store |
| `QueueCheck` | default connection and queue; uses the shared cache store |
| `DebugModeCheck::new().expected_to_be(settings.debug_mode_expected)` | F17 |
| `RedisCheck::new(Arc::new(LaravelRedisProbe))` | only when `REDIS_URL` is non-blank (Requirement 5.3) |
| `StorageDisksCheck` | see below |

`StorageDisksCheck::run` is synchronous, like every `Check`. It runs on the blocking thread the library already uses, so it calls `tokio::runtime::Handle::current().block_on(StorageDisk::query().filter(StorageDisk::is_enabled.eq(true) & StorageDisk::health_status.eq("offline")).get())`, the same pattern as the library's own `LaravelDatabase`. It returns `failed` with the disk **names** only, listing no `config` JSON (storage disk configs hold secrets). Zero offline enabled disks returns `ok`. It reads the result `DiskHealthCheckJob` already stores, so it does not probe the disks itself (Requirement 5.13).

Scheduling: `register_schedule` registers `health:check`, `health:queue-check-heartbeat` and `health:schedule-check-heartbeat`, each every minute. `QueueCheck` fails if no `queue:work` process handles the heartbeat job within five minutes, so the worker must run wherever `/health` is probed. `console/mod.rs` gets one line: `modules::health::schedule(schedule);`.

Handlers (`handlers.rs`), not the library's `web::simple/json/page` (F14):

```rust
pub async fn simple(factory: Inject<HealthFactory>) -> laravel::Result<Response>;
pub async fn json(factory: Inject<HealthFactory>, settings: Section<HealthSettings>, request: Request) -> laravel::Result<Response>;
pub async fn admin_page(request: Request) -> laravel::Result<Response>;     // Inertia admin/Health, redirect / for non-admin
```

- `simple` runs `web::handle(Endpoint::Simple, &Request{headers: {}, fresh: false}, &options_without_token, ..)` inside `integration::blocking`, building the `Context` with `Context { config, cache, clock: &SystemClock }` (all fields are public). Body is `{"healthy":bool}`, status 200 or 503.
- `json` first returns 403 `{"error":"Forbidden"}` if `settings.secret_token` is blank. Otherwise it calls `web::handle(Endpoint::Json, ..)` with `secret_token: Some(token)` and the request's `X-Secret-Token` header. The library compares in constant time and returns 403 on a mismatch. `?fresh` is passed through only here. No Role_Tier can bypass the token, including Admin (Requirement 11.9).
- `admin_page` renders `inertia::render("admin/Health", props!{ snapshot, optimizer_tools })` for an Admin (role check in the handler, redirect to `/` otherwise). `snapshot` is `latest_snapshot()` serialized, and `optimizer_tools` comes from `image_optimizer::tools_status()`.
- No library migration runs. A new migration `create_health_history_table` mirrors the library's (`id`, `finished_at` big integer indexed, `snapshot` text, guarded by `has_table`).
- Notifications use the library env variables as they are: `HEALTH_TO_ADDRESS` (mail, sender from `MAIL_FROM_ADDRESS`), `HEALTH_SLACK_WEBHOOK_URL`, `HEALTH_TEAMS_WEBHOOK_URL`, `HEALTH_NOTIFICATIONS_ENABLED`, `HEALTH_NOTIFICATIONS_ONLY_ON_FAILURE`, `HEALTH_NOTIFICATION_THROTTLE_MINUTES` (default 60).

### Module: `image_optimizer`

Purpose: shrink generated thumbnails.

```rust
// config.rs  (#[derive(Section)])
pub struct OptimizerSettings {
    #[env("IMAGE_OPTIMIZER_ENABLED", default = true)]        pub enabled: bool,
    #[env("IMAGE_OPTIMIZER_TIMEOUT_SECONDS", default = 10)]  pub timeout_seconds: u64,
    #[env("IMAGE_OPTIMIZER_BINARY_PATH")]                    pub binary_path: Option<PathBuf>,
}
// service.rs
pub fn optimize_png(png: Vec<u8>, settings: &OptimizerSettings, scratch_root: &Path) -> Vec<u8>;   // never fails
pub struct ToolStatus { pub name: &'static str, pub available: bool }
pub fn tools_status(settings: &OptimizerSettings) -> Vec<ToolStatus>;     // looks for the binaries on PATH or binary_path, does not spawn
```

`optimize_png`:

1. Return the input unchanged when `enabled` is false.
2. Create a scratch directory through `temp_dir::scratch()` (the first user of that module, Requirement 8.10). Any error returns the input unchanged after a `tracing::warn!`.
3. `path_for("in.png")` and `path_for("out.png")`; write the input.
4. Chain: `OptimizerChain::new().add_optimizer(Tool::Pngquant.with_options(["--quality=85","--force"])).add_optimizer(Tool::Optipng.with_options(["-i0","-o2","-quiet"]))`, each with `set_binary_path(dir)` when `binary_path` is set; then `.set_timeout(timeout)`, `.safe_output(true)`, `.throws(false)`, `.use_logger(TracingLogger)`.
5. `optimize_to_with_report(in, out)`. If `status == Written` and the output length is smaller than the input, read `out.png` into memory and return it. Every other outcome (`KeptOriginal`, `Discarded`, `Err`, a missing binary which appears as `Failed(Error::Io(NotFound))`) returns the input and logs.
6. The scratch value drops at the end of the function, after the bytes were read into memory (Requirement 8.9).

The call site in `ThumbnailService::generate` changes from `make_thumbnail(&bytes)` to `make_thumbnail(&bytes).map(|png| optimize_png(png, &settings, &root))` inside the existing `spawn_blocking` closure, with `settings` and `root` read before spawning (F20). Dimensions and content type are untouched (Requirement 6.8). `pngquant` is lossy at quality 85, which is the library default for PNG.

### Module: `url_signing`

Purpose: expiring absolute URLs. No endpoint of its own. One production use case and call site pair: the review link of the suspicious-login warning mail (F25, "Expiring review link").

```rust
// config.rs
#[derive(Debug, Clone, Section)]
pub struct UrlSigningConfig {
    #[env("URL_SIGNER_KEY", required)] pub key: SigningKey,       // FromStr: at least 32 characters (F22)
    #[env("APP_URL", required)]        pub app_url: String,
}
// service.rs
pub struct UrlSigning { signer: Sha256UrlSigner, origin: String }
impl UrlSigning {
    pub fn new(key: &SigningKey, app_url: &str) -> Result<Self, UrlSigningError>;
    pub fn with_clock(self, clock: impl Fn() -> i64 + Send + Sync + 'static) -> Self;
    pub fn sign(&self, url: &str, lifetime_seconds: i64) -> Result<String, UrlSigningError>;
    pub fn validate(&self, url: &str) -> bool;
}
pub enum UrlSigningError { Fragment, ForeignOrigin, Signer(spatie_url_signer::Error) }   // InvalidExpiration comes through Signer
```

`sign` rejects a URL with `#` (`Fragment`), a URL whose origin is not `APP_URL`'s (`ForeignOrigin`, Requirement 7.3), and a negative lifetime (the library returns `Error::InvalidExpiration`, which is passed through). `Md5UrlSigner` is not imported. The key and signed URL query strings are never logged: the type's `Debug` is `[REDACTED]` in the library, and the service adds no logging above `debug` level (Requirement 7.11). `register(app)` binds a singleton for the container, used by the call sites below and by tests.

#### Expiring review link (Requirements 7.9 and 7.10)

Use case: a medium or high risk login queues a warning mail (Requirement 3.10). The mail links to the member's login history and must stop working after a day, and must not be forgeable, because the page uses the link to highlight one attempt.

```rust
// suspicious_login/mail.rs
pub struct ReviewMail;        // third type parameter of Monitor, replaces the library mail body
fn review_link(signing: &UrlSigning, attempt_id: &str, lifetime_seconds: i64) -> Result<String, UrlSigningError> {
    signing.sign(&format!("{app_url}/security/logins?attempt={attempt_id}"), lifetime_seconds)
}
// suspicious_login/handlers.rs, member_history_page
let url = format!("{app_url}{}", request.path_and_query());   // APP_URL, never the Host header
let highlight = request.query("attempt").filter(|_| signing.validate(&url));
```

- The mail is queued on the configured queue connection, as before. If `review_link` returns an error, the mail is sent without the link and the error is logged at `warn` without the URL.
- The page is behind `Authenticate`, so a guest who follows the link logs in first. A missing, expired or tampered signature is not an error: the page renders normally with no highlight.
- Clock: production uses the system clock. Tests inject `with_clock`.
- Why not the framework signed route: it is bound to named routes and the application key, and cannot be built or checked with an injected clock outside a request. `UrlSigning` uses its own `URL_SIGNER_KEY`, so rotating it invalidates only these links and not `/view/{path}` links.
- Verify at compile time that the `Mailer` type parameter of `SuspiciousLogin` allows a custom body. Fallback: the `SuspiciousLoginDetected` listener queues a LaraNAS mailable for medium and high scores and the library mail is disabled through its `Policy`.

### Module: `temp_dir`

```rust
// config.rs
#[derive(Debug, Clone, Section)]
pub struct TempDirConfig { #[env("TEMP_DIR_ROOT", default = "storage/app/tmp")] pub root: PathBuf }
// service.rs
pub fn scratch() -> Result<TemporaryDirectory, spatie_temporary_directory::Error>;
pub fn scratch_in(root: &Path) -> Result<TemporaryDirectory, spatie_temporary_directory::Error>;
```

`scratch_in` is `TemporaryDirectory::new().location(root).permission(0o700).delete_when_destroyed(true).create()`. It generates the name (never `name(..)`, never `force()`). On non-Unix platforms the library ignores the permission argument. Callers build every file path with `path_for`. When `path_for` returns `InvalidChildPath` the caller returns an error and does not fall back to `PathBuf::join` (Requirement 8.8). Drop-based cleanup is best effort (crash or abort skips it), so `storage/app/tmp` is added to `.gitignore` and the README mentions that it may hold leftovers after a crash and is safe to empty when the application is stopped.

### Module: `csp`

Purpose: send a Content-Security-Policy with a per-request nonce on every response, and receive violation reports. Crate `spatie-laravel-csp` 0.1.1 (`spatie_csp`, docs https://spatie.be/docs/laravel-csp-rust/v1). Requirements 14.1 to 14.35, findings F29 to F35.

```rust
// mod.rs
pub fn provider() -> impl ServiceProvider { spatie_csp::service_provider() }
pub fn configure(config: &mut ConfigBuilder, env: &Env);        // with_config, after provider defaults
pub fn install(middleware: &mut Middleware, config: &Config);   // global: AddCspHeaders::new()
pub fn nonce_active() -> bool;                                  // view::csp_nonce().is_some(); used by CachePublic
pub mod routes { pub fn public(route: &mut Router); }           // POST /csp-report

// config.rs:   LaranasCspConfig (Section) { report_only: bool, report_rate_limit_per_minute: u32 }
// service.rs:  EXTRA_SOURCES, apply_mode(..), report_endpoint(app_url) -> Option<String>, sanitize(..), summarize(..)
// handlers.rs: report
```

**Wiring.** `providers.add(modules::csp::provider())` in `with_providers`; `modules::csp::configure(config, env)` in `with_config`; `modules::csp::install(middleware, config)` as the first global middleware in `with_middleware`, so it wraps `missing_pages`, the `web` group (`CachePublic`, Inertia) and every route (Requirement 14.6). The Provider does not register the middleware (Requirement 14.5). Per-route `AddCspHeaders::using(preset)` replaces the configured policies for that route; LaraNAS does not use it today. `src/app.rs` names the module only through these functions (Requirement 10.5).

```mermaid
sequenceDiagram
    participant B as Browser
    participant CSP as AddCspHeaders (global, outermost)
    participant W as web group (session, CSRF)
    participant C as CachePublic
    participant I as Inertia + app.html
    B->>CSP: GET /login
    CSP->>CSP: new nonce, registered for the view layer
    CSP->>W: next
    W->>C: guest
    C->>C: nonce_active() is true, bypass cache
    C->>I: next
    I-->>B: HTML (Vite tags carry the nonce) + header script-src 'nonce-...'
```

**Configuration (`configure`).**

1. The library `Config` comes from the provider defaults: `enabled`, `nonce_enabled` and `enabled_while_hot_reloading` from `CSP_*`, `nonce_generator` = `RandomNonce` (32 bytes of OS randomness). Malformed booleans stop startup (Requirement 14.9).
2. Enforce mode (default): `policy.presets = [Basic]`, `report_only` empty. Csp_Report_Only_Mode (`CSP_REPORT_ONLY=true`): `policy.presets` cleared, `report_only.presets = [Basic]` (F32).
3. `EXTRA_SOURCES` goes into the directives of the active policy: `style-src` and `font-src` add `https://fonts.bunny.net`, `img-src` adds `blob:` and `data:` (F31).
4. Reporting: when `CSP_REPORT_URI` is unset and `APP_URL` is a bare http(s) origin, `report_uri` = `report_only_uri` = `{APP_URL}/csp-report`, `report_to` = `report_only_to` = `csp-endpoint`, and `reporting_endpoints` = `[("csp-endpoint", "{APP_URL}/csp-report")]`. Each explicit variable replaces its own field. A bad `APP_URL` without an override logs `tracing::error!` and leaves the reporting fields empty (Requirement 14.30).
5. Without the Provider, `configure` reads the library config with `Config::get`, does nothing on `None`, and `install` appends a pass-through middleware that calls `warn_missing_provider("csp")` once (Requirement 14.32). This is the pattern of the other provider-backed modules.

**Response cache interaction (F29).** `CachePublic::handle` (`src/modules/response_cache/service.rs`) gets one more early return after the existing `X-Inertia` and signed-in checks: when `crate::modules::csp::nonce_active()` is true it calls `next.run(request)` directly. The check is made at runtime, so it is also correct when `public/hot` exists or `CSP_NONCE_ENABLED=false`. No header or body of a nonce-bearing response is ever stored. `CACHEABLE_PATHS` stays `["/login"]`.

**Report receiver (`POST /csp-report`, F33).**

```rust
const MAX_BODY: usize = 16 * 1024;
const FIELD_MAX: usize = 200;
pub async fn report(request: Request) -> laravel::Result<Response> {
    // 1. rate_limit::check("csp-report:{ip}", per minute = cfg.report_rate_limit_per_minute), over -> 429
    // 2. content type is application/csp-report or application/reports+json, else 415
    // 3. Content-Length > MAX_BODY -> 413; read at most MAX_BODY + 1 bytes, longer -> 413
    // 4. serde_json::from_slice::<Value>; Err -> 204, nothing from the body is logged
    // 5. summarize: the legacy {"csp-report": {..}} object, or each element of a reports+json array (max 10),
    //    keeping only blocked-uri/blockedURL, violated-directive, effective-directive, document-uri/documentURL;
    //    sanitize(..) drops control characters and truncates to FIELD_MAX characters
    // 6. tracing::warn!(target: "csp", ..); 204 with an empty body
}
```

The rate limit runs first, so a flood is refused before any parsing. The handler never writes a body, so it cannot echo input, and it touches no database (Requirements 9.7 and 9.15 unaffected). The route is mounted from `areas::mount_public` with `.without_middleware::<BearerSkipsForgery>()`, like `login` and `refresh` in `src/routes/api.rs`. Verify at compile time that a token-less request reaches the handler and is not answered with 419. `README.md` notes that a reverse proxy should also cap the request body of `/csp-report`.

**Nonce rules for developers.** Never cache nonce-bearing HTML separately from its matching response headers; after F29 nothing in LaraNAS caches HTML while the nonce is active. Any new inline script in `app.html` uses `{{ csp_nonce() }}` (F30).

### Frontend (Inertia, React)

Pages, one file each, in the area directory of the Role_Guard that protects the route:

| Page | Route | Data source |
|---|---|---|
| `member/ShareLinks` | `/share-links` | `GET /api/v1/share-links` |
| `member/LoginHistory` | `/security/logins` | `GET /api/v1/security/logins` |
| `manager/ShareLinks` | `/manager/share-links` | `GET /api/v1/manager/share-links` |
| `manager/LoginAttempts` | `/manager/login-attempts` | `GET /api/v1/manager/login-attempts` |
| `admin/Users` | `/admin/users` | `GET /api/v1/admin/users` |
| `admin/LoginAttempts` | `/admin/login-attempts` | `GET /api/v1/admin/login-attempts` |
| `admin/Health` | `/admin/health` | page props from the handler |

- `ROUTE_LINKS` in `MobileNav.tsx` gets seven entries with `minRole` `member` (2), `manager` (2) and `admin` (3). `TopMenu` and `MobileNav` already filter with `canSee(role, minRole)`, and `role` comes from the shared `auth.role` prop, so Requirements 12.7 to 12.10 need no new server prop.
- Pages use the existing `lib/api.ts` client for the `GET` calls and show `message` from a failed Envelope (Requirement 12.13). Page texts are Vietnamese, as in the rest of the UI.
- `tests/js/` gets one test that renders both menus for `member`, `manager` and `admin` and asserts the exact link sets (Requirement 12.14).
- Verify at implementation time that the default Inertia resolver finds nested names such as `member/ShareLinks`; if it does not, add a glob resolver in `resources/js/app.tsx`.

## Data Models

### Migrations (forward-only, under `database/migrations/`)

1. `2026_12_11_000100_create_suspicious_login_attempts_table.rs`

```rust
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    spatie_suspicious_login::migrate(tx).await?;              // creates suspicious_login_attempts
    tx.schema().alter("suspicious_login_attempts", |table| {
        table.string("ip_address").nullable();
        table.small_integer("risk_score").nullable();
        table.index(["risk_score", "observed_at"]);
    }).await
}
```

| Column | Type | Source | Used by |
|---|---|---|---|
| `id` | string, primary | library | |
| `user_type` | string | library | scoping |
| `user_id` | string, nullable | library (JSON-encoded key, `"5"` for id 5) | filter, scoping |
| `identifier` | string, nullable | library | credential-stuffing check |
| `successful`, `blocked` | boolean | library | history, filter |
| `observed_at` | big integer, indexed | library (Unix seconds) | sort, prune |
| `data` | text | library (full observation, includes the device fingerprint) | never sent to a client |
| `ip_address` | string, nullable | LaraNAS | list field |
| `risk_score` | small integer, nullable | LaraNAS | filter `score`, list field |

2. `2026_12_11_000200_create_health_history_table.rs`: `id`, `finished_at` (big integer, indexed), `snapshot` (text), skipped when the table exists. Mirrors the library migration so that `HealthHistory` works unchanged.

Both migrations are new files. No existing migration changes (Requirement 9.6). They use the transaction form (`&mut AnyTransaction`), so a failure rolls back cleanly on Postgres.

### Configuration sections and environment variables

Every variable a module reads is declared in that module's `config.rs` or documented there when the library reads it. `.env.example` gets one line per variable with a placeholder.

| Variable | Module | Default | Purpose |
|---|---|---|---|
| `RESPONSE_CACHE_LIFETIME_SECONDS` | response_cache | `3600` | Cache lifetime. `0` disables caching. |
| `RESPONSE_CACHE_DRIVER` | response_cache | `CACHE_STORE` | Cache store name. Use a shared store in production. |
| `RESPONSE_CACHE_ENABLED`, `RESPONSE_CACHE_NAMESPACE` | response_cache | `true`, `laranas-public` | Library variables. |
| `SUSPICIOUS_LOGIN_ENABLED` | suspicious_login | `true` | Library variable. |
| `SUSPICIOUS_LOGIN_GEOLOCATION` | suspicious_login | `null` (forced when unset) | `null`, `ipinfo`, `cloudflare`, `maxmind`. Anything but `null` sends or reads IP data. |
| `SUSPICIOUS_LOGIN_MEDIUM_THRESHOLD`, `_HIGH_THRESHOLD` | suspicious_login | `40`, `70` | Library variables. |
| `SUSPICIOUS_LOGIN_RETENTION_DAYS` | suspicious_login | `365` | Prune cutoff. |
| `SUSPICIOUS_LOGIN_MAILER`, `_QUEUE_CONNECTION`, `_QUEUE` | suspicious_login | unset | Warning mail delivery. |
| `SUSPICIOUS_LOGIN_BLOCK_ON_HIGH` | suspicious_login | `false` | New. Adds `Block` to the high-risk actions. |
| `LOGIN_MAX_FAILED_ATTEMPTS_PER_MINUTE` | suspicious_login | `5` | New. Failed-login limiter (F10). |
| `MISSING_PAGE_REDIRECTOR_ENABLED` | missing_pages | `true` | Library variable. |
| `MISSING_PAGE_REDIRECTOR_STATUS_CODES` | missing_pages | `404,302` | Library variable, LaraNAS default (F12). |
| `MISSING_PAGE_REDIRECTOR_EXTERNAL_ORIGINS` | missing_pages | empty | New. Comma separated origins allowed as redirect targets. |
| `APP_URL` | missing_pages, url_signing | `http://localhost:8000` | Canonical origin. Must be a bare http(s) origin. |
| `HEALTH_SECRET_TOKEN` | health | unset | Token for `GET /health/json`. Blank means 403. |
| `HEALTH_DEBUG_MODE_EXPECTED` | health | `false` | New. Expected value of `APP_DEBUG` for the debug-mode check. |
| `HEALTH_TO_ADDRESS`, `HEALTH_SLACK_WEBHOOK_URL`, `HEALTH_TEAMS_WEBHOOK_URL` | health | unset | Notification channels. |
| `HEALTH_NOTIFICATIONS_ENABLED`, `_ONLY_ON_FAILURE`, `HEALTH_NOTIFICATION_THROTTLE_MINUTES` | health | `true`, `false`, `60` | Library variables. |
| `IMAGE_OPTIMIZER_ENABLED` | image_optimizer | `true` | |
| `IMAGE_OPTIMIZER_TIMEOUT_SECONDS` | image_optimizer | `10` | Per tool. |
| `IMAGE_OPTIMIZER_BINARY_PATH` | image_optimizer | unset | Directory holding the tools. Tests set it to an empty directory. |
| `URL_SIGNER_KEY` | url_signing | required | At least 32 random characters. `.env.example` shows a placeholder and `openssl rand -hex 32`. |
| `TEMP_DIR_ROOT` | temp_dir | `storage/app/tmp` | Parent of scratch directories. |
| `CSP_ENABLED` | csp | `true` | Library variable. `false` sends no header. `src/testing.rs` sets `false`. |
| `CSP_NONCE_ENABLED` | csp | `true` | Library variable. Per-request nonce. |
| `CSP_ENABLED_WHILE_HOT_RELOADING` | csp | `false` | Library variable. No header while `public/hot` exists. |
| `CSP_REPORT_ONLY` | csp | `false` | New. `true` sends `Basic` in `Content-Security-Policy-Report-Only` and enforces nothing. |
| `CSP_REPORT_URI`, `CSP_REPORT_TO`, `CSP_REPORT_ONLY_URI`, `CSP_REPORT_ONLY_TO` | csp | `{APP_URL}/csp-report`, `csp-endpoint` | Library variables. Each overrides the LaraNAS default for its own field. |
| `CSP_REPORT_RATE_LIMIT_PER_MINUTE` | csp | `30` | New. Reports accepted per client IP and minute by `POST /csp-report`. |

Variables of the libraries that LaraNAS does not use and does not document: `QUERY_BUILDER_*` (settings are forced or defaulted in code), `RESPONSE_CACHE_LIFETIME`, `HEALTH_ALWAYS_SEND_FRESH_RESULTS`, `SCHEDULE_HEARTBEAT_URL`, `HORIZON_HEARTBEAT_URL`, `OH_DEAR_HEALTH_CHECK_SECRET`.

`src/testing.rs` adds: `RESPONSE_CACHE_DRIVER=memory`, `URL_SIGNER_KEY=<test key of 40 characters>`, `SUSPICIOUS_LOGIN_GEOLOCATION=null`, `HEALTH_DEBUG_MODE_EXPECTED=true`, `HEALTH_SECRET_TOKEN=<test token>`. CI and any deployment manifest must set `URL_SIGNER_KEY` too, because the application will not start without it.

### Response shapes (all inside the existing Envelope)

```jsonc
// GET /api/v1/admin/users?filter[name]=jo&sort=-created_at&page=2&per_page=10
{ "success": true, "data": { "users": { /* Paginator: data, total, per_page, current_page, ... */ } } }

// GET /api/v1/security/logins
{ "success": true, "data": { "attempts": { "data": [ { "id": "…", "ip_address": "203.0.113.9", "score": 25, "blocked": false, "created_at": "…" } ], "total": 1, "per_page": 25, "current_page": 1 } } }

// 400 for an unknown or malformed parameter
{ "success": false, "message": "<Vietnamese message from messages::invalid_query>" }
```

Fields that never appear in any response from this feature: `password`, `remember_token`, `token_hash`, and the `data` column of `suspicious_login_attempts` (Requirements 2.6, 13.4). Handlers build output from `serialize.rs` functions that list fields explicitly, so a new column does not leak by default.


## Correctness Properties

*A property is a characteristic or behavior that should hold true across all valid executions of a system-essentially, a formal statement about what the system should do. Properties serve as the bridge between human-readable specifications and machine-verifiable correctness guarantees.*

### Property 1: Cacheable-path allowlist is exact

*For any* request path string, `response_cache::is_cacheable(path)` returns `true` if and only if `path` is exactly one of the entries in `CACHEABLE_PATHS`, and `false` for every path starting with `/api/v1`, `/view/`, or `/file-request/`, and for every other path not on the allowlist.

**Validates: Requirements 1.3**

### Property 2: Zero lifetime disables the cache

*For any* configured `RESPONSE_CACHE_LIFETIME_SECONDS` value, when the value is `0` the resulting `Config.lifetime` passed to the library is `Duration::ZERO` (which the library treats as "skip read and write"), and for any positive value the resulting `Config.lifetime` equals that value in seconds.

**Validates: Requirements 1.5, 1.6**

### Property 3: A listing's scope is never widened by a filter

*For any* backing dataset of rows with varying owners/roles, *for any* combination of allowlisted filters and sorts applied through `QueryBuilder`, every row in the result is also a member of the pre-applied ownership/role scope (the query passed into `QueryBuilder::new`).

**Validates: Requirements 2.3, 2.17**

### Property 4: Unknown listing parameters are always rejected, never partially applied

*For any* random filter, sort, include or field name not present in a listing endpoint's allowlist, building the query returns an error that maps to HTTP 400, and the query is never executed with that unknown parameter silently ignored or partially applied.

**Validates: Requirements 2.5**

### Property 5: Sensitive columns never appear in a listing or login-history response

*For any* `User`, `ShareLink`, or login-attempt row and *for any* serializer in `serialize.rs` or the `suspicious_login` module used by a Listing_Endpoint, the resulting JSON object's keys never include `password`, `remember_token`, `token_hash`, or `data`.

**Validates: Requirements 2.6, 13.4**

### Property 6: Page size is always clamped into [1, 100] with default 25

*For any* requested `per_page` value, including negative, zero, non-numeric, or very large values, `query_listing::page_params` returns an effective `per_page` in the inclusive range 1 to 100, defaulting to 25 when the request supplies no valid value.

**Validates: Requirements 2.9**

### Property 7: Bounded login identifiers never carry a password, and invalid identifiers are rejected before reaching the monitor

*For any* raw identifier string, including empty, whitespace-only, overlong, or control-character strings, `suspicious_login::bounded_identifier` either returns a trimmed, length-bounded, nonempty string or rejects the input; and *for any* login attempt recorded through the monitor, the serialized observation (`LoginAttempt`, and the `data` column it is stored in) never contains the plaintext password supplied to that attempt.

**Validates: Requirements 3.9**

### Property 8: Every successful login response keeps the token-pair envelope shape

*For any* user and *for any* outcome where `suspicious_login::authenticate` returns `Ok(user)`, the resulting HTTP response envelope contains the same fields as before this feature: `access_token`, `refresh_token`, `token_type`, and `expires_in`, with no field removed or renamed.

**Validates: Requirements 3.18**

### Property 9: Redirect rules only ever fire for GET/HEAD and never for `/api/`

*For any* HTTP method, *for any* request path, and *for any* configured rule set, `LaranasRedirector::redirects` returns an empty rule set whenever the path starts with `/api/`, and the `RedirectsMissingPages` middleware never issues a redirect for a method other than GET or HEAD, regardless of whether a rule matches the path.

**Validates: Requirements 4.6, 4.7**

### Property 10: External redirect targets require the allowlist

*For any* configured redirect rule whose target origin differs from the canonical `APP_URL` origin, and *for any* set of allowed external origins, the middleware redirects to that target if and only if the target's origin is a member of the allowed-origins set; otherwise the original response is left unchanged.

**Validates: Requirements 4.8, 4.9**

### Property 13: Thumbnail optimization never produces corrupt or larger-than-original output

*For any* simulated outcome of the optimizer chain (missing binary, non-zero exit, timeout, output not smaller, output smaller), and *for any* `IMAGE_OPTIMIZER_ENABLED` value, `image_optimizer::optimize_png` returns either the unmodified input bytes or optimized bytes that are strictly smaller than the input, and never panics, never returns empty bytes, and never fails the call.

**Validates: Requirements 6.6, 6.7, 6.9**

### Property 23: Timeouts always fall back to the unoptimized thumbnail

*For any* input PNG bytes, when `IMAGE_OPTIMIZER_TIMEOUT_SECONDS` is `0` (a zero timeout budget), `optimize_png` starts no tool and returns exactly the input bytes; and *for any* PNG bytes and *for any* chain outcome that is a timeout, it also returns exactly the input bytes.

**Validates: Requirements 6.13, 6.145.10, 11.9**

### Property 12: The storage-disk health check fails exactly when an enabled disk is offline

*For any* generated set of `StorageDisk` rows with arbitrary combinations of `is_enabled` and `health_status`, `StorageDisksCheck::run` returns a failed result if and only if at least one row has `is_enabled = true` and `health_status = "offline"`.

**Validates: Requirements 5.13**

### Property 13: Thumbnail optimization never produces corrupt or larger-than-original output

*For any* simulated outcome of the optimizer chain (missing binary, non-zero exit, timeout, output not smaller, output smaller), `image_optimizer::optimize_png` returns either the unmodified input bytes or optimized bytes that are strictly smaller than the input, and never panics, never returns empty bytes, and never fails the call.

**Validates: Requirements 6.6, 6.7**

### Property 14: Optimized thumbnails preserve the decoded dimensions of the unoptimized thumbnail

*For any* valid image accepted by `make_thumbnail`, decoding the bytes returned after optimization through the `image` crate yields the same width and height as decoding the bytes before optimization.

**Validates: Requirements 6.11**

### Property 15: URL signing rejects past expirations, foreign origins, and fragments

*For any* URL string and *for any* requested lifetime or absolute expiration, `UrlSigning::sign` returns an error when the expiration is in the past, when the URL's origin is not the configured `APP_URL` origin, or when the URL contains a `#` fragment; and succeeds for every other valid combination.

**Validates: Requirements 7.3, 7.4, 7.6**

### Property 16: Signing then validating succeeds at signing time

*For any* URL and lifetime accepted by `sign`, calling `validate` on the freshly signed URL immediately afterward returns `true`.

**Validates: Requirements 7.13**

### Property 17: Signed URLs are valid through their exact expiry second and invalid after, and reject tampering

*For any* signed URL, `validate` returns `true` at the exact expiry second, `false` one second after expiry, and `false` when the host or the signature portion of the URL has been modified.

**Validates: Requirements 7.14**

### Property 18: Scratch directories get distinct names and are removed when dropped

*For any* number of sequential calls to `temp_dir::scratch`, each call produces a directory with a name distinct from every previous call, and after the returned value is dropped, the directory no longer exists on disk.

**Validates: Requirements 8.7, 8.9, 8.11**

### Property 19: Every Area_Route response status matches the access matrix for every Role_Tier

*For any* route in the Area_Route_Map and *for any* of the four Role_Tiers (Guest, Member, Manager, Admin), the HTTP response status of a request to that route matches the corresponding cell of the access matrix in Requirement 11.8, using `User::factory().admin()/.manager()/.member()` and an unauthenticated Guest request.

**Validates: Requirements 11.4, 11.5, 11.13**

### Property 20: An Admin_Area handler's own role check agrees with the route guard

*For any* user and *for any* sequence of role grants or revocations applied before the request, the handler-level `permissions::has_role` check inside an Admin_Area handler produces the same allow/deny decision as the route-level `require_admin` guard for that same request.

**Validates: Requirements 11.6**

### Property 21: The member login-history endpoint ignores any supplied `filter[user_id]`

*For any* caller and *for any* attempted `filter[user_id]` value, including the ids of other real users, the rows returned by `GET /api/v1/security/logins` always equal exactly the caller's own rows in the Login_Attempt_Table, unaffected by the supplied filter.

**Validates: Requirements 13.5**

### Property 22: Login-attempt audit entries never contain row data or IP addresses

*For any* set of filter values supplied to `GET /api/v1/manager/login-attempts` or `GET /api/v1/admin/login-attempts`, and *for any* number of rows returned, the resulting `ActivityLogService` entry's properties contain only `{route, filters}` and never contain an IP address string or any field from the returned rows.

**Validates: Requirements 13.9**

### Property 28: A CSP-protected response's header nonce equals every nonce in its body, and no two responses share a nonce

*For any* sequence of requests to CSP-protected pages (`/login` as a Guest, `/` as an authenticated user), every response has the nonce in its `Content-Security-Policy` header equal to every `nonce` attribute in its body, and the nonces of any two distinct responses differ. While the nonce is active no response comes from the response cache, so a repeated `/login` request runs the handler again.

**Validates: Requirements 14.14, 14.16, 14.17**

### Property 29: The report receiver never echoes input and enforces its size limit

*For any* request body (random bytes, valid and invalid JSON, nested objects, control characters, strings longer than 200 characters) and *for any* content type, the response body of `POST /csp-report` is empty; a body longer than 16 KiB with an accepted content type yields 413 and is never parsed; an unaccepted content type yields 415; any other body yields 204; and every logged summary contains only the four allowed fields, each free of control characters and at most 200 characters long.

**Validates: Requirements 14.21, 14.22, 14.23, 14.25, 14.26, 14.27**

## Error Handling

| Source of failure | Handling | Response / effect |
|---|---|---|
| `QueryBuilder::build()` returns `NotAllowed`, `InvalidFilterOperand`, `ExpectedScalar`, `ExpectedText`, `InvalidDynamicOperator`, `OrderedNullComparison`, `MalformedParameter`, `UnclosedParameter`, `ParameterNestingTooDeep`, `InvalidArrayIndex`, `ArrayIndexTooLarge`, or `InvalidPagination` | Mapped by `query_listing::into_response` | 400 Envelope with a Vietnamese message naming the category (filter, sort, include, fields, paging); the allowlist itself is never echoed |
| `QueryBuilder::build()` returns `Framework` or `Json` | Propagated with `?` | 500, reported through the framework's error handler like any other internal error |
| `ResponseCache::clear()` returns `Err` | Logged with `tracing::error!`, then returned | Caller (future call site) sees the error instead of a false success, per Requirement 1.8 |
| `SuspiciousLogin::attempt` returns `InvalidInput` (credentials rejected) | `rate_limit::hit` records the failure, no record of a block | 401 Envelope, same message as before this feature |
| `SuspiciousLogin::attempt` returns `LoginBlocked` | Session already ended by the library; no tokens issued | 403 Envelope with a Vietnamese message; no `access_token`/`refresh_token` fields |
| `rate_limit::check` returns `TooManyAttempts` before the monitor runs | No attempt recorded, no DB write | 429 Envelope |
| `monitor.attempt` returns any other `laravel::Error` (DB, mail, queue failure) | Propagated with `?` | 500, reported through the framework's error handler |
| `RedirectsMissingPages` provider errors (invalid rule, invalid origin) at startup | `missing_pages::install` logs with `tracing::error!` and installs no middleware | Application still boots and serves requests without legacy redirects (Requirement 9.12) |
| `Redirector::redirects` returns `Err` | Propagated to the framework's error handler per the library's contract | Not disguised as a miss; surfaces as a 500 for that request |
| `Health` probe (`Check::run`) returns `Err` | Library reports it privately through `laravel::report`, records a `crashed` result | `/health` and `/health/json` show the crashed status without exposing the probe's private error text |
| `HEALTH_SECRET_TOKEN` is blank or the supplied header does not match | `handlers::json` returns early | 403 with no detail, before any check runs or any snapshot is read |
| `OptimizerChain` reports `Failed`, `Discarded`, or a missing binary | Logged with `tracing::warn!` through `TracingLogger`, original bytes kept | Thumbnail generation never fails because of the optimizer; the unoptimized PNG is stored |
| `temp_dir::scratch` (or `scratch_in`) returns `Err` | Caller logs with `tracing::warn!` and skips optimization, keeping the original bytes | No scratch-directory failure can fail thumbnail generation (Requirement 6.4 is best-effort, not blocking) |
| `TemporaryDirectory::path_for` returns `InvalidChildPath` | Caller returns the error directly; never retried with `PathBuf::join` | Propagated to the caller's own error handling, per Requirement 8.8 |
| `UrlSigning::sign` returns `Fragment`, `ForeignOrigin`, or the wrapped `Signer(Error::InvalidExpiration)` | Propagated to `suspicious_login::mail` | The warning mail is still queued, without the review link. The error is logged at `warn` without the URL |
| `UrlSigning::validate` returns `false` in `member_history_page` | Treated as no highlight | Page renders normally, no error |
| `URL_SIGNER_KEY` missing or shorter than 32 characters | Framework's `required` environment validation, or the custom `FromStr` on `SigningKey` | Application refuses to start and lists the problem, per Requirement 7.2 |
| `ActivityLogService::record_subject` fails while logging a login-attempt read | Swallowed and logged with `tracing::warn!`, as the existing service already does | The read endpoint still returns its data; an audit-log failure never blocks a read |
| `csp` Provider missing | `configure` and `install` do nothing beyond one `warn` through `warn_missing_provider("csp")` | No CSP header, `CachePublic` keeps its Requirement 1 behaviour, application boots (Requirement 14.32) |
| A CSP boolean variable is malformed | Library stops startup and names the variable | Application refuses to start (Requirement 14.9) |
| `APP_URL` is not a bare http(s) origin and `CSP_REPORT_URI` is unset | `tracing::error!`, reporting fields left empty | Policy is still sent; violations are not reported (Requirement 14.30) |
| `POST /csp-report` over the rate limit, wrong content type or oversized body | Early return before parsing | 429, 415 or 413 with an empty body |
| `POST /csp-report` body is not valid JSON | Dropped | 204, nothing from the body is logged |

## Testing Strategy

**Dual approach.** Unit and integration tests cover specific examples, edge cases, and scenarios that are not meaningfully universal (endpoint existence, exact menu contents, specific role/route combinations beyond the matrix, the documented missing-binary scenario). Property-based tests cover the twenty-two properties above, each as a single property test with a minimum of 100 iterations.

**Property-based testing library.** `proptest` (already a dev-dependency, used by `tests/*_prop.rs` in this codebase). Each new property test is a top-level `tests/<topic>_prop.rs` file (for example `tests/query_listing_scope_prop.rs`, `tests/suspicious_login_identifier_prop.rs`, `tests/image_optimizer_fallback_prop.rs`, `tests/url_signing_prop.rs`, `tests/temp_dir_prop.rs`, `tests/missing_pages_redirect_prop.rs`, `tests/health_secret_token_prop.rs`, `tests/area_route_matrix_prop.rs`), following the existing `CASES`-constant and `TestRunner` pattern seen in `tests/auth_role_field_prop.rs`. Each test file's header comment and each `proptest!` block are tagged in the format:

**Feature: spatie-rust-libs-integration, Property N: &lt;property text&gt;**

Properties over pure functions (`is_cacheable`, `bounded_identifier`, `page_params`, `optimize_png`'s outcome mapping, `UrlSigning::sign`/`validate`, the redirect rule matcher, the storage-disk check's pure predicate) are tested directly with generated inputs and no database. Properties that exercise HTTP behavior (the access-matrix property, the listing-scope property, the login-history scoping property, the audit-log property) run against the real application through `#[laravel::test]` with `app.get(...)`/`app.post(...)`, generated factories, and `refresh_database()`, following `.agents/skills/testing-laravel-rust-apps/SKILL.md`.

**Unit and integration tests**, one file per module prefixed with the module name (Requirement 10.11):

- `tests/modules_response_cache.rs`: two identical `/login` requests hit the handler once; the second response's CSRF token matches the second session's token (Requirement 1.10); `clear()` on a forced backend error logs and returns the error (Requirement 1.8); `/api/v1/*`, `/view/{path}` and `/file-request/{token}` are never cached even if added to a test allowlist variant.
- `tests/modules_query_listing.rs`: `sort=-created_at` orders descending; `filter[name]=<text>` matches case-insensitively; a non-admin gets 403 from `/api/v1/admin/users`; a Member gets 403 from `/api/v1/manager/share-links`; `/api/v1/share-links` never returns another user's link.
- `tests/modules_suspicious_login.rs`: first login is familiar; a login from a new device scores higher than the first; a blocked login leaves no session and issues no tokens; `SUSPICIOUS_LOGIN_GEOLOCATION=null` sends no IP to an external service (mocked/faked); the daily `suspicious-login:prune` task is registered under that exact name.
- `tests/modules_missing_pages.rs`: rule matching, the `/api/` exclusion, the method restriction, and the external-origin allowlist, using `laravel::event::fake()` to assert `RouteWasHit`/`RedirectNotFound` dispatches, mirroring the library's own documented test shape.
- `tests/modules_health.rs`: `GET /health` returns 200 when a healthy snapshot exists and 503 before any run or when unhealthy; `GET /health/json` rejects a missing/wrong secret token with no detail in the body; the custom disk check fails when a `StorageDisk::factory().offline()` row is enabled.
- `tests/modules_image_optimizer.rs`: pointing `IMAGE_OPTIMIZER_BINARY_PATH` at an empty directory still produces a usable (unoptimized) thumbnail, exercising the documented missing-binary fallback test (Requirement 6.12).
- `tests/modules_url_signing.rs`: the documented usage examples from the library guide, run against the LaraNAS-configured `UrlSigning` service (key length, origin check, fragment rejection) as concrete examples alongside the properties above.
- `tests/modules_temp_dir.rs`: a path containing `..` is rejected by `path_for`; building a path with `PathBuf::join` is never exercised by production code (reviewed, not generated).
- `tests/area_route_access.rs`: builds the full access matrix as example-based assertions keyed off `AREA_ROUTES`, complementing the property test with routes that have only one meaningful tier transition.

**CSP tests** (Requirement 14.35). `tests/csp_nonce_prop.rs` (Property 28) runs `#[laravel::test]` with `CSP_ENABLED=true`, because it exercises the real middleware order. `tests/csp_report_prop.rs` (Property 29) posts generated bodies through `app.post` with the rate limit raised, so that it does not mask the size rule. `tests/modules_csp.rs` holds the examples: header present on `/login` and on `/` for a Member; absent with `CSP_ENABLED=false`; `Content-Security-Policy-Report-Only` and no enforcing header with `CSP_REPORT_ONLY=true`; a response that already has a CSP header keeps it; the Vite tags of an Inertia page carry the nonce and the `data-page` JSON block is present; no header while `public/hot` exists; a token-less `POST /csp-report` returns 204; the 31st report in one minute from one IP returns 429; the reporting URL defaults to `{APP_URL}/csp-report` unless `CSP_REPORT_URI` is set. `tests/modules_provider_removal.rs` gets a case that boots without the `csp` Provider and checks that `/login` answers without a CSP header. `tests/area_route_matrix_prop.rs` and `tests/area_route_access.rs` get the `Kind::Report` arm. Both properties carry the tag **Feature: spatie-rust-libs-integration, Property N: &lt;property text&gt;**.
**Frontend tests** (`tests/js/`, vitest): one test renders `TopMenu` and `MobileNav` for `member`, `manager`, and `admin` and asserts the exact visible link set against `ROUTE_LINKS`, satisfying Requirement 12.14 as the example-level test the requirement itself specifies.

**What is intentionally not re-tested.** Library-internal behavior already covered by each crate's own test suite (response-cache key hashing, query-builder's bracket parsing, suspicious-login's geolocation caching, missing-page-redirector's loop detection, health's notification throttling, the image optimizer's per-tool argument construction, the URL signer's PHP-compatible query normalization, and `TemporaryDirectory::path_for`'s symlink and parent-component rejection) is exercised only through the LaraNAS-level integration tests above, not re-implemented as new property tests in this codebase.
