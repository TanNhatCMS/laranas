# Implementation Plan: spatie-rust-libs-integration

## Overview

Add eight Spatie Rust crates to LaraNAS (Rust, `laravel-rust` 0.2.0). Each crate gets one Feature_Module under `src/modules/`, is mounted behind one of four Role_Guards through the Area_Route_Map, and is covered by tests under `tests/`. Implementation language is Rust (frontend: TypeScript/React). Where the design's findings F1 to F28 override the requirements, the tasks follow the design. Every task ends in a state where `cargo build` passes.

## Tasks

- [x] 1. Dependencies and module skeleton
  - [x] 1.1 Add the eight crates to `Cargo.toml` and confirm the build
    - Pin: `spatie-laravel-responsecache 0.1.4`, `spatie-laravel-query-builder 0.1.2`, `spatie-laravel-suspicious-login 0.1.3` (feature `postgres`), `spatie-laravel-missing-page-redirector 0.1.2`, `spatie-laravel-health 0.1.6` (feature `database-postgres`, not `service-clients`), `spatie-image-optimizer 1.0.3`, `spatie-url-signer 1.0.1`, `spatie-temporary-directory 1.0.2`
    - Run `cargo build` and fix any compile-time API differences from the design (every API call the design marks "verify at compile time")
    - Add one sentence to `README.md` stating that no `laravel-rust` range conflict exists (Requirement 9.2)
    - _Requirements: 1.1, 2.1, 3.1, 4.1, 5.1, 6.1, 7.1, 8.1, 9.1, 9.2_

  - [x] 1.2 Create the `src/modules/` skeleton and test environment
    - Add `pub mod modules;` to `src/lib.rs`; create `src/modules/mod.rs` declaring the eight modules and a stub `mod.rs` in each (`response_cache`, `query_listing`, `suspicious_login`, `missing_pages`, `health`, `image_optimizer`, `url_signing`, `temp_dir`)
    - Create `src/routes/areas.rs` with the `Area`, `Kind`, `AreaRoute` types and an empty `AREA_ROUTES` table
    - Extend `src/testing.rs` with `RESPONSE_CACHE_DRIVER=memory`, a 40-character `URL_SIGNER_KEY`, `SUSPICIOUS_LOGIN_GEOLOCATION=null`, `SUSPICIOUS_LOGIN_BLOCK_ON_HIGH=true`, `HEALTH_DEBUG_MODE_EXPECTED=true`, `HEALTH_SECRET_TOKEN`
    - _Requirements: 10.1, 10.2, 9.5_

- [x] 2. Module `temp_dir`
  - [x] 2.1 Implement `temp_dir` config and service
    - `TempDirConfig` section with `TEMP_DIR_ROOT` (default `storage/app/tmp`)
    - `scratch()` and `scratch_in(root)`: generated name, `delete_when_destroyed(true)`, permission `0o700`, no `.force()`, no `name(..)`
    - Callers use `path_for` only; `InvalidChildPath` is returned, never retried with `PathBuf::join`
    - _Requirements: 8.1, 8.2, 8.3, 8.4, 8.5, 8.6, 8.8, 10.6_

  - [x] 2.2 Write property test for scratch directories
    - **Property 18: Scratch directories get distinct names and are removed when dropped**
    - File `tests/temp_dir_prop.rs`
    - **Validates: Requirements 8.7, 8.9, 8.11**

  - [x] 2.3 Write unit tests for `temp_dir`
    - File `tests/modules_temp_dir.rs`: directory gone after drop, a path with `..` is rejected by `path_for`, a second directory gets a different name
    - _Requirements: 8.11_

- [x] 3. Module `image_optimizer`
  - [x] 3.1 Implement optimizer config and service
    - `OptimizerSettings` section: `IMAGE_OPTIMIZER_ENABLED` (true), `IMAGE_OPTIMIZER_TIMEOUT_SECONDS` (10), `IMAGE_OPTIMIZER_BINARY_PATH` (F19)
    - `optimize_png(png, settings, scratch_root)`: own PNG chain (`pngquant` then `optipng`), `safe_output(true)`, `throws(false)`, `TracingLogger`, scratch via `temp_dir::scratch_in`, keep original on any failure or when output is not smaller, never fails
    - Zero-timeout fallback (F28): `IMAGE_OPTIMIZER_TIMEOUT_SECONDS=0` is a real `Duration::ZERO` budget, not "no limit". `optimize_png` starts no tool, logs one `tracing::warn!` and returns the input bytes unchanged. Any tool timeout also returns the input bytes
    - `tools_status(settings)` looks for binaries without spawning them
    - _Requirements: 6.3, 6.4, 6.6, 6.7, 6.9, 6.13, 6.14, 8.10, 10.7, F19, F28_

  - [x] 3.2 Wire the optimizer into `ThumbnailService::generate`
    - Read `OptimizerSettings` and the scratch root before `spawn_blocking`, move plain values into the closure (F20)
    - Apply `optimize_png` to the output of `make_thumbnail` only; keep `THUMBNAIL_MAX_DIM` and PNG content type; never touch the stored original
    - Edit only `src/services/thumbnails.rs`
    - _Requirements: 6.2, 6.4, 6.5, 6.8, 10.9, F20_

  - [x] 3.3 Write property test for optimizer outcome mapping
    - **Property 13: Thumbnail optimization never produces corrupt or larger-than-original output**
    - File `tests/image_optimizer_fallback_prop.rs`
    - **Validates: Requirements 6.6, 6.7, 6.9**

  - [x] 3.4 Write property test for dimension preservation
    - **Property 14: Optimized thumbnails preserve the decoded dimensions of the unoptimized thumbnail**
    - File `tests/image_optimizer_dimensions_prop.rs`
    - **Validates: Requirements 6.11**

  - [x] 3.5 Write unit tests for `image_optimizer`
    - File `tests/modules_image_optimizer.rs`: `IMAGE_OPTIMIZER_BINARY_PATH` pointing to an empty directory still yields a usable thumbnail; `IMAGE_OPTIMIZER_ENABLED=false` skips the optimizer; `IMAGE_OPTIMIZER_TIMEOUT_SECONDS=0` stores the unoptimized thumbnail and starts no tool
    - _Requirements: 6.9, 6.12, 6.13, 6.14_

  - [x] 3.6 Install optimizer binaries in the Dockerfile and document the rest
    - Add `optipng` and `pngquant` to the runtime image; list the other Optimizer_Binary packages in `README.md`
    - _Requirements: 6.10_

  - [x] 3.7 Write property test for timeout fallback
    - **Property 23: Timeouts always fall back to the unoptimized thumbnail**
    - File `tests/image_optimizer_timeout_prop.rs`: for any PNG bytes, a zero budget returns the input exactly and starts no tool; any simulated timeout outcome also returns the input exactly
    - **Validates: Requirements 6.13, 6.14**

- [x] 4. Module `url_signing`
  - [x] 4.1 Implement `UrlSigning`
    - `UrlSigningConfig` with `URL_SIGNER_KEY` (`required`, `SigningKey` newtype rejecting fewer than 32 characters, F22) and `APP_URL`
    - `UrlSigning::new/with_clock/sign/validate` over `Sha256UrlSigner` only; reject `#` (`Fragment`), foreign origin (`ForeignOrigin`), pass through `InvalidExpiration` (F21)
    - Register a container singleton. The production call site is the review link in `suspicious_login` (tasks 7.11 and 7.12, F25). No logging of key or signed query string above `debug`
    - _Requirements: 7.1, 7.2, 7.3, 7.4, 7.5, 7.6, 7.7, 7.11, F21, F22, F25_

  - [x] 4.2 Write property test for sign rejections
    - **Property 15: URL signing rejects past expirations, foreign origins, and fragments**
    - File `tests/url_signing_reject_prop.rs`
    - **Validates: Requirements 7.3, 7.4, 7.6**

  - [x] 4.3 Write property test for sign-then-validate
    - **Property 16: Signing then validating succeeds at signing time**
    - File `tests/url_signing_roundtrip_prop.rs`
    - **Validates: Requirements 7.13**

  - [x] 4.4 Write property test for expiry boundary and tampering
    - **Property 17: Signed URLs are valid through their exact expiry second and invalid after, and reject tampering**
    - File `tests/url_signing_expiry_prop.rs`, using the injectable clock
    - **Validates: Requirements 7.14**

  - [x] 4.5 Write unit tests for `url_signing`
    - File `tests/modules_url_signing.rs`: short key refused, `Md5UrlSigner` not used, concrete examples with the LaraNAS-configured service
    - _Requirements: 7.2, 7.5_

- [x] 5. Module `response_cache`
  - [x] 5.1 Implement `response_cache` config and service
    - `CACHEABLE_PATHS = ["/login"]`, `NEVER_CACHE_PREFIXES`, `is_cacheable`, `CachePublic` middleware delegating to `CacheResponse`
    - `configure`: store from `RESPONSE_CACHE_DRIVER` then `CACHE_STORE` then `database`, namespace `laranas-public`, `lifetime` from `RESPONSE_CACHE_LIFETIME_SECONDS` (default 3600, F1), max body 2 MiB
    - `clear()` logs with `tracing::error!` and returns the error
    - _Requirements: 1.1, 1.2, 1.3, 1.5, 1.6, 1.7, 1.8, F1, F2_

  - [x] 5.2 Attach `CachePublic` to `GET /login`
    - Route-level middleware inside the existing `RedirectIfAuthenticated` group in `src/routes/web.rs`, so authorization runs before the cache
    - _Requirements: 1.2, 1.4_

  - [x] 5.3 Write property test for the allowlist
    - **Property 1: Cacheable-path allowlist is exact**
    - File `tests/response_cache_allowlist_prop.rs`
    - **Validates: Requirements 1.3**

  - [x] 5.4 Write property test for zero lifetime
    - **Property 2: Zero lifetime disables the cache**
    - File `tests/response_cache_lifetime_prop.rs`
    - **Validates: Requirements 1.5, 1.6**

  - [x] 5.5 Write unit tests for `response_cache`
    - File `tests/modules_response_cache.rs`: two identical `/login` requests run the handler once and the second CSRF token matches the second session; two guests get the same markup and different tokens (F2); `clear()` error is logged and returned; `/api/v1/*`, `/view/*`, `/file-request/*` are never cached
    - _Requirements: 1.8, 1.10_

- [x] 6. Module `query_listing`
  - [x] 6.1 Implement `query_listing` service
    - `page_params` (clamp `per_page` to 1..=100, default 25, page at least 1, F5), `listing_request`, `into_response` mapping client faults to 400 and `Framework`/`Json` to 500 (F4)
    - `configure` forces the three `disable_invalid_*` flags to `false`; `provider()` returns `spatie_query_builder::service_provider()`
    - _Requirements: 2.1, 2.5, 2.9, 10.4, F4, F5_

  - [x] 6.2 Add serializers and Vietnamese messages
    - `share_link_json` (no `token_hash`) in `src/http/serialize.rs`; `messages::invalid_query(kind)`, the login-blocked and too-many-attempts messages in `src/services/messages.rs`
    - _Requirements: 2.5, 2.6, 2.10_

  - [x] 6.3 Implement listing handlers and per-area routes
    - `admin_users` (with `has_role("admin")` re-check), `manager_share_links`, `member_share_links` and their page handlers, each applying the scope before the request and declaring explicit filter, sort and include allowlists; `fields` allowlist empty (F3)
    - Export `routes::{member,manager,admin}::{api,pages}` (F26); manager endpoint is read-only; member endpoint rejects `filter[created_by]`
    - _Requirements: 2.2, 2.3, 2.4, 2.7, 2.8, 2.11, 2.12, 2.13, 2.14, 2.15, 2.16, 10.4, 11.6, F3, F26_

  - [x] 6.4 Write property test for page size clamping
    - **Property 6: Page size is always clamped into [1, 100] with default 25**
    - File `tests/query_listing_paging_prop.rs`
    - **Validates: Requirements 2.9**

  - [x] 6.5 Write property test for unknown parameters
    - **Property 4: Unknown listing parameters are always rejected, never partially applied**
    - File `tests/query_listing_reject_prop.rs`
    - **Validates: Requirements 2.5**

  - [x] 6.6 Write property test for scope containment
    - **Property 3: A listing's scope is never widened by a filter**
    - File `tests/query_listing_scope_prop.rs`, in one transaction per the testing skill
    - **Validates: Requirements 2.3, 2.17**

  - [x] 6.7 Write property test for sensitive columns
    - **Property 5: Sensitive columns never appear in a listing or login-history response**
    - File `tests/query_listing_sensitive_prop.rs`
    - **Validates: Requirements 2.6, 13.4**

  - [x] 6.8 Write unit tests for `query_listing`
    - File `tests/modules_query_listing.rs`: `sort=-created_at` order, case-insensitive `filter[name]`, non-admin 403 on users, Member 403 on manager share links, member endpoint never returns another user's link
    - _Requirements: 2.7, 2.8, 2.12, 2.13, 2.14_

- [x] 7. Module `suspicious_login`
  - [x] 7.1 Create the suspicious-login migration
    - New forward-only file `database/migrations/2026_12_11_000100_create_suspicious_login_attempts_table.rs`: call `spatie_suspicious_login::migrate(tx)`, then add `ip_address` and `risk_score` columns and an index (F11)
    - _Requirements: 3.2, 9.6, F11_

  - [x] 7.2 Implement `suspicious_login` service and config
    - `LoginAttemptRow` model implementing `AttemptModel`, `Monitor` type alias, `LoginUser for User` (email only when the username looks like an email, F8), `LoginBlocked` error, `bounded_identifier`, `device_cookie()`, `schedule()` registering `suspicious-login:prune` daily with the library default retention
    - `LoginEventCollector`: request-scoped store keyed by attempt id with `add(attempt_id, event)` and `flush(attempt_id)` (F27). `flush` writes **one** `ActivityLogService::record_subject` entry (action `suspicious_login`, properties `{attempt_id, detected: {risk_score, risk_level, reasons} | null, blocked: bool}`, no IP, no fingerprint). Both events raised: one combined entry. One event: only that part. None: nothing written. Different attempt ids never merge
    - `authenticate`: bound the identifier, rate limit check/hit/clear (F10), `monitor.attempt(..)`, then `collector.flush(attempt_id)` on success and on `LoginBlocked`; map errors to `LoginFailure`. Verify at compile time that the library dispatches both events synchronously inside `attempt`; otherwise move the flush into a final listener ordered after both (F27)
    - `provider()` via `service_provider_with`; `configure`: geolocation `disabled()` when env unset (F9), `SUSPICIOUS_LOGIN_BLOCK_ON_HIGH` (F7), `blocked_response` returning `LoginBlocked` (F6)
    - _Requirements: 3.1, 3.3, 3.4, 3.5, 3.9, 3.11, 3.12, 3.13, 3.14, 3.15, 3.16, 10.6, F6, F7, F8, F9, F10, F11, F27_

  - [x] 7.3 Implement listeners for detected and blocked logins
    - `#[listener]` for `SuspiciousLoginDetected` and `SuspiciousLoginBlocked` in `events.rs`. Each only calls `LoginEventCollector::add(attempt_id, event)`; neither writes to the activity log itself (F27)
    - _Requirements: 3.13, 3.14, F27_

  - [x] 7.4 Switch the login handler to the monitor
    - Edit `src/http/handlers/auth.rs`: call `suspicious_login::authenticate`; remove the direct `auth.login`; map `Invalid` to the unchanged 401 Envelope, `Blocked` to a 403 Envelope with no tokens, `Throttled` to 429; leave token issuing, refresh and register untouched
    - _Requirements: 3.5, 3.6, 3.7, 3.8, 3.10, 3.16, 3.18, 10.9, F6, F10_

  - [x] 7.5 Implement login-history handlers and routes
    - `member_history`, `manager_attempts`, `admin_attempts` (+ page handlers) using `LoginAttemptRow`, `login_attempt_json` (fields `id, user_id, ip_address, score, blocked, created_at`; never `data`)
    - Member endpoint removes any `filter[user_id]` and scopes to the caller; admin filters `user_id`, `blocked`, `score`; manager and admin reads write an activity entry with route and filters only
    - Export `routes::{member,manager,admin}`
    - _Requirements: 13.1, 13.2, 13.3, 13.4, 13.5, 13.6, 13.9, 2.9, F11, F26_

  - [x] 7.6 Write property test for identifiers and password exclusion
    - **Property 7: Bounded login identifiers never carry a password, and invalid identifiers are rejected before reaching the monitor**
    - File `tests/suspicious_login_identifier_prop.rs`
    - **Validates: Requirements 3.9**

  - [x] 7.7 Write property test for token-pair shape
    - **Property 8: Every successful login response keeps the token-pair envelope shape**
    - File `tests/suspicious_login_envelope_prop.rs`
    - **Validates: Requirements 3.18**

  - [x] 7.8 Write property test for member history scoping
    - **Property 21: The member login-history endpoint ignores any supplied `filter[user_id]`**
    - File `tests/suspicious_login_scope_prop.rs`
    - **Validates: Requirements 13.5**

  - [x] 7.9 Write property test for audit entries
    - **Property 22: Login-attempt audit entries never contain row data or IP addresses**
    - File `tests/suspicious_login_audit_prop.rs`
    - **Validates: Requirements 13.9**

  - [x] 7.10 Write unit tests for `suspicious_login`
    - File `tests/modules_suspicious_login.rs`: first login familiar, new device scores higher, blocked login leaves no session and no tokens, rejected credentials keep the old 401, rate limit returns 429, geolocation `null` sends nothing, `suspicious-login:prune` scheduled, Member sees only own rows, Manager gets 403 on admin attempts, Admin `filter[blocked]=true` returns only blocked rows
    - A login that raises both events leaves exactly one `suspicious_login` activity entry carrying detection and blocking data (Requirements 3.13, 3.14)
    - The warning mail of a medium or high login contains a review link signed by `UrlSigning`, and `GET /security/logins?attempt=..` sets `highlight_attempt` only for a valid, unexpired link; an expired or tampered link renders the page with no highlight and no error (Requirements 7.9, 7.10)
    - _Requirements: 3.13, 3.14, 3.17, 7.10, 13.10_

  - [x] 7.11 Sign the review link in the warning mail
    - Add `SUSPICIOUS_LOGIN_REVIEW_LINK_SECONDS` (default 86400) to the module config
    - `suspicious_login/mail.rs`: `ReviewMail` as the third type parameter of `Monitor`, and `review_link(signing, attempt_id, lifetime_seconds)` that signs `{APP_URL}/security/logins?attempt={attempt_id}` with `UrlSigning`. On a signing error the mail is still queued without the link and the error is logged at `warn` without the URL
    - Verify at compile time that `SuspiciousLogin`'s mailer parameter accepts a custom body; fallback in design F25 (listener queues a LaraNAS mailable and the library mail is disabled in `Policy`)
    - Update the `Monitor` alias in `service.rs` and the `service_provider_with` call in `provider()`
    - _Requirements: 3.10, 7.9, 7.10, 7.11, F25_

  - [x] 7.12 Validate the review link in `member_history_page`
    - In `handlers.rs`, build the full URL from `APP_URL` plus the request path and query (never from the `Host` header), read the optional `attempt` value, and pass `highlight_attempt` to `member/LoginHistory` only when `UrlSigning::validate` accepts the URL. A missing, expired or tampered signature renders the page normally with no highlight
    - _Requirements: 7.9, 7.10, 12.3, F25_

  - [x] 7.13 Write property test for one combined activity entry
    - **Property 24: One combined activity entry per login event**
    - File `tests/suspicious_login_collector_prop.rs`: generate attempt ids and non-empty subsets of the two events, flush the `LoginEventCollector`, assert exactly one entry per attempt id with the right parts, nothing when no event was raised, and no merging across attempt ids
    - **Validates: Requirements 3.13, 3.14**

  - [x] 7.14 Write property test for the signed review link
    - **Property 27: The signed review link is valid for the attempt and lifetime it was issued for**
    - File `tests/suspicious_login_review_link_prop.rs`, using `UrlSigning::with_clock`: valid through the expiry second with `highlight_attempt` equal to the attempt id, invalid one second after, invalid when the attempt id, signature or host changes, and a rejected link never fails the request or produces a highlight
    - **Validates: Requirements 7.9, 7.10, 7.13, 7.14**

- [x] 8. Module `missing_pages`
  - [x] 8.1 Implement `missing_pages` config, service, events and routes
    - `LEGACY_REDIRECTS` (ships empty, F13), `rules()`, `LaranasRedirector` (empty rules for `/api/` paths), `provider()`, `configure` (default status codes `404,302` when env unset, F12), `install()` appending `RedirectsMissingPages` with `APP_URL` and `MISSING_PAGE_REDIRECTOR_EXTERNAL_ORIGINS`; on invalid `APP_URL` or origin log an error and install nothing
    - `RouteWasHit` listener logging missing URL and target; `GET /api/v1/admin/redirect-rules` handler (read-only) and `routes::admin::api`
    - _Requirements: 4.1, 4.2, 4.3, 4.7, 4.8, 4.9, 4.10, 4.11, 13.8, 9.12, F12, F13_

  - [x] 8.2 Write property test for method and `/api/` exclusion
    - **Property 9: Redirect rules only ever fire for GET/HEAD and never for `/api/`**
    - File `tests/missing_pages_redirect_prop.rs`
    - **Validates: Requirements 4.6, 4.7**

  - [x] 8.3 Write property test for the external-origin allowlist
    - **Property 10: External redirect targets require the allowlist**
    - File `tests/missing_pages_origin_prop.rs`
    - **Validates: Requirements 4.8, 4.9**

  - [x] 8.4 Write unit tests for `missing_pages`
    - File `tests/modules_missing_pages.rs` with `laravel::event::fake()`: rule matching, `/api/` exclusion, method restriction, external allowlist, disabled flag, invalid `APP_URL` installs nothing and the app still serves
    - _Requirements: 4.13_

- [x] 9. Module `health`
  - [x] 9.1 Create the `health_history` migration
    - New forward-only file `database/migrations/2026_12_11_000200_create_health_history_table.rs` mirroring the library table (`id`, indexed `finished_at`, `snapshot`), guarded by `has_table`
    - _Requirements: 5.6, 9.6_

  - [x] 9.2 Implement `health` config and service
    - `provider()` with `.without_migrations()`; `HealthSettings` (`HEALTH_SECRET_TOKEN`, `HEALTH_DEBUG_MODE_EXPECTED`)
    - `build_health()`: used disk space (warn 70, fail 90), database, cache, queue, debug mode (F17), Redis only when `REDIS_URL` is non-blank via own `RedisDiagnostics` (F16), `StorageDisksCheck` failing on enabled disks with `health_status = offline` and listing names only
    - Pure `should_notify(any_failed, last_sent_at, now, throttle_minutes) -> bool`: true only when at least one check is `failed` or `crashed` and no throttle window is active (`now < last_sent_at + throttle`); a throttle of `0` means no window; a passing or warning-only run is never true. The module does not reimplement the library throttle; the function is the specification the tests compare against
    - `latest_snapshot()` and `schedule()` calling `register_schedule`
    - Notification channels use the library env variables (`HEALTH_TO_ADDRESS`, `HEALTH_SLACK_WEBHOOK_URL`, `HEALTH_NOTIFICATION_THROTTLE_MINUTES`, default 60)
    - _Requirements: 5.1, 5.2, 5.3, 5.4, 5.5, 5.12, 5.13, 5.14, 5.17, F16, F17_

  - [x] 9.3 Implement `health` handlers and routes
    - Own `simple` (no token, `?fresh` ignored, 200 or 503, body without detail) and `json` (403 when token blank or header wrong, constant-time compare through the library, `?fresh` only after the token check) (F14, F18)
    - `admin_page` renders Inertia `admin/Health` with the latest snapshot and `image_optimizer::tools_status`, redirects non-admins to `/` (F15)
    - Export `routes::public` and `routes::admin::pages`
    - _Requirements: 5.7, 5.8, 5.9, 5.10, 5.11, 11.9, 11.10, 13.7, F14, F15, F18, F23_

  - [x] 9.4 Write property test for the disk check
    - **Property 12: The storage-disk health check fails exactly when an enabled disk is offline**
    - File `tests/health_disks_prop.rs`
    - **Validates: Requirements 5.13**

  - [x] 9.5 Write property test for the secret token
    - **Property 11: `GET /health/json` requires an exact, nonblank secret token**
    - File `tests/health_secret_token_prop.rs`
    - **Validates: Requirements 5.8, 5.9, 5.10, 11.9**

  - [x] 9.6 Write unit tests for `health`
    - File `tests/modules_health.rs`: `/health` 200 with a healthy snapshot and 503 before the first run or when unhealthy, `/health/json` rejects missing or wrong token with no detail, `/up` unchanged, custom disk check with `StorageDisk::factory().offline()`
    - With a test clock (`Context.clock`): a failing check sends one notification, a second failing run inside the throttle window sends none, a run after the window sends one again, and the library outcome equals `should_notify` in each case
    - _Requirements: 5.12, 5.14, 5.16, 5.17_

  - [x] 9.7 Write property test for notification throttling
    - **Property 25: Failure notifications are sent only for a failure outside a throttle window**
    - File `tests/health_notify_prop.rs`: generate run sequences with arbitrary statuses, run times and throttle minutes (including `0`), and assert `should_notify` is true iff a check failed and no window is active
    - **Validates: Requirements 5.14, 5.17**

- [x] 10. Checkpoint - Ensure all module tests pass
  - Ensure all tests pass, ask the user if questions arise.

- [x] 11. Area_Route_Map and application wiring
  - [x] 11.1 Fill `src/routes/areas.rs` and mount the routes
    - `AREA_ROUTES` table with the 17 rows of the design; `mount_api_member`, `mount_api_manager` (prefix `/manager`, `require_manager_or_admin`), `mount_api_admin`, `mount_pages` (page routes use `Authenticate` plus the handler role check, F23)
    - Call them from `src/routes/api.rs` (inside the existing `JwtAuth` group and the existing admin group) and `src/routes/web.rs`; mount `GET /health` and `GET /health/json` without a guard
    - _Requirements: 11.1, 11.2, 11.3, 11.4, 11.5, 11.7, 10.8, 2.11, F23, F26_

  - [x] 11.2 Wire providers, config, middleware and schedules
    - `src/app.rs`: five `providers.add(modules::*::provider())` lines, `modules::*::configure(config, env)` calls, the `UrlSigning` singleton registration, `modules::missing_pages::install` as global middleware, `DeviceCookie` appended to the `web` group after `EncryptCookies`; `app.rs` names a module only through its exported functions (Requirement 10.5)
    - `src/console/mod.rs`: `modules::health::schedule` and `modules::suspicious_login::schedule` in the existing schedule function
    - Run `cargo build`, `cargo clippy --all-targets`, `cargo fmt`
    - _Requirements: 9.3, 9.4, 10.5, 10.12, 3.3, 3.15, 5.5_

  - [x] 11.3 Write property test for the access matrix
    - **Property 19: Every Area_Route response status matches the access matrix for every Role_Tier**
    - File `tests/area_route_matrix_prop.rs`, driven by `AREA_ROUTES`, users from `User::factory().admin()/.manager()/.member()` and a Guest request
    - **Validates: Requirements 11.4, 11.5, 11.13**

  - [x] 11.4 Write property test for handler role check
    - **Property 20: An Admin_Area handler's own role check agrees with the route guard**
    - File `tests/area_handler_role_prop.rs`
    - **Validates: Requirements 11.6**

  - [x] 11.5 Write unit tests for area access
    - File `tests/area_route_access.rs`: Member Bearer access token gets 403 on an Admin API route, the same user's refresh token gets 401, page routes redirect (`/login` for Guest, `/` for lacking role), a user with both `admin` and `manager` is Admin, a role change applies on the next request
    - _Requirements: 9.14, 11.11, 11.12, 11.14_

  - [x] 11.6 Add the single-writer gate test
    - Add the pure helper `find_writer_violations(source: &str) -> Vec<WriterViolation>` under `tests/support/` (variants `PermissionTableWrite`, `ActivityLogWrite`; read-only SQL is never reported)
    - File `tests/modules_single_writer.rs`: scan `src/modules/**` and the files edited by this feature, fail on any violation, and report the two rules separately. The only exceptions are the fixtures listed in `AGENTS.md`. The existing `tests/permissions_p55_single_writer.rs` stays unchanged
    - _Requirements: 9.7, 9.15, 10.11_

  - [x] 11.7 Add the provider-removal smoke test
    - File `tests/modules_provider_removal.rs`: boot a test application without one Provider (for example `missing_pages`) and check that the module's pure functions still run and its routes answer without a panic, so the module code stays compiled but inactive
    - _Requirements: 10.12, 10.11_

  - [x] 11.8 Write property test for the writer scan
    - **Property 26: Permission-table writes and activity-log writes are detected independently**
    - File `tests/modules_single_writer_prop.rs`: generate source text from fragments (permission-table writes, `activity_log` writes, read-only statements) and assert `PermissionTableWrite` is reported iff a permission-table write is present, `ActivityLogWrite` iff an `activity_log` write is present, and neither changes the other
    - **Validates: Requirements 9.7, 9.15**

- [x] 12. Frontend pages and menus
  - [x] 12.1 Create the seven Inertia area pages
    - `resources/js/pages/member/{ShareLinks,LoginHistory}.tsx`, `manager/{ShareLinks,LoginAttempts}.tsx`, `admin/{Users,LoginAttempts,Health}.tsx`
    - `member/LoginHistory` accepts the optional `highlight_attempt` prop and marks that row
    - Use `lib/api.ts` for `GET` calls, Vietnamese text, show the Envelope `message` on failure; confirm the Inertia resolver finds nested names, otherwise add a glob resolver in `resources/js/app.tsx`
    - _Requirements: 12.1, 12.2, 12.3, 12.4, 12.5, 12.6, 12.13, 12.15_

  - [x] 12.2 Add the seven links to `ROUTE_LINKS`
    - Entries with `minRole` `member`, `manager`, `admin`; `TopMenu` and `MobileNav` already filter with `canSee(role, minRole)` from the shared `auth.role` prop (F24)
    - _Requirements: 12.7, 12.8, 12.9, 12.10, 12.11, F24_

  - [x] 12.3 Write frontend tests for menu links
    - File under `tests/js/`: render `TopMenu` and `MobileNav` for `member`, `manager`, `admin` and assert the exact link sets
    - _Requirements: 12.14_

- [x] 13. Documentation and configuration files
  - [x] 13.1 Document environment variables and ignore scratch files
    - `.env.example`: every new variable from the design's table with placeholder and purpose (`URL_SIGNER_KEY` with an `openssl rand -hex 32` note, `SUSPICIOUS_LOGIN_GEOLOCATION=null`, `SUSPICIOUS_LOGIN_REVIEW_LINK_SECONDS`, `SUSPICIOUS_LOGIN_BLOCK_ON_HIGH`, `HEALTH_*`, `RESPONSE_CACHE_LIFETIME_SECONDS`, `MISSING_PAGE_REDIRECTOR_*`, `IMAGE_OPTIMIZER_*`, `TEMP_DIR_ROOT`, `LOGIN_MAX_FAILED_ATTEMPTS_PER_MINUTE`); add `storage/app/tmp` to `.gitignore`
    - _Requirements: 1.9, 3.12, 4.14, 5.15, 7.11, 7.12, 9.8, 9.9_

  - [x] 13.2 Update `AGENTS.md` and `README.md`
    - One line per crate (module, wiring point, routes or jobs, Role_Tier and area), the `src/modules/` convention, the four areas with their Role_Guards and Area_Page location, the `responsecache:clear` deploy note, and the `storage/app/tmp` leftover note
    - _Requirements: 9.10, 9.13_

- [x] 14. Final checkpoint - Ensure all tests pass
  - Run `cargo test`, `cargo clippy --all-targets` (0 warnings), `cargo fmt --check`, `bun run types:check`, `bun run test`. Ensure all tests pass, ask the user if questions arise.

- [x] 15. Module `csp`
  - [x] 15.1 Add `spatie-laravel-csp` to `Cargo.toml` and create the module skeleton
    - `spatie-laravel-csp = "0.1.1"` next to the other Spatie crates, same pin style; confirm `Cargo.lock` keeps a single `laravel-rust 0.2.0` and a single `spatie-laravel-package-tools`
    - `src/modules/csp/{mod,config,service,handlers}.rs` with empty bodies, `pub mod csp;` in `src/modules/mod.rs`
    - Run `cargo build`
    - _Requirements: 14.1, 14.2, 14.3, 9.1, 10.2, 10.10_
  - [x] 15.2 Implement `csp` config and service
    - `config.rs`: `LaranasCspConfig` (`CSP_REPORT_ONLY` default `false`, `CSP_REPORT_RATE_LIMIT_PER_MINUTE` default 30)
    - `mod.rs`/`service.rs`: `provider()` (`spatie_csp::service_provider()`), `configure(config, env)` (enforce `Basic` by default; with `CSP_REPORT_ONLY=true` clear `policy.presets` and put `Basic` in `report_only.presets`; add `EXTRA_SOURCES` for `https://fonts.bunny.net` and `blob:`/`data:` images; default `report_uri`/`report_to`/`report_only_uri`/`report_only_to`/`reporting_endpoints` to `{APP_URL}/csp-report` unless the `CSP_REPORT_*` variable is set; bad `APP_URL` logs `tracing::error!` and leaves reporting empty), `install(middleware, config)` (global `AddCspHeaders::new()` appended first), `nonce_active()`
    - Missing provider: `Config::get` instead of `section`, pass-through middleware, `warn_missing_provider("csp")` once
    - Verify at compile time that `AddCspHeaders` registers its nonce for `view::csp_nonce()`; if not, add the nonce-producing middleware before it (F30)
    - Run `cargo build`
    - _Requirements: 14.3, 14.4, 14.5, 14.6, 14.7, 14.8, 14.9, 14.10, 14.11, 14.12, 14.18, 14.19, 14.29, 14.30, 14.32, 10.6, F29, F30, F31, F32, F34_
  - [x] 15.3 Wire `csp` into the application
    - `src/app.rs`: `providers.add(modules::csp::provider())`, `modules::csp::configure(config, env)`, `modules::csp::install(middleware, config)` as the first global middleware (outside `missing_pages` and the `web` group); no other reference to the module
    - `src/testing.rs`: add `("CSP_ENABLED", "false")` so the existing suite is unchanged
    - Run `cargo build`, `cargo test` (existing tests unchanged)
    - _Requirements: 14.4, 14.5, 14.6, 14.34, 9.4, 9.11, 10.5_
  - [x] 15.4 Bypass the response cache while a CSP nonce is active
    - `src/modules/response_cache/service.rs`: in `CachePublic::handle`, after the `X-Inertia` and signed-in checks, call `next.run(request)` directly when `crate::modules::csp::nonce_active()` is true; `CACHEABLE_PATHS` stays `["/login"]`; update the doc comment of `CachePublic` with the F29 rule
    - Run `cargo build`
    - _Requirements: 14.14, 14.15, 1.2, 1.10, F29_
  - [x] 15.5 Implement the `POST /csp-report` receiver
    - `src/modules/csp/handlers.rs`: `report` with per-IP `rate_limit` (429), content types `application/csp-report` and `application/reports+json` only (415), 16 KiB limit on `Content-Length` and on bytes read (413), invalid JSON returns 204 without logging body content, one `tracing::warn!` summary of `blocked_uri`, `violated_directive`, `effective_directive`, `document_uri` (control characters removed, 200 characters max, at most 10 reports per body), 204 with an empty body, no database access
    - `src/modules/csp/mod.rs`: `routes::public(route)` registering `POST /csp-report` with `.without_middleware::<BearerSkipsForgery>()`
    - Run `cargo build`
    - _Requirements: 14.20, 14.21, 14.22, 14.23, 14.24, 14.25, 14.26, 14.27, 14.28, F33_
  - [x] 15.6 Mount the receiver and add it to the Area_Route_Map
    - `src/routes/areas.rs`: add `Kind::Report`, the row `POST /csp-report` (`Kind::Report`, `Area::Public`, module `csp`), and call `csp::routes::public` from `mount_public`; update the row-count doc comment
    - Run `cargo build`
    - _Requirements: 14.20, 14.31, 11.2, 10.8, F35_
  - [x] 15.7 Update the access-matrix tests for `Kind::Report`
    - `tests/area_route_matrix_prop.rs` and `tests/area_route_access.rs`: one new match arm for `Kind::Report` that posts a valid `application/csp-report` body and expects 204 for Guest, Member, Manager and Admin; other arms unchanged
    - Run `cargo build --tests`
    - _Requirements: 14.31, 11.13, 9.14_
  - [x] 15.8 Add the `csp` provider-removal smoke case
    - `tests/modules_provider_removal.rs`: boot without the `csp` Provider (module hooks still wired) and check that `/login` answers, carries no CSP header, and that `POST /csp-report` still returns 204
    - Run `cargo build --tests`
    - _Requirements: 14.32, 10.12, 10.11_
  - [x]* 15.9 Write property test for nonce agreement and uniqueness
    - **Property 28: A CSP-protected response's header nonce equals every nonce in its body, and no two responses share a nonce**
    - File `tests/csp_nonce_prop.rs`, `CSP_ENABLED=true`, generated sequences of `/login` (Guest) and `/` (Member) requests; also asserts the `/login` handler runs on every request (no cache hit)
    - **Validates: Requirements 14.14, 14.16, 14.17**
  - [x]* 15.10 Write property test for the report receiver
    - **Property 29: The report receiver never echoes input and enforces its size limit**
    - File `tests/csp_report_prop.rs`: generated bodies and content types, rate limit raised; assert empty response bodies, 413 above 16 KiB, 415 for other types, 204 otherwise, and bounded sanitized log summaries (captured `tracing` output)
    - **Validates: Requirements 14.21, 14.22, 14.23, 14.25, 14.26, 14.27**
  - [x]* 15.11 Write unit tests for `csp`
    - File `tests/modules_csp.rs`: header present on `GET /login` and on `GET /` for a Member; absent with `CSP_ENABLED=false`; `Content-Security-Policy-Report-Only` and no enforcing header with `CSP_REPORT_ONLY=true`; a response with its own CSP header keeps it; `/api/v1/*` JSON responses carry the header; the Inertia page renders Vite tags with the nonce and the `data-page` block; no header while `public/hot` exists; token-less `POST /csp-report` returns 204; the request over `CSP_REPORT_RATE_LIMIT_PER_MINUTE` returns 429; reporting URL defaults to `{APP_URL}/csp-report` and follows `CSP_REPORT_URI`
    - _Requirements: 14.8, 14.10, 14.11, 14.13, 14.18, 14.19, 14.24, 14.29, 14.35_
  - [x] 15.12 Document the `csp` module
    - `.env.example`: `CSP_ENABLED`, `CSP_NONCE_ENABLED`, `CSP_ENABLED_WHILE_HOT_RELOADING`, `CSP_REPORT_ONLY`, `CSP_REPORT_URI`, `CSP_REPORT_TO`, `CSP_REPORT_ONLY_URI`, `CSP_REPORT_ONLY_TO`, `CSP_REPORT_RATE_LIMIT_PER_MINUTE` with placeholder and purpose
    - `AGENTS.md`: `csp` line in "Spatie Rust crates" (wiring, global middleware, `POST /csp-report` Public, cache bypass while the nonce is active, `src/testing.rs` default `CSP_ENABLED=false`), `/csp-report` in the Public area line, and update the `response_cache` line
    - `README.md`: ninth crate, no `laravel-rust` range conflict, report-only rollout advice, nonce caching rule, proxy body cap for `/csp-report`
    - Run `cargo build`
    - _Requirements: 14.2, 14.33, 9.8, 9.10, 9.13_

- [x] 16. Final checkpoint (CSP) - Ensure all tests pass
  - Run `cargo build`, `cargo test`, `cargo clippy --all-targets` (0 warnings), `cargo fmt --check`, `bun run types:check`, `bun run test`. Ensure all tests pass, ask the user if questions arise.
## Notes

- Tasks marked with `*` are optional and can be skipped for faster MVP. The gate test (11.6) and the smoke test (11.7) are not optional, because they enforce Requirements 9.7, 9.15 and 10.12.
- Findings F1 to F28 in `design.md` override the literal requirements; items the design marks **Confirm** (F3, F8, F10, F12, F25) are implemented as the design states and should be confirmed by the owner.
- Requirement numbers follow the updated `requirements.md`: Requirement 3 criteria 15 to 18 (prune, rate limiting, tests, token-pair shape) and Requirement 7 criteria 11 to 14 (logging, env documentation, round trip, expiry).
- Property tests use `proptest` and the `CASES` pattern of `tests/auth_role_field_prop.rs`; HTTP-level tests follow `.agents/skills/testing-laravel-rust-apps/SKILL.md`.
- Never edit existing migrations or existing test expectations (other than login-handler tests changed by task 7.4).
- Tasks 15 and 16 add the ninth crate (`spatie-laravel-csp`, Requirement 14, findings F29 to F35, Properties 28 and 29). Task 14 keeps its meaning for tasks 1 to 13. Tasks 15.7 and 15.8 are not optional: the new `Kind::Report` variant does not compile in the matrix tests without 15.7, and 15.8 enforces Requirements 10.12 and 14.32. Task 15.4 deliberately changes the response-cache behaviour described in Requirement 1 only while the nonce is active (F29); the existing `tests/modules_response_cache.rs` expectations stay unchanged because `src/testing.rs` disables CSP.

## Task Dependency Graph

```json
{
  "waves": [
    { "id": 0, "tasks": ["1.1"] },
    { "id": 1, "tasks": ["1.2"] },
    { "id": 2, "tasks": ["2.1", "4.1", "5.1", "6.1", "6.2", "7.1", "8.1", "9.1"] },
    { "id": 3, "tasks": ["2.2", "2.3", "3.1", "3.6", "4.2", "4.3", "4.4", "4.5", "5.2", "5.3", "5.4", "5.5", "6.3", "7.2", "8.2", "8.3", "8.4", "9.2"] },
    { "id": 4, "tasks": ["3.2", "3.3", "3.4", "3.5", "3.7", "6.4", "6.5", "6.6", "6.7", "6.8", "7.3", "7.6", "9.3", "9.4", "9.7"] },
    { "id": 5, "tasks": ["7.4", "7.5", "7.11", "7.13", "9.5", "9.6"] },
    { "id": 6, "tasks": ["7.7", "7.8", "7.9", "7.12"] },
    { "id": 7, "tasks": ["7.10", "7.14"] },
    { "id": 8, "tasks": ["10"] },
    { "id": 9, "tasks": ["11.1", "12.1"] },
    { "id": 10, "tasks": ["11.2", "12.2"] },
    { "id": 11, "tasks": ["11.3", "11.4", "11.5", "11.6", "11.7", "12.3", "13.1", "13.2"] },
    { "id": 12, "tasks": ["11.8"] },
    { "id": 13, "tasks": ["14"] },
    { "id": 14, "tasks": ["15.1"] },
    { "id": 15, "tasks": ["15.2"] },
    { "id": 16, "tasks": ["15.3", "15.4", "15.5"] },
    { "id": 17, "tasks": ["15.6", "15.12"] },
    { "id": 18, "tasks": ["15.7", "15.8", "15.9", "15.10", "15.11"] },
    { "id": 19, "tasks": ["16"] }
  ]
}
```
