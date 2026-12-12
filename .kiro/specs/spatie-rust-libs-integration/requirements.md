# Requirements Document

## Introduction

LaraNAS is a file manager built on `laravel-rust` 0.2 (Postgres, session plus JWT dual authentication, Inertia and React frontend). It already uses three Spatie Rust crates: `spatie-laravel-permission`, `spatie-laravel-medialibrary` and `spatie-laravel-activitylog`. This feature adds eight more Spatie Rust crates, each with a defined role in the application.

| Crate (Cargo name) | Import path | Version in docs | Role in LaraNAS |
|---|---|---|---|
| `spatie-laravel-responsecache` | `spatie_responsecache` | not stated | Cache selected public GET responses |
| `spatie-laravel-query-builder` | `spatie_query_builder` | 0.1.0 | Filter, sort and include on new list endpoints |
| `spatie-laravel-suspicious-login` | `spatie_suspicious_login` | 0.1.2 | Score and react to logins |
| `spatie-laravel-missing-page-redirector` | `spatie_missing_page_redirector` | not stated | Redirect legacy URLs that return 404 |
| `spatie-laravel-health` | `spatie_health` | 0.1.4 | Application health checks and endpoints |
| `spatie-image-optimizer` | `spatie_image_optimizer` | 1.0.3 | Shrink generated thumbnails |
| `spatie-url-signer` | `spatie_url_signer` | not stated | Sign and validate expiring URLs |
| `spatie-temporary-directory` | `spatie_temporary_directory` | not stated | Scratch directories for external tools |
| `spatie-laravel-csp` | `spatie_csp` | 0.1.1 (Requirement 14) | Content-Security-Policy headers with per-request nonces |

The design phase must confirm the exact Cargo package names and latest versions on crates.io, because the documentation pages for five of the crates do not state them.

Requirement 14 adds a ninth crate, `spatie-laravel-csp` (documentation: https://spatie.be/docs/laravel-csp-rust/v1). Requirements 1 to 13 keep their text and their numbering, and where the word `eight` appears in them it refers to the first eight crates.

Sources: the eight documentation sites under `https://spatie.be/docs/`, and the LaraNAS code (`Cargo.toml`, `AGENTS.md`, `src/app.rs`, `src/routes/web.rs`, `src/console/mod.rs`, `src/services/thumbnails.rs`, `src/services/disk_health.rs`, `src/services/storage.rs`).

Assumptions made because the request does not specify them:

- Every library is integrated where it has a natural use in LaraNAS. No library is added only as an unused dependency.
- Existing API contracts (`{success, message?, data?}` envelope, 400 for validation failures, Vietnamese messages, the `/view/{base64}` signed route, the `/up` route) stay unchanged unless a requirement below says otherwise.
- Query Builder is applied to new additive `GET` endpoints, not to the existing `POST` endpoints.
- Response Cache is applied only to routes that are identical for every visitor. It is never applied to `/api/v1/*` or to authenticated Inertia pages.
- The three roles already exist in LaraNAS. `admin` and `manager` are global Spatie roles (guard `api`, created by `seed_base` in `src/console/seed_common.rs`). `member` is not a stored role: `RolePolicy::role_of` (`src/services/role_policy.rs`) returns `GlobalRole::Member` for any authenticated user who holds neither `admin` nor `manager`. This feature therefore defines no new stored roles. Folder roles (`Folder.{id}.admin|editor|viewer`) are a separate concept and are not changed.
- The four interface areas map to the existing code as follows. Public: `/login`, `/file-request/{token}`, `/view/{path}`. Member: `/`, `/starred`, `/recent`, `/shared-with-me` behind `Authenticate`. Admin: `/user-manager`, `/admin/disks`, `/register` and the `/api/v1/admin` group behind `require_admin`. Manager: no routes exist yet. `require_manager_or_admin` exists in `src/http/middleware/` but no route uses it, so this feature gives the Manager_Area its first routes.
- Existing handlers, routes and pages stay where they are. Only the code added by this feature is organised into Feature_Modules under `src/modules/`, and no existing file is moved.
- A Manager sees library-related screens in read-only form. An Admin sees everything a Manager sees plus the management screens.
- The Inertia pages of this feature are placed in `resources/js/pages/{public,member,manager,admin}/`. Existing flat pages are not moved.

## Glossary

- **LaraNAS**: The Rust application in `e:\workspace\projects\laranas`.
- **Application**: The `laravel-rust` application built by `app::configure()` in `src/app.rs`.
- **Provider**: A package-tools service provider registered through `.with_providers(...)`.
- **Envelope**: The `{success, message?, data?}` JSON response format produced by `src/http/respond.rs`.
- **Dual_Auth_Guard**: The `JwtAuth` guard in `src/http/guards.rs` that accepts a Bearer access token or a session.
- **Login_Handler**: The `login` function in `src/http/handlers/auth.rs`.
- **Response_Cache**: The `ResponseCache` handle and middleware from `spatie_responsecache`.
- **Cacheable_Route**: A `GET` route whose output is the same for every visitor and that is on the explicit allowlist in Requirement 1.
- **Query_Builder**: `QueryBuilder` and `QueryBuilderRequest` from `spatie_query_builder`.
- **Listing_Endpoint**: A new `GET` endpoint under `/api/v1` that returns a collection using Query_Builder.
- **Suspicious_Login_Monitor**: The `SuspiciousLogin` service from `spatie_suspicious_login`.
- **Login_Attempt_Table**: The `suspicious_login_attempts` table created by `spatie_suspicious_login::migrate`.
- **Missing_Page_Redirector**: The `RedirectsMissingPages` middleware from `spatie_missing_page_redirector`.
- **Redirect_Rule_Source**: The Application-owned source of redirect rules (configuration or a database table).
- **Health_Runner**: The `Health` instance built by the factory passed to `spatie_health::integration::service_provider`.
- **Health_Endpoint**: An HTTP route served through `spatie_health::web::handle`.
- **Health_Check**: One registered check such as `UsedDiskSpaceCheck` or `DbConnectionCheck`.
- **Existing_Health_Route**: The framework route `/up` registered by `.health("/up")` in `src/app.rs`.
- **Image_Optimizer**: An `OptimizerChain` built from `spatie_image_optimizer::OptimizerChainFactory`.
- **Optimizer_Binary**: An external command-line tool used by Image_Optimizer (`jpegoptim`, `optipng`, `pngquant`, `svgo`, `gifsicle`, `cwebp`, `avifenc`, `avifdec`).
- **Thumbnail_Service**: `ThumbnailService` and `make_thumbnail` in `src/services/thumbnails.rs`.
- **Thumbnail_Job**: The `ThumbnailJob` queued job that generates thumbnails.
- **Url_Signer**: A `Sha256UrlSigner` from `spatie_url_signer`.
- **Signing_Key**: The secret string used by Url_Signer, read from the `URL_SIGNER_KEY` environment variable.
- **Signed_View_Route**: The existing `/view/{path}` route and `temporary_file_url` in `src/services/storage.rs`, which use the framework signed-route feature.
- **Temp_Dir**: A `TemporaryDirectory` from `spatie_temporary_directory`.
- **Temp_Root**: The parent directory for all Temp_Dir instances, read from `TEMP_DIR_ROOT`.
- **Test_Suite**: The Rust tests under `tests/` and `tests/unit/`, run with `cargo test` on Postgres using `.env.testing`.
- **Env_Example**: The file `.env.example`.
- **Feature_Module**: A directory `src/modules/<name>/` that owns one library feature: its `mod.rs` (public API and provider function), service code, handlers, route definitions, events, listeners, jobs and config structs. The eight modules are `response_cache`, `query_listing`, `suspicious_login`, `missing_pages`, `health`, `image_optimizer`, `url_signing` and `temp_dir`.
- **Module_Routes**: The function `routes(route: &mut Router)` exported by a Feature_Module that declares only that module's routes, without choosing the middleware of the area.
- **Role_Tier**: One of `guest`, `member`, `manager`, `admin`.
- **Guest**: A request with no valid session and no valid Bearer access token.
- **Member**: An authenticated user for whom `RolePolicy::role_of` returns `GlobalRole::Member`.
- **Manager**: An authenticated user for whom `RolePolicy::role_of` returns `GlobalRole::Manager`.
- **Admin**: An authenticated user holding the global role `admin`.
- **Role_Guard**: The middleware that admits a Role_Tier to an area. The guards are `Authenticate` (Member and above), `require_manager_or_admin` (Manager and Admin) and `require_admin` (Admin only). The Public_Area has no guard.
- **Public_Area**: Routes served to a Guest: `/login`, `/file-request/{token}`, `/view/{path}` and `GET /health`.
- **Member_Area**: Routes behind `Authenticate` only, including `/` and `/api/v1/*` outside the `manager` and `admin` prefixes.
- **Manager_Area**: Routes under the prefixes `/manager` (pages) and `/api/v1/manager` (API), behind `Authenticate` and `require_manager_or_admin`.
- **Admin_Area**: Routes under the prefixes `/admin` (pages) and `/api/v1/admin` (API), behind `Authenticate` and `require_admin`.
- **Csp_Module**: The Feature_Module `csp` in `src/modules/csp/`, the ninth Feature_Module.
- **Csp_Middleware**: `AddCspHeaders` from `spatie_csp`, which adds the `Content-Security-Policy` or `Content-Security-Policy-Report-Only` header to a response.
- **Csp_Preset**: A named policy bundle of `spatie_csp`. The `Basic` preset allows `self` for images, scripts, styles, connections and form actions, blocks objects, allows a nonce for inline scripts and styles, and restricts base URI, fonts, frames and media to `self`.
- **Csp_Nonce**: The per-request random value returned by `laravel::view::csp_nonce()` and written into the `nonce-` source of the CSP header and the `nonce` attribute of script and link tags.
- **Root_Template**: The file `resources/views/app.html`, the minijinja view that renders every Inertia page.
- **Csp_Report_Receiver**: The LaraNAS route `POST /csp-report` in the Public_Area that accepts browser violation reports.
- **Csp_Report_Only_Mode**: The mode selected by `CSP_REPORT_ONLY=true`, in which the policy is sent in the `Content-Security-Policy-Report-Only` header and nothing is enforced.
- **Area_Route_Map**: The single table in `src/routes/` that lists every route of this feature with its area, Role_Guard and owning Feature_Module.
- **Area_Page**: An Inertia page component placed in `resources/js/pages/<area>/`, where `<area>` is `public`, `member`, `manager` or `admin`.

## Requirements

### Requirement 1: Response caching for public GET routes

**User Story:** As a LaraNAS operator, I want selected public pages cached, so that repeated visitors do not cost a full request cycle.

#### Acceptance Criteria

1. THE Application SHALL add `spatie-laravel-responsecache` to `Cargo.toml` and build one Response_Cache handle with a named cache store from `config` and the namespace `laranas-public`.
2. THE Application SHALL attach the Response_Cache middleware only to routes listed in a single constant allowlist in the source tree, and that allowlist SHALL initially contain `/login` only if the page output is identical for all guests, otherwise it SHALL be empty.
3. THE Application SHALL NOT attach the Response_Cache middleware to any route under `/api/v1`, to `/view/{path}`, to `/file-request/{token}`, or to any route behind the `Authenticate` middleware.
4. WHERE a route is on the allowlist, THE Application SHALL run authentication and authorization middleware before the Response_Cache middleware.
5. THE Response_Cache SHALL use a maximum cached body size of 2 MiB and a configurable lifetime read from `RESPONSE_CACHE_LIFETIME_SECONDS` with a default of 3600 seconds.
6. WHEN `RESPONSE_CACHE_LIFETIME_SECONDS` is `0`, THE Application SHALL serve all routes without reading or writing the cache.
7. WHEN an administrator changes data that a Cacheable_Route renders, THE Application SHALL call `clear` on the same Response_Cache handle after the database transaction commits.
8. IF `clear` returns an error, THEN THE Application SHALL log the error with `tracing` and return the error to the caller instead of reporting success.
9. THE Application SHALL document `RESPONSE_CACHE_LIFETIME_SECONDS` in Env_Example.
10. WHEN a request for a Cacheable_Route is served from the cache, THE Test_Suite SHALL verify that the handler ran once for two identical requests and that the CSRF token in the second response matches the second session.

### Requirement 2: Query Builder for list endpoints

**User Story:** As an API client developer, I want to filter, sort and include related data through URL query parameters, so that I can build list views without custom endpoints for every combination.

#### Acceptance Criteria

1. THE Application SHALL add `spatie-laravel-query-builder` to `Cargo.toml` and register `spatie_query_builder::service_provider()` through `.with_providers(...)`.
2. THE Application SHALL provide three Listing_Endpoints: `GET /api/v1/admin/users` in the Admin_Area, `GET /api/v1/manager/share-links` in the Manager_Area, and `GET /api/v1/share-links` in the Member_Area for the authenticated owner of the links.
3. THE Listing_Endpoint SHALL build its query from `QueryBuilderRequest::from_request(&request)` and a model query that already applies the caller's ownership or role scope.
4. THE Listing_Endpoint SHALL declare an explicit allowlist of filters, sorts and includes, and SHALL declare an explicit allowlist of fields for sparse field selection.
5. IF a request names a filter, sort, include or field that is not on the allowlist, THEN THE Listing_Endpoint SHALL return status 400 with the Envelope `{success:false, message}` and a Vietnamese message from `src/services/messages.rs`.
6. THE Listing_Endpoint SHALL exclude sensitive columns (`password`, `remember_token`, `token_hash`) from the allowlists and from every response.
7. WHEN `sort=-created_at` is supplied, THE Listing_Endpoint SHALL return rows ordered by `created_at` descending.
8. WHEN `filter[name]=<text>` is supplied for users, THE Listing_Endpoint SHALL return only users whose name contains the text, ignoring case.
9. THE Listing_Endpoint SHALL return paginated results with a default page size of 25 and a maximum page size of 100.
10. THE Listing_Endpoint SHALL return data inside the Envelope using the serializers in `src/http/serialize.rs`.
11. THE Listing_Endpoint SHALL be registered inside the `JwtAuth` guard group so that Bearer and session callers are both authenticated.
12. WHEN a non-administrator calls `GET /api/v1/admin/users`, THE Listing_Endpoint SHALL return status 403 with the Envelope.
13. WHEN a Member calls `GET /api/v1/manager/share-links`, THE Listing_Endpoint SHALL return status 403 with the Envelope.
14. THE Listing_Endpoint `GET /api/v1/share-links` SHALL return only share links owned by the caller, regardless of the caller's Role_Tier.
15. THE Listing_Endpoint `GET /api/v1/manager/share-links` SHALL return share links of all owners in read-only form and SHALL expose no create, update or revoke action.
16. THE Application SHALL leave every existing `POST /api/v1/*` endpoint and its contract unchanged.
17. FOR ALL combinations of allowlisted filters and sorts, THE Test_Suite SHALL verify that the result set is a subset of the rows the caller may already read.

### Requirement 3: Suspicious login detection

**User Story:** As an administrator, I want risky logins to be scored and recorded, so that account takeover attempts are visible and can be blocked.

#### Acceptance Criteria

1. THE Application SHALL add `spatie-laravel-suspicious-login` to `Cargo.toml` with the `postgres` feature and register `spatie_suspicious_login::service_provider()` through `.with_providers(...)`.
2. THE Application SHALL add a forward-only migration under `database/migrations/` that calls `spatie_suspicious_login::migrate(tx)` and creates the Login_Attempt_Table.
3. THE Application SHALL append `DeviceCookie` to the `web` middleware group inside `EncryptCookies`.
4. THE User model SHALL implement `LoginUser::suspicious_login_email`, returning the user's email address when the address is present and `None` otherwise.
5. WHEN a user submits credentials to the Login_Handler, THE Login_Handler SHALL authenticate through `SuspiciousLogin::attempt` instead of calling the guard directly.
6. WHEN the Login_Handler registers or refreshes a session without credentials, THE Application SHALL leave the Suspicious_Login_Monitor uninvolved, because refresh-token rotation is not a login.
7. IF the Suspicious_Login_Monitor returns an attempt with `blocked` set, THEN THE Login_Handler SHALL end the session, issue no access token and no refresh token, and return status 403 with the Envelope and a Vietnamese message.
8. IF credentials are rejected, THEN THE Login_Handler SHALL return the same status and Envelope message as before this feature.
9. THE Login_Handler SHALL pass only validated, length-bounded identifiers to the Suspicious_Login_Monitor, and the password SHALL NOT appear in any stored observation, event payload or log line.
10. WHEN a successful login is scored medium or high, THE Application SHALL queue a warning email through the Application's configured queue connection.
11. WHERE `SUSPICIOUS_LOGIN_GEOLOCATION` is set to `null`, THE Application SHALL send no IP address to an external geolocation service.
12. THE Application SHALL default `SUSPICIOUS_LOGIN_GEOLOCATION` to `null` in Env_Example, and a deployment SHALL opt in to external lookups explicitly.
13. WHEN a login is recorded, THE Application SHALL write exactly one entry per login event to the activity log through `ActivityLogService` by listening to `SuspiciousLoginDetected` and `SuspiciousLoginBlocked`.
14. WHEN a single login event raises both `SuspiciousLoginDetected` and `SuspiciousLoginBlocked`, THE Application SHALL write one combined activity-log entry that contains both the detection data and the blocking data.
15. THE Application SHALL schedule `monitor.prune()` daily in `src/console/mod.rs` under the task name `suspicious-login:prune`, using the library default retention of 365 days.
16. THE Application SHALL keep application rate limiting enabled on the Login_Handler.
17. THE Test_Suite SHALL verify that a first login is familiar, that a login from a new device is scored higher than the first one, and that a blocked login leaves no session.
18. FOR ALL successful logins, THE Login_Handler SHALL return the same token-pair Envelope shape as before this feature.

### Requirement 4: Redirects for missing pages

**User Story:** As a LaraNAS operator, I want old URLs to redirect to their new locations, so that bookmarks and external links keep working after route changes.

#### Acceptance Criteria

1. THE Application SHALL add `spatie-laravel-missing-page-redirector` to `Cargo.toml` and register `spatie_missing_page_redirector::service_provider()` through `.with_providers(...)`.
2. THE Application SHALL append `RedirectsMissingPages` to the global middleware, constructed with the canonical origin read from `APP_URL`.
3. THE Redirect_Rule_Source SHALL be a typed `Config` section whose rules are defined in code, and the Application SHALL ship with no rules active until a rule is added by a developer.
4. WHEN a `GET` or `HEAD` request returns status 404 and a rule matches the path, THE Missing_Page_Redirector SHALL replace the response with a redirect using the rule's status, which defaults to 301.
5. WHEN no rule matches, THE Missing_Page_Redirector SHALL leave the original response, headers and body unchanged.
6. THE Missing_Page_Redirector SHALL NOT redirect requests whose method is not `GET` or `HEAD`.
7. THE Missing_Page_Redirector SHALL NOT replace 404 responses from paths under `/api/` with redirects, so API clients keep receiving the JSON 404 from the fallback route in `src/routes/web.rs`.
8. IF a rule targets an external origin, THEN THE Missing_Page_Redirector SHALL redirect only when that origin appears in the configured allowlist.
9. THE Application SHALL NOT derive any allowed origin from `Host`, `Forwarded` or `X-Forwarded-Host` headers.
10. WHEN `MISSING_PAGE_REDIRECTOR_ENABLED` is `false`, THE Application SHALL skip rule lookup and event dispatch.
11. WHEN a redirect is issued, THE Application SHALL listen to `RouteWasHit` and log the missing URL and the target through `tracing`.
12. IF the Missing_Page_Redirector detects a redirect loop or a target longer than 8192 bytes, THEN THE Missing_Page_Redirector SHALL leave the original response unchanged.
13. THE Test_Suite SHALL verify rule matching, the `/api/` exclusion, the method restriction and the external-origin allowlist with `laravel::event::fake()`.
14. THE Application SHALL document `MISSING_PAGE_REDIRECTOR_ENABLED` and `MISSING_PAGE_REDIRECTOR_STATUS_CODES` in Env_Example.

### Requirement 5: Application health checks

**User Story:** As an operator, I want a health dashboard and probe endpoints, so that I can monitor the database, queue, cache, storage and disk space.

#### Acceptance Criteria

1. THE Application SHALL add `spatie-laravel-health` to `Cargo.toml` with the `database-postgres` feature and register `spatie_health::integration::service_provider(factory)` through `.with_providers(...)`.
2. THE Health_Runner SHALL register these Health_Checks: used disk space, database connection, cache, queue, and debug mode.
3. WHERE `REDIS_URL` is non-blank, THE Health_Runner SHALL also register the Redis check.
4. THE Health_Runner SHALL set the used-disk-space warning threshold to 70 percent and the error threshold to 90 percent.
5. THE Application SHALL run the Health_Runner every minute through `register_schedule` in `src/console/mod.rs`.
6. THE Application SHALL store results in the `health_history` table through a forward-only migration under `database/migrations/`, or SHALL register the Provider with `.without_migrations()` when the table is created by an application migration.
7. THE Application SHALL expose `GET /health` as a simple Health_Endpoint that returns 200 when healthy and 503 when unhealthy, with no application detail in the body.
8. THE Application SHALL expose `GET /health/json` as a detailed Health_Endpoint that requires the header `X-Secret-Token` equal to `HEALTH_SECRET_TOKEN`.
9. IF `HEALTH_SECRET_TOKEN` is blank, THEN THE Application SHALL refuse requests to `GET /health/json` with status 403.
10. IF the `X-Secret-Token` header is missing or wrong, THEN THE Health_Endpoint SHALL return status 403 without detail.
11. WHERE the `web::page` dashboard is enabled, THE Application SHALL serve it at `GET /admin/health` in the Admin_Area behind the `Authenticate` and `require_admin` middleware.
12. THE Application SHALL keep the Existing_Health_Route `/up` working with its current behavior.
13. THE Health_Runner SHALL include one custom Health_Check that wraps the existing `DiskHealthCheckJob` results, reporting a failure when any enabled Storage_Disk has `health_status = offline`.
14. WHERE `HEALTH_TO_ADDRESS` or `HEALTH_SLACK_WEBHOOK_URL` is set, WHEN a Health_Check fails and no throttle window of `HEALTH_NOTIFICATION_THROTTLE_MINUTES` minutes (default 60) is active, THE Application SHALL send a failure notification to those channels.
15. THE Application SHALL document every `HEALTH_*` variable it reads in Env_Example.
16. THE Test_Suite SHALL verify the 200 and 503 responses of `GET /health`, the secret-token rejection on `GET /health/json`, and the custom disk Health_Check.
17. WHILE a throttle window of `HEALTH_NOTIFICATION_THROTTLE_MINUTES` minutes is active, THE Application SHALL send no failure notification, so that a notification is sent only when a failure exists and the throttle window is inactive.

### Requirement 6: Image optimization for thumbnails

**User Story:** As a LaraNAS operator, I want generated thumbnails to be smaller, so that thumbnail storage and download size drop.

#### Acceptance Criteria

1. THE Application SHALL add `spatie-image-optimizer` to `Cargo.toml`.
2. WHEN the Thumbnail_Job produces a PNG thumbnail, THE Thumbnail_Service SHALL pass the PNG through the Image_Optimizer before the bytes are stored in the media library.
3. THE Thumbnail_Service SHALL build the Image_Optimizer with `safe_output(true)`, `throws(false)` and a per-tool timeout read from `IMAGE_OPTIMIZER_TIMEOUT_SECONDS` with a default of 10 seconds.
4. THE Thumbnail_Service SHALL write the optimizer input and output files inside a Temp_Dir, and SHALL NOT optimize the stored original upload.
5. THE Thumbnail_Service SHALL run the Image_Optimizer on a blocking thread through `tokio::task::spawn_blocking` or the framework's `integration::blocking` equivalent, so asynchronous workers are not stalled.
6. IF an Optimizer_Binary is missing or exits with a non-zero status, THEN THE Thumbnail_Service SHALL log the failure through `tracing` and store the unoptimized thumbnail.
7. IF the optimized output is not smaller than the input, THEN THE Thumbnail_Service SHALL store the original thumbnail bytes.
8. THE Thumbnail_Service SHALL keep the existing maximum dimension of `THUMBNAIL_MAX_DIM` pixels and the existing PNG content type.
9. WHERE `IMAGE_OPTIMIZER_ENABLED` is `false`, THE Thumbnail_Service SHALL skip the Image_Optimizer.
10. THE Dockerfile SHALL install `optipng` and `pngquant` in the runtime image, and THE Application SHALL document the other Optimizer_Binary packages in `README.md`.
11. FOR ALL valid images accepted by `make_thumbnail`, THE Thumbnail_Service SHALL produce bytes that decode through the `image` crate to the same width and height as the unoptimized thumbnail.
12. THE Test_Suite SHALL verify the missing-binary fallback by pointing the binary path to an empty directory, so the test passes on machines without Optimizer_Binary installed.
13. WHEN `IMAGE_OPTIMIZER_TIMEOUT_SECONDS` is `0`, THE Thumbnail_Service SHALL apply a zero timeout budget, so the optimizer call times out immediately.
14. WHEN the optimizer call times out, THE Thumbnail_Service SHALL store the unoptimized thumbnail.

### Requirement 7: URL signing for expiring links

**User Story:** As a LaraNAS developer, I want a signer with a clock that tests can control, so that expiring links outside the file viewer can be created and validated consistently.

#### Acceptance Criteria

1. THE Application SHALL add `spatie-url-signer` to `Cargo.toml` and expose one `UrlSigning` service in the `url_signing` Feature_Module that wraps `Sha256UrlSigner`.
2. THE Application SHALL read the Signing_Key from `URL_SIGNER_KEY`, and the Application SHALL refuse to boot when `URL_SIGNER_KEY` is blank or shorter than 32 characters.
3. THE `UrlSigning` service SHALL sign absolute URLs under `APP_URL` with a lifetime in seconds and SHALL validate a URL and return a boolean.
4. IF a signing request has an expiration in the past, THEN THE `UrlSigning` service SHALL return `Error::InvalidExpiration` to the caller.
5. THE `UrlSigning` service SHALL use `Sha256UrlSigner` and SHALL NOT use `Md5UrlSigner`.
6. THE `UrlSigning` service SHALL NOT sign URLs that contain a fragment.
7. THE `UrlSigning` service SHALL accept an injectable clock, so that the Test_Suite can control the current time.
8. THE Application SHALL keep the Signed_View_Route and `temporary_file_url` on the framework signed-route feature without modification.
9. THE design document SHALL identify one concrete expiring-link use case for `UrlSigning` that the framework signed-route feature does not serve.
10. THE Application SHALL call `UrlSigning` from at least one production call site that implements the use case identified in criterion 9.
11. THE Application SHALL NOT log the Signing_Key or any signed URL query string at info level or below.
12. THE Application SHALL document `URL_SIGNER_KEY` in Env_Example with a placeholder value and a note on how to generate a random key.
13. FOR ALL URLs and lifetimes accepted by `sign`, THE Test_Suite SHALL verify that `validate(sign(url, lifetime))` is `true` at the signing time.
14. FOR ALL signed URLs, THE Test_Suite SHALL verify that `validate` is `false` one second after expiry, that the expiry boundary second is valid, and that a modified host or a modified signature is rejected.

### Requirement 8: Temporary directories for scratch work

**User Story:** As a LaraNAS developer, I want scratch directories that clean themselves up, so that external-tool work does not leave files behind.

#### Acceptance Criteria

1. THE Application SHALL add `spatie-temporary-directory` to `Cargo.toml` and expose one function in the `temp_dir` Feature_Module that returns a Temp_Dir created under the Temp_Root.
2. THE Application SHALL read the Temp_Root from `TEMP_DIR_ROOT`, defaulting to `storage/app/tmp` under the application directory.
3. THE function SHALL create each Temp_Dir with `delete_when_destroyed(true)`.
4. WHERE the platform is Unix, THE function SHALL create each Temp_Dir with permission `0o700`.
5. THE function SHALL use a generated name and SHALL NOT call `.force()`.
6. THE Application SHALL build every path inside a Temp_Dir with `path_for`, and SHALL NOT join user-supplied names onto the Temp_Dir root with `PathBuf::join`.
7. WHEN a function that owns a Temp_Dir returns normally or returns an error, THE Application SHALL have removed the Temp_Dir.
8. IF `path_for` returns `InvalidChildPath`, THEN THE caller SHALL return an error and SHALL NOT retry with `PathBuf::join`.
9. THE Application SHALL read any bytes it needs from a Temp_Dir before the owning value is dropped.
10. THE Image_Optimizer integration in Requirement 6 SHALL be the first user of the Temp_Dir function.
11. THE Test_Suite SHALL verify that the directory no longer exists after the owner is dropped, that a path with `..` is rejected, and that a second Temp_Dir gets a different name.

### Requirement 9: Cross-cutting integration and quality

**User Story:** As a LaraNAS maintainer, I want the eight crates to fit the existing conventions and keep the build green, so that the integration is safe to ship.

#### Acceptance Criteria

1. THE Application SHALL compile with `cargo build` after all eight crates are added, with each crate version pinned in `Cargo.toml` in the same style as the three existing Spatie crates.
2. THE Application SHALL satisfy the `laravel-rust` version range required by every added crate, and IF a crate requires a different range than `laravel-rust` 0.2, THEN the Application SHALL record the conflict and its resolution in `README.md` or the design document.
3. THE Application SHALL pass `cargo clippy --all-targets` with zero warnings and `cargo fmt --check`.
4. THE Application SHALL place Provider registrations in the existing `.with_providers(...)` block in `src/app.rs`, and SHALL place scheduled tasks in the existing `#[schedule::tasks]` function in `src/console/mod.rs`, with each registration calling a function exported by the owning Feature_Module.
5. THE Application SHALL keep `src/` free of test code and SHALL place new tests under `tests/` or `tests/unit/`, following `.agents/skills/testing-laravel-rust-apps/SKILL.md`.
6. THE Application SHALL add migrations as new forward-only files and SHALL NOT edit existing migrations.
7. IF code writes to any of the five permission tables outside the existing permission wrapper, THEN THE Application SHALL be non-compliant with this requirement, independently of any write to `activity_log`.
8. THE Application SHALL document every new environment variable in Env_Example with a placeholder and a short purpose.
9. THE Application SHALL NOT read secrets (`URL_SIGNER_KEY`, `HEALTH_SECRET_TOKEN`, webhook URLs) from source code, and no secret SHALL be written to a log.
10. THE Application SHALL update the Project Layout and LaraNAS-specific rules in `AGENTS.md` with one line per new crate, stating its Feature_Module, where it is wired, which routes or jobs use it, and the Role_Tier and area of each route.
11. THE existing Test_Suite SHALL pass without modification of any existing test expectation, other than tests that deliberately cover the Login_Handler change in Requirement 3.
12. WHERE a crate is added but its feature depends on a local setup (Optimizer_Binary, Redis, SMTP, webhooks), THE Application SHALL start and serve requests when that dependency is absent.
13. THE Application SHALL add to `AGENTS.md` a line describing the `src/modules/` convention, the four areas, the Role_Guard of each area and the location of Area_Pages.
14. THE Test_Suite SHALL contain, for each Feature_Module that exposes a route, tests under `tests/` that follow the role matrix in Requirement 11.
15. IF code writes to the `activity_log` table outside `ActivityLogService`, THEN THE Application SHALL be non-compliant with this requirement, independently of any write to the five permission tables.

### Requirement 10: Feature modules

**User Story:** As a LaraNAS maintainer, I want each library organised in its own module, so that the code of one feature is found in one place and not scattered across `services`, `handlers` and `app.rs`.

#### Acceptance Criteria

1. THE Application SHALL create the directory `src/modules/` and declare it in `src/lib.rs`.
2. THE Application SHALL create one Feature_Module per added crate, named as listed in the Glossary: `response_cache`, `query_listing`, `suspicious_login`, `missing_pages`, `health`, `image_optimizer`, `url_signing`, `temp_dir`.
3. THE Feature_Module SHALL contain all code added for its crate: services, handlers, events, listeners, jobs, config structs, route definitions and the function that builds its Provider or middleware.
4. THE Feature_Module SHALL export its Provider through a function named `provider()` WHERE the crate has a Provider, and SHALL export its routes through Module_Routes WHERE the module exposes a route.
5. THE `src/app.rs` file SHALL reference a Feature_Module only through the functions named in criterion 4 and through its event and schedule registration functions.
6. THE Feature_Module SHALL declare every environment variable it reads in one `Config` struct in its own directory.
7. WHEN a Feature_Module needs behaviour of another Feature_Module, THE Feature_Module SHALL call the other module's public function, and THE image_optimizer module SHALL call the `temp_dir` module for scratch directories.
8. THE Feature_Module SHALL NOT contain a route that is outside the area assigned to it in the Area_Route_Map.
9. THE Application SHALL leave `src/services/thumbnails.rs`, `src/services/storage.rs` and `src/http/handlers/auth.rs` in place, and SHALL change them only to call the Feature_Module functions needed by Requirements 3, 6 and 8.
10. THE Application SHALL create a Feature_Module directory with no more than one file per concern (config, service, handlers, routes, events), and SHALL NOT create a file that holds a single type used nowhere else.
11. THE Test_Suite SHALL place tests of a Feature_Module in `tests/` in files prefixed with the module name, for example `tests/modules_health.rs`.
12. IF a Provider is removed from the `.with_providers(...)` block, THEN THE Application SHALL still compile and SHALL keep the module's services, handlers and routes compiled but inactive, skipping only the Provider registration.

### Requirement 11: Role-based middleware and access matrix

**User Story:** As an administrator, I want every library endpoint to be restricted to the right role, so that members cannot reach management features.

#### Acceptance Criteria

1. THE Application SHALL reuse the existing `Authenticate`, `require_manager_or_admin` and `require_admin` middleware as the Role_Guards, and SHALL NOT introduce a new stored role.
2. THE Application SHALL define the Area_Route_Map in `src/routes/` so that each Module_Routes function is mounted under exactly one Role_Guard.
3. THE Application SHALL mount Manager_Area routes under `/manager` and `/api/v1/manager` behind `require_manager_or_admin`, and Admin_Area routes under `/admin` and `/api/v1/admin` behind `require_admin`.
4. WHEN a Guest requests an Area_Route outside the Public_Area, THE Application SHALL return status 401 with the Envelope for `/api/v1/*` and SHALL redirect to `/login` for page routes.
5. IF an authenticated caller lacks the Role_Tier of an Area_Route, THEN THE Application SHALL return status 403 with the Envelope and the Vietnamese message `messages::permission_denied()` for `/api/v1/*`, and SHALL redirect to `/` for page routes.
6. THE handler of an Admin_Area route SHALL check the role again with `permissions::has_role`, in the same way as the existing `dashboard::show` handler, so that the handler does not depend on the way the route was registered.
7. THE Application SHALL resolve the Role_Tier of the caller with `RolePolicy::role_of` and SHALL NOT read `model_has_roles` directly.
8. THE Application SHALL apply the access matrix below to the library features. Each cell names the allowed behaviour, and a dash means status 401 or 403 as defined in criteria 4 and 5.

| Feature | Guest | Member | Manager | Admin |
|---|---|---|---|---|
| Response cache (cached public pages) | read | read | read | read, and clear the cache |
| Query list of share links | - | own links | all links, read-only | all links, read-only |
| Query list of users | - | - | - | list with filter, sort, include |
| Suspicious login: own login history | - | own history | own history | own history |
| Suspicious login: attempt list of all users | - | - | read-only | read, with filters |
| Missing page redirect | redirect applies | redirect applies | redirect applies | redirect applies, and view rules |
| `GET /health` simple probe | status only | status only | status only | status only |
| `GET /health/json` detail | token only | token only | token only | token only |
| Health dashboard | - | - | - | read |
| Image optimizer status (tool availability) | - | - | - | read |
| URL signing | - | - | - | internal service, no endpoint |
| Temporary directory | - | - | - | internal service, no endpoint |

9. THE Application SHALL require the `X-Secret-Token` header for `GET /health/json` for every Role_Tier, including Admin, because the endpoint serves monitoring tools and not browsers.
10. THE Application SHALL attach no Role_Guard to `GET /health`, so that load balancers can probe it as a Guest.
11. WHILE a user holds both `admin` and `manager`, THE Application SHALL treat the user as Admin.
12. WHEN the global role of a user changes, THE Application SHALL apply the new Role_Tier on the next request of that user, with no cached Role_Tier kept in the session.
13. FOR ALL routes in the Area_Route_Map and FOR ALL four Role_Tiers, THE Test_Suite SHALL verify that the response status matches the access matrix, using users created through `User::factory().admin()/.manager()/.member()` and a Guest request.
14. THE Test_Suite SHALL verify that a Bearer access token of a Member is rejected with 403 on an Admin_Area API route, and that the same user's refresh token is rejected with 401.

### Requirement 12: Interface areas for public, member, manager and admin

**User Story:** As a user of any role, I want the screens I may use to be separated by area, so that I see only the functions that apply to my role.

#### Acceptance Criteria

1. THE Application SHALL place every new Inertia page of this feature in one of the directories `resources/js/pages/public/`, `resources/js/pages/member/`, `resources/js/pages/manager/` and `resources/js/pages/admin/`.
2. THE Application SHALL place each Area_Page in the directory of the area whose Role_Guard protects the route that renders it.
3. THE Application SHALL provide these Area_Pages: `member/ShareLinks` at `GET /share-links`, `member/LoginHistory` at `GET /security/logins`, `manager/ShareLinks` at `GET /manager/share-links`, `manager/LoginAttempts` at `GET /manager/login-attempts`, `admin/Users` at `GET /admin/users`, `admin/LoginAttempts` at `GET /admin/login-attempts`, `admin/Health` at `GET /admin/health`.
4. THE Application SHALL provide no new page in the Public_Area, because Requirement 1 limits the response cache to the existing `/login` page and Requirement 5 serves `GET /health` as a plain status response.
5. THE Application SHALL render each Area_Page through its handler in the Feature_Module that owns the data, using the `inertia::render` call used by `src/http/handlers/pages.rs`.
6. THE Area_Pages of the Manager_Area and Admin_Area SHALL load their data through the Listing_Endpoints of Requirement 2 and through the endpoints of Requirement 13, and SHALL NOT call `POST /api/v1/*` endpoints that belong to a different area.
7. WHEN the logged-in user is a Member, THE `TopMenu` and `MobileNav` components SHALL show the links to `member/ShareLinks` and `member/LoginHistory` and SHALL NOT show links to the Manager_Area or Admin_Area.
8. WHEN the logged-in user is a Manager, THE `TopMenu` and `MobileNav` components SHALL show the Member links and the Manager_Area links, and SHALL NOT show Admin_Area links.
9. WHEN the logged-in user is an Admin, THE `TopMenu` and `MobileNav` components SHALL show the Member, Manager and Admin_Area links.
10. THE `HandleInertiaRequests` middleware SHALL share the Role_Tier of the current user as a prop, and THE frontend SHALL read the Role_Tier only from that prop to decide which links to show.
11. THE frontend SHALL treat hidden links as a convenience only, and THE Application SHALL enforce access on the server according to Requirement 11.
12. WHEN a user opens an Area_Page without the required Role_Tier, THE Application SHALL redirect to `/`, in the same way as the existing `user_manager` and `admin_disks` pages.
13. THE Area_Pages SHALL display Vietnamese text taken from the existing frontend translation approach, and SHALL show the Envelope `message` when an API call fails.
14. THE frontend tests under `tests/js/` SHALL verify that the menu links shown for each of the three authenticated Role_Tiers match criteria 7 to 9.
15. THE Application SHALL keep the existing flat pages under `resources/js/pages/` in place and SHALL NOT change their routes.

### Requirement 13: Suspicious login and activity screens by role

**User Story:** As an administrator or manager, I want to see risky login attempts, and as a member I want to see my own login history, so that unusual access is noticed by the person it affects.

#### Acceptance Criteria

1. THE `suspicious_login` Feature_Module SHALL provide `GET /api/v1/security/logins` in the Member_Area that returns the caller's own rows from the Login_Attempt_Table, newest first, through a Listing_Endpoint with the paging limits of Requirement 2.
2. THE `suspicious_login` Feature_Module SHALL provide `GET /api/v1/manager/login-attempts` in the Manager_Area that returns rows of all users from the Login_Attempt_Table in read-only form.
3. THE `suspicious_login` Feature_Module SHALL provide `GET /api/v1/admin/login-attempts` in the Admin_Area with the filters `filter[user_id]`, `filter[blocked]` and `filter[score]`, and with the sort `-created_at`.
4. THE Listing_Endpoints of this requirement SHALL return the fields `id`, `user_id`, `ip_address`, `score`, `blocked` and `created_at`, and SHALL omit the device cookie value and any stored observation that contains secrets.
5. THE Member_Area endpoint SHALL ignore any `filter[user_id]` parameter and SHALL scope the query to the authenticated caller.
6. WHERE the Login_Attempt_Table has no row for the caller, THE Listing_Endpoint SHALL return an empty page with status 200.
7. WHEN an Admin opens `admin/Health`, THE Application SHALL show the Health_Check results from the `health_history` table, and WHEN a Manager requests the same route, THE Application SHALL redirect to `/`.
8. THE `missing_pages` Feature_Module SHALL provide `GET /api/v1/admin/redirect-rules` in the Admin_Area that returns the active redirect rules read-only, and THE Application SHALL NOT provide an endpoint or screen to edit rules.
9. THE Application SHALL write an activity log entry through `ActivityLogService` WHEN an Admin or Manager reads `GET /api/v1/manager/login-attempts` or `GET /api/v1/admin/login-attempts`, recording the actor, the route and the filters, and no IP address of the rows shown.
10. THE Test_Suite SHALL verify that a Member sees only own rows, that a Manager cannot call `GET /api/v1/admin/login-attempts`, and that an Admin filter by `blocked=true` returns only blocked rows.

### Requirement 14: Content Security Policy headers

**User Story:** As a LaraNAS operator, I want every response to carry a Content-Security-Policy with per-request nonces, so that an injected script cannot run in a user's browser session.

#### Acceptance Criteria

1. THE Application SHALL add `spatie-laravel-csp` 0.1.1 to `Cargo.toml`, imported as `spatie_csp`, pinned in the same style as the other Spatie crates.
2. THE Application SHALL satisfy the ranges `laravel-rust >=0.1.4, <1.0` and `spatie-laravel-package-tools >=0.1.3, <1.0` required by `spatie-laravel-csp`, and THE README SHALL state that these ranges do not conflict with `laravel-rust` 0.2 (Requirement 9.2).
3. THE Application SHALL create the Feature_Module `csp` in `src/modules/csp/` that follows Requirement 10, with its environment variables declared in one `Config` struct in its own directory, and Requirement 10.2 SHALL be read as listing nine modules, with `csp` as the ninth.
4. THE `csp` Feature_Module SHALL export its Provider through `provider()`, export `configure(config, env)` for the `with_config` block, and export `install(middleware, config)` for the global middleware, and THE `src/app.rs` file SHALL reference the module only through those functions.
5. THE Application SHALL register the Csp_Middleware as global middleware through `modules::csp::install`, because the Provider does not register middleware itself.
6. THE Application SHALL place the Csp_Middleware outside every middleware that reads the Csp_Nonce or that renders a body containing a nonce, including `CachePublic` and the Inertia middleware.
7. THE Csp_Module SHALL read `CSP_ENABLED` (default `true`), `CSP_NONCE_ENABLED` (default `true`) and `CSP_ENABLED_WHILE_HOT_RELOADING` (default `false`) through the library configuration.
8. WHEN `public/hot` exists and `CSP_ENABLED_WHILE_HOT_RELOADING` is `false`, THE Csp_Middleware SHALL add no policy header, so that the Vite development server and the React refresh runtime keep working.
9. IF a CSP boolean environment variable is malformed, THEN THE Application SHALL stop startup and report the variable name, as the library does.
10. WHILE `CSP_ENABLED` is `true` and `CSP_REPORT_ONLY` is not `true`, THE Csp_Module SHALL configure `policy.presets` with the `Basic` preset and an empty `report_only` policy.
11. WHEN `CSP_REPORT_ONLY` is `true`, THE Csp_Module SHALL clear `policy.presets` and put the `Basic` preset in `report_only.presets`, so that the response carries `Content-Security-Policy-Report-Only` and no `Content-Security-Policy` header.
12. THE Csp_Module SHALL add the LaraNAS-owned sources that the application needs on top of `Basic` and SHALL list them in one constant in the module: the stylesheet and font origin `https://fonts.bunny.net` referenced by the Root_Template, and `blob:` and `data:` for images, because `resources/js/lib/browser/thumbnails.ts` builds thumbnail URLs with `URL.createObjectURL`.
13. THE Root_Template SHALL keep emitting its scripts and stylesheets only through `vite(...)` and `vite_react_refresh()`, and THE Application SHALL add no inline executable script to it without the Csp_Nonce.
14. WHEN the Csp_Nonce is active for a request, THE `CachePublic` middleware SHALL pass the request to the next handler without reading from or writing to the response cache, so that no cached body carries a stale or shared nonce.
15. THE Application SHALL keep `CACHEABLE_PATHS` unchanged, and THE amendment of Requirements 1.2 and 1.10 by criterion 14 SHALL apply only while the Csp_Nonce is active.
16. FOR ALL responses of a CSP-protected request, THE nonce in the `nonce-` source of the policy header SHALL equal every `nonce` attribute in the response body.
17. FOR ALL pairs of distinct CSP-protected responses, THE Csp_Nonce of the first response SHALL differ from the Csp_Nonce of the second response.
18. THE Application SHALL apply the Csp_Middleware globally, including to `/api/v1/*` JSON responses, because the header is harmless on JSON and a single global rule has no exceptions to maintain.
19. WHEN a response already has a CSP header, THE Csp_Middleware SHALL keep that header unchanged.
20. THE Application SHALL add the Csp_Report_Receiver as `POST /csp-report` in the Public_Area with no Role_Guard, exempt from CSRF verification through `.without_middleware::<BearerSkipsForgery>()` in the same way as `login` and `refresh`.
21. WHEN a request to the Csp_Report_Receiver has the content type `application/csp-report` or `application/reports+json`, THE Csp_Report_Receiver SHALL accept the body and return status 204 with an empty body.
22. IF a request to the Csp_Report_Receiver has any other content type, THEN THE Csp_Report_Receiver SHALL return status 415 with an empty body.
23. IF the body of a request to the Csp_Report_Receiver exceeds 16 KiB, THEN THE Csp_Report_Receiver SHALL return status 413 with an empty body and SHALL NOT parse the body.
24. IF a client IP exceeds `CSP_REPORT_RATE_LIMIT_PER_MINUTE` (default 30) requests to the Csp_Report_Receiver in one minute, THEN THE Csp_Report_Receiver SHALL return status 429 with an empty body.
25. WHEN the Csp_Report_Receiver accepts a body that is not valid JSON, THE Csp_Report_Receiver SHALL return status 204 and log nothing from the body.
26. THE Csp_Report_Receiver SHALL NOT echo any part of the request body in the response.
27. WHEN the Csp_Report_Receiver accepts a valid report, THE Csp_Report_Receiver SHALL write one `tracing::warn!` entry that contains only the fields `blocked_uri`, `violated_directive`, `effective_directive` and `document_uri`, each stripped of control characters and truncated to 200 characters.
28. THE Csp_Report_Receiver SHALL NOT write to the database, so that the single-writer rules of Requirements 9.7 and 9.15 and the single-writer gate are unaffected.
29. THE Csp_Module SHALL set `report_uri`, `report_to`, `report_only_uri`, `report_only_to` and one `reporting_endpoints` entry to `{APP_URL}/csp-report` by default, and WHERE `CSP_REPORT_URI`, `CSP_REPORT_TO`, `CSP_REPORT_ONLY_URI` or `CSP_REPORT_ONLY_TO` is set, THE Csp_Module SHALL use that value instead of the default for that field.
30. IF `APP_URL` is not a bare http(s) origin and no `CSP_REPORT_URI` is set, THEN THE Csp_Module SHALL configure no reporting fields, log the problem with `tracing::error!` and let the Application boot.
31. THE Application SHALL list `POST /csp-report` in `AREA_ROUTES` as a Public_Area route of kind `Report` owned by the module `csp`, and THE access matrix of Requirement 11.8 SHALL read the row "CSP violation report (`POST /csp-report`)" as: Guest, Member, Manager and Admin all receive 204, 413, 415 or 429 according to criteria 21 to 24.
32. IF the `csp` Provider is removed from the `.with_providers(...)` block, THEN THE Application SHALL still compile, the Csp_Middleware SHALL pass every request through unchanged, `CachePublic` SHALL keep its Requirement 1 behaviour, and THE module SHALL log one `warn` through `modules::warn_missing_provider` and read its configuration with `Config::get` instead of `Config::section`.
33. THE Application SHALL document `CSP_ENABLED`, `CSP_NONCE_ENABLED`, `CSP_ENABLED_WHILE_HOT_RELOADING`, `CSP_REPORT_ONLY`, `CSP_REPORT_URI`, `CSP_REPORT_TO`, `CSP_REPORT_ONLY_URI`, `CSP_REPORT_ONLY_TO` and `CSP_REPORT_RATE_LIMIT_PER_MINUTE` in Env_Example, and SHALL add the `csp` line and the `POST /csp-report` route to `AGENTS.md`.
34. THE `src/testing.rs` helper SHALL set `CSP_ENABLED=false` by default, so that the existing Test_Suite passes unchanged (Requirement 9.11), and THE CSP tests SHALL enable it explicitly.
35. THE Test_Suite SHALL verify that the policy header is present on `GET /login` and on `GET /` for an authenticated user, absent when `CSP_ENABLED=false`, named `Content-Security-Policy-Report-Only` in Csp_Report_Only_Mode, and that an Inertia page renders its Vite tags with the Csp_Nonce.
