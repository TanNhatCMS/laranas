# Requirements Document

## Introduction

LaraNAS currently depends on `laravel-rust` 0.2. This feature upgrades LaraNAS to `laravel-rust` 0.3.x and applies every breaking change and applicable behavioral change listed in the v0.3.0 section of the upstream guide (`docs/upgrade.md`, branch `0.x` of `laravel/rust-framework`). The v0.2.0 section is verified as already applied.

The upgrade covers four changes:

1. CSRF token mismatches return 403 with the `TokenMismatch` error and the `X-CSRF-Error: token-mismatch` header instead of 419. The user accepted this default, so no 419 compatibility layer is added.
2. The `laravel::db::sqlx` module and the `Any*` and `connection_for` APIs are removed in favour of concrete `laravel::db` types.
3. The sqlx connect options are replaced by `laravel::config::database` option types.
4. Several default behaviors change: PostgreSQL parameter typing, GET/HEAD-only fallbacks, JSON 404 and 405 for API routes, and a 75-second idle connection timeout.

Known risk: the migration `2024_07_18_205049_create_permission_tables` passes its transaction to `spatie_permission::migrate`. The signature of that function in the installed `spatie-*` crate may still expect the removed `AnyTransaction` type, which would break compilation after the bump. Requirement 3 defines the resolution steps.

Scan results that define the affected scope:

- `Cargo.toml`: `laravel-rust = "0.2"` (dependencies and dev-dependencies), `laravel_database` pinned `=0.2.0`, and the `spatie-*` crates.
- `database/migrations/`: 26 migration files in total. Those using `AnyTransaction`: `0001_01_01_000000_create_users_table`, `2024_07_18_113733_create_personal_access_tokens_table`, `2024_07_18_142327_create_folders_table`, `2024_07_18_142328_create_files_table`, `2024_07_18_205049_create_permission_tables`, `2024_07_25_173441_create_folder_shortcuts_table`, `2024_07_25_173513_create_file_shortcuts_table`, `2024_08_22_104722_modify_files_name_nullable`, `2026_12_03_000000_create_jwt_blacklist_table`, `2026_12_03_100000_create_refresh_tokens_table`, `2026_12_05_000100` to `2026_12_05_001200` (share_links, file_versions, file_stars, comment_mentions, activity_log, upload_sessions, upload_session_parts, user_quotas, shared_drives, file_requests, shared_drive_quotas), `2026_12_06_000100_create_file_contents_table`, and `2026_12_06_000200_add_created_at_to_model_has_roles_table`.
- `src/services/shared_drives.rs` (`row_to_drive` takes `db::AnyRow`) and `src/services/file_versions.rs` (`row_to_version` takes `db::AnyRow`).
- Tests using `AnyConnection`, `AnyTransaction` or `laravel::db::sqlx::AssertSqlSafe`: `last_admin_guard_prop`, `migration_preservation_prop`, `permissions_schema_sqlite_prop`, `permissions_race`, `permissions_p65_name_only_prop`, `permissions_p49_ensure_concurrent_prop`, `permissions_p64_bigint_prop`, `permissions_p63_old_schema_prop`, `permissions_p62_created_at_prop`, `permissions_p60_existing_db_prop`, `permissions_p58_order_prop`, `permissions_old_schema`, and further `tests/*.rs` files that the compiler reports after the bump.
- CSRF 419 references: `tests/api_accept.rs` (`api_csrf_cross_site_without_accept_returns_419_html`), `tests/jwt.rs` (`session_post_without_xsrf_is_rejected_when_cross_site`), `tests/js/lib/api.test.ts` (`HTTP 419 không message`), and comments in `src/http/middleware/bearer_skips_forgery.rs` and `src/routes/api.rs`.
- Fallback registrations: the scan found one `fallback` registration in `src/routes/web.rs` and none in `src/routes/api.rs`.
- `src/app.rs` configures `BearerSkipsForgery` and `errors.render` (`AuthFailure`). The frontend in `resources/js/lib/api.ts` sends `X-XSRF-TOKEN` and does not check for 419.

## Glossary

- **LaraNAS**: The application in `e:\workspace\projects\laranas`, a Laravel for Rust application with an Inertia, React and TypeScript frontend.
- **Framework**: The `laravel-rust` crate and its re-exported sub-crates.
- **Upgrade_Guide**: The upstream document `docs/upgrade.md` of `laravel/rust-framework` on branch `0.x`.
- **Target_Version**: The newest published `laravel-rust` release in the 0.3.x series that resolves with the other dependencies.
- **Cargo_Manifest**: The file `Cargo.toml` of LaraNAS.
- **Migration_File**: A Rust file in `database/migrations/` that exposes `pub async fn migrate`.
- **Legacy_DB_API**: The removed items `AnyConnection`, `AnyTransaction`, `AnyQuery`, `AnyRow`, `AnyQueryResult`, `AnyResultSet`, `connection_for`, `default_connection_for`, `laravel::db::sqlx`, `laravel::db::Backend`, and sqlx connect option types (`PgConnectOptions`, `MySqlConnectOptions`, `SqliteConnectOptions`).
- **Unified_DB_API**: The replacement items `Connection`, `Transaction`, `Query`, `Row`, `QueryResult`, `ResultSet`, `connection`, `default_connection`, `AssertSqlSafe`, `DatabaseError` in `laravel::db`, and `PostgresOptions`, `MySqlOptions`, `SqliteOptions`, `SslMode` in `laravel::config::database`.
- **CSRF_Middleware**: The Framework `PreventRequestForgery` middleware and the LaraNAS wrapper `BearerSkipsForgery` in `src/http/middleware/bearer_skips_forgery.rs`.
- **Token_Mismatch_Response**: An HTTP response with status 403, the `TokenMismatch` error, and the header `X-CSRF-Error: token-mismatch`.
- **Frontend_Client**: The TypeScript code in `resources/js/` that issues HTTP requests, centred on `resources/js/lib/api.ts`.
- **Test_Suite**: The Rust tests in `tests/` and `tests/unit/` and the frontend tests in `tests/js/`.
- **Quality_Gate**: The set of commands `cargo fmt`, `cargo clippy --all-targets` with 0 warnings, `cargo test`, `bun run types:check`, `bun run test`, and `bun run check`, all completing with exit code 0.
- **Baseline_Test_Count**: The pair of numbers recorded on the unchanged `laravel-rust` 0.2 code base before any upgrade edit: the number of Rust tests that `cargo test` lists, and the number of frontend tests that `bun run test` reports.
- **Baseline_Report**: The file `.kiro/specs/rust-framework-upgrade/baseline.md` that stores the Baseline_Test_Count.
- **Page_Expired_Message**: The flash `status` text shown after an Inertia `TokenMismatch`. Its text is Vietnamese by design, in the style of `src/services/messages.rs`; the English sentence "The page expired. Please try again." in this document only describes its meaning.
- **Spatie_Permission_Migrate**: The function `spatie_permission::migrate`, which the migration `2024_07_18_205049_create_permission_tables` calls with the migration transaction.
- **Forward_Only_Rule**: The project rule that migrations are forward-only, so existing Migration_File names and table definitions are not changed.

## Requirements

### Requirement 1: Cargo version bump

**User Story:** As a maintainer, I want the Cargo manifest to target laravel-rust 0.3.x, so that LaraNAS builds against the upgraded Framework.

#### Acceptance Criteria

1. THE Cargo_Manifest SHALL declare `laravel-rust` in `[dependencies]` with a version requirement that resolves to the Target_Version.
2. THE Cargo_Manifest SHALL declare `laravel-rust` in `[dev-dependencies]` with a version requirement that resolves to the Target_Version.
3. THE Cargo_Manifest SHALL pin `laravel_database` (package `laravel-rust-database`) to the exact version that the Target_Version re-exports.
4. THE Cargo_Manifest SHALL keep the existing `laravel-rust` feature lists (`database-postgres`, `redis`, `s3`, `sqs` for the application and `database-sqlite` for tests).
5. WHEN a `spatie-*` crate declared in the Cargo_Manifest does not resolve against the Target_Version, THE Cargo_Manifest SHALL raise that crate to the lowest published version that resolves.
6. THE Cargo_Manifest SHALL contain no direct dependency on `sqlx`.
7. WHEN `cargo update` has run, THE `Cargo.lock` file SHALL record the Target_Version of `laravel-rust`.
8. THE LaraNAS documentation in `AGENTS.md` SHALL state the Target_Version wherever it names the installed `laravel-rust` version.

### Requirement 2: Documentation-first upgrade

**User Story:** As a maintainer, I want to read the installed 0.3.x framework docs before changing code, so that the changes match the real APIs.

#### Acceptance Criteria

1. WHEN the Cargo_Manifest names the Target_Version, THE upgrade work SHALL consult the Markdown documentation shipped with the installed Framework version for every API that replaces a Legacy_DB_API item.
2. WHEN the installed documentation or the compiler contradicts the Upgrade_Guide, THE upgrade work SHALL follow the installed documentation and the compiler and record the difference in the final report.
3. THE upgrade work SHALL complete a repository scan of `src/`, `tests/`, `database/`, `resources/js/` and `config/` for `Any[A-Z]`, `connection_for`, `default_connection_for`, `sqlx`, `ConnectOptions`, `Backend`, `419`, and `Page Expired` before declaring the upgrade complete.

### Requirement 3: Migration signatures

**User Story:** As a maintainer, I want every migration to use the unified database types, so that migrations compile against the 0.3.x Framework.

#### Acceptance Criteria

1. THE LaraNAS Migration_Files SHALL import `laravel::db::Transaction` and declare `migrate` with the parameter type `&mut Transaction<'_>`.
2. THE LaraNAS Migration_Files SHALL contain no reference to `AnyTransaction`.
3. THE upgrade work SHALL keep the file name, the schema definition, and the table, column, index and foreign key names of every existing Migration_File, in accordance with the Forward_Only_Rule.
4. WHEN a Migration_File is changed, THE change SHALL be limited to the import line, the parameter type, and any call that the compiler requires to change.
5. WHEN the `migrate` command runs against an empty PostgreSQL database, THE LaraNAS SHALL apply all Migration_Files in order and complete without error.
6. WHEN the `migrate` command runs against a database that already recorded the existing migrations, THE LaraNAS SHALL report nothing to migrate and leave the schema unchanged.
7. IF Spatie_Permission_Migrate still expects the removed `AnyTransaction` type, THEN the compiler error in `2024_07_18_205049_create_permission_tables` SHALL be resolved by one of two fixes: raising the `spatie-*` crates in the Cargo_Manifest to the lowest published version that accepts `laravel::db::Transaction`, or changing the call site in that Migration_File so that the transaction passed to Spatie_Permission_Migrate has the type the installed crate expects.
8. WHEN either fix of criterion 7 is applied, THE upgrade work SHALL keep the guard `api` and the `model_type` value `App\\Models\\User` unchanged and SHALL record the chosen fix in the final report.
9. IF neither fix of criterion 7 compiles, THEN THE upgrade work SHALL stop and ask the user before changing the permission schema or the wrapper in `src/services/permissions/`.

### Requirement 4: Application services

**User Story:** As a maintainer, I want application services to use the unified row and connection types, so that no removed database API remains in `src/`.

#### Acceptance Criteria

1. THE function `row_to_drive` in `src/services/shared_drives.rs` SHALL take `&laravel::db::Row` and return the same `SharedDrive` values as before the upgrade.
2. THE function `row_to_version` in `src/services/file_versions.rs` SHALL take `&laravel::db::Row` and return the same `FileVersion` values as before the upgrade.
3. THE `src/` tree SHALL contain no item of the Legacy_DB_API.
4. WHERE `src/` code obtains a connection by name or the default connection, THE code SHALL call `laravel::db::connection` or `laravel::db::default_connection`.
5. WHERE `src/` code downcasts a database error, THE code SHALL downcast to `laravel::db::DatabaseError` and read server details with `as_server_error()`, or call `db::is_unique_violation`, `db::is_foreign_key_violation`, `db::is_check_violation` or `db::is_lost_connection`.
6. WHERE `src/` code configures a connection programmatically, THE code SHALL use `PostgresOptions`, `MySqlOptions` or `SqliteOptions` with `SslMode` from `laravel::config::database`.

### Requirement 5: Rust tests

**User Story:** As a maintainer, I want the Rust tests to use the unified database types, so that the Test_Suite compiles and keeps its coverage.

#### Acceptance Criteria

1. THE Test_Suite SHALL import `AssertSqlSafe` from `laravel::db` and not from `laravel::db::sqlx`.
2. THE Test_Suite SHALL use `Connection`, `Transaction`, `Row`, `QueryResult` and `ResultSet` in place of `AnyConnection`, `AnyTransaction`, `AnyRow`, `AnyQueryResult` and `AnyResultSet`.
3. THE Test_Suite SHALL contain no item of the Legacy_DB_API.
4. WHEN the Framework changes the behavior of a helper that `laravel_database::db::migrations::Migrator` exposes, THE Test_Suite SHALL be updated to the 0.3.x signature while keeping each test's original assertions.
5. THE upgrade work SHALL keep the existing documented test exceptions (migration-on-old-schema, concurrency, pure-function and permissions static tests) in their current files.
6. THE upgrade work SHALL record the Baseline_Test_Count as defined in Requirement 11 before any upgrade edit, as the baseline against which criterion 7 (test count unchanged) is checked.
7. WHEN `cargo test` runs after the upgrade, THE Test_Suite SHALL report a test count equal to the Rust part of the Baseline_Test_Count plus the tests added by Requirements 7 and 9 and by the optional property tests, and minus none; a renamed test under Requirement 6 SHALL count once.
8. IF the Baseline_Test_Count cannot be produced because the 0.2 build fails, THEN THE upgrade work SHALL report the failure reason and ask the user before proceeding.

### Requirement 6: CSRF 403 default

**User Story:** As a maintainer, I want CSRF failures to return the new 403 Token_Mismatch_Response, so that LaraNAS follows the 0.3.x default without a 419 compatibility layer.

#### Acceptance Criteria

1. WHEN a cross-site `POST` to `/api/v1/file` arrives without a valid CSRF token and without a Bearer token, THE CSRF_Middleware SHALL return a Token_Mismatch_Response.
2. WHEN a cross-site session `POST` to `/api/v1/auth/my-folder` arrives without an `X-XSRF-TOKEN` header, THE CSRF_Middleware SHALL return a Token_Mismatch_Response.
3. THE LaraNAS SHALL return no response with status 419 from any route.
4. THE Test_Suite SHALL assert status 403 and the header `X-CSRF-Error: token-mismatch` in `tests/api_accept.rs` and `tests/jwt.rs` in place of the status 419 assertions.
5. THE test in `tests/api_accept.rs` named `api_csrf_cross_site_without_accept_returns_419_html` SHALL be renamed to describe the 403 outcome, and its content-type assertion SHALL match the format that the Framework returns when the request has no `Accept` header.
6. WHEN a request carries a Bearer token, THE `BearerSkipsForgery` wrapper SHALL continue to skip CSRF validation.
7. WHEN a route is registered with `.without_middleware::<BearerSkipsForgery>()`, THE CSRF_Middleware SHALL continue to skip CSRF validation for that route, including `/api/v1/auth/login`, `/api/v1/auth/refresh`, the share routes, `/api/v1/file-requests/upload` and `/csp-report`.
8. WHEN a request without a Bearer token and with a valid `X-XSRF-TOKEN` header arrives on a `/api/v1` route, THE CSRF_Middleware SHALL pass the request to the handler.
9. THE comments in `src/http/middleware/bearer_skips_forgery.rs` and `src/routes/api.rs` that name the 419 status SHALL name the 403 Token_Mismatch_Response instead.

### Requirement 7: Inertia expired-form handling

**User Story:** As a user of the web interface, I want an expired CSRF token to produce a clear message, so that I can retry the action.

#### Acceptance Criteria

1. WHEN a non-JSON Inertia request (header `X-Inertia` present) fails with a `TokenMismatch` error, THE `errors.render` handler in `src/app.rs` SHALL return a back redirect with status 303 and a flash `status` message that means "The page expired. Please try again." written in Vietnamese, taken from the Vietnamese strings in `src/services/messages.rs` or a new entry added there in the same style. The Vietnamese wording is intentional; the English sentence only states the meaning of the Page_Expired_Message.
2. WHEN a request without the `X-Inertia` header fails with a `TokenMismatch` error, THE `errors.render` handler SHALL leave the Framework default response unchanged.
3. THE `errors.render` handler for `TokenMismatch` SHALL match the `TokenMismatch` error type and not the response status code.
4. WHEN a 403 response is not caused by a `TokenMismatch` error, THE `errors.render` handler SHALL leave that response unchanged.
5. THE existing `errors.render` handler for `AuthFailure` SHALL keep its current behavior.
6. THE new Inertia redirect behavior SHALL have a feature test that covers an Inertia request and a non-Inertia request.

### Requirement 8: Frontend CSRF detection

**User Story:** As a user of the web interface, I want the browser client to recognize CSRF failures by header, so that the interface reacts correctly now that 419 is gone.

#### Acceptance Criteria

1. WHEN a response from `apiPost` or the upload clients in `resources/js/lib/api.ts` and `resources/js/lib/browser/` has the header `x-csrf-error` equal to `token-mismatch`, THE Frontend_Client SHALL treat the response as a CSRF failure.
2. WHEN the Frontend_Client detects a CSRF failure, THE Frontend_Client SHALL surface an error message that tells the user the page expired and asks the user to retry, in the language of the existing frontend messages.
3. WHEN a response has status 403 and no `x-csrf-error` header, THE Frontend_Client SHALL keep the existing authorization-denied handling.
4. THE Frontend_Client SHALL contain no check for status 419.
5. THE frontend test in `tests/js/lib/api.test.ts` named `HTTP 419 không message -> reject Error("HTTP 419")` SHALL be replaced by tests for the CSRF failure case (403 with header), the plain 403 case, and the case where a header value differs from `token-mismatch`.
6. WHEN `bun run test` runs, THE frontend Test_Suite SHALL pass.

### Requirement 9: Behavioral changes

**User Story:** As a maintainer, I want the behavioral changes of 0.3.0 checked against LaraNAS, so that no feature silently regresses.

#### Acceptance Criteria

1. WHERE `src/` raw SQL binds a string, `Ulid`, JSON or Vector parameter in an expression that gives PostgreSQL no type hint, such as `concat('%', $1, '%')` or `($1 IS NULL OR status = $2)`, THE SQL SHALL carry an explicit cast such as `$1::text`.
2. THE upgrade work SHALL locate every `fallback` registration in `src/routes/web.rs`, `src/routes/api.rs` and the rest of `src/` by repository scan, SHALL apply criteria 3, 4 and 6 to each registration found, and SHALL add no new fallback registration.
3. WHERE a fallback registration found under criterion 2 carries `.without_middleware::<PreventRequestForgery>()`, THE fallback registration SHALL drop that workaround; WHERE none carries it, THE upgrade work SHALL record that finding in the final report instead of editing.
4. WHERE a fallback registration found under criterion 2 aborts with 404 for URIs that start with `/api/` (including the form `route.fallback(async || laravel::abort(404))`), THE JSON 404 and 405 behavior of the Framework SHALL apply to every such fallback registration found (the scan found one in `src/routes/web.rs` and none in `src/routes/api.rs`), and THE fallback registration SHALL drop that branch only after a feature test shows that an unknown `/api/...` URI returns the Framework JSON 404 body `{"message":"Not Found"}`.
5. WHEN a request uses an unsupported method on an existing `/api` route, THE LaraNAS SHALL return a JSON 405 body `{"message":"Method Not Allowed"}`.
6. WHERE a fallback registration found under criterion 2 must accept methods other than GET and HEAD, THE fallback registration SHALL use `route.any("/{*path}", ..)`.
7. WHEN a non-GET and non-HEAD request targets an unknown non-API URI, THE LaraNAS SHALL return the response that the Framework gives after the GET/HEAD-only change, and THE Test_Suite SHALL assert that response.
8. WHERE a test or snapshot lists registered routes, THE expected list SHALL include the `/api/{fallback}` route that the Framework registers.
9. THE deployment documentation in `.env.example` or `AGENTS.md` SHALL note that `SERVER_IDLE_TIMEOUT` must exceed the upstream idle timeout of any reverse proxy in front of LaraNAS, with the 75-second default.
10. WHERE the `v0.2.0` changes apply, THE `laravel::db::migrations!` call in `src/app.rs` SHALL use the module-level form `laravel::db::migrations!(fn migrations = "database/migrations");`.
11. WHERE a test or JSON snapshot asserts a stringified zero `Decimal`, THE expected value SHALL keep the column scale (for example `"0.00"`).
12. WHERE `PostgresOptions` caching matters for a pooler such as PgBouncer, THE `.env.example` SHALL document `statement_cache_capacity=0` as an option; WHERE LaraNAS does not use such a pooler, THE `.env.example` SHALL stay otherwise unchanged.

### Requirement 10: Quality gate

**User Story:** As a maintainer, I want the full project quality gate to pass after the upgrade, so that I can trust the result.

#### Acceptance Criteria

1. WHEN `cargo fmt --check` runs, THE LaraNAS SHALL report no formatting differences.
2. WHEN `cargo clippy --all-targets` runs, THE LaraNAS SHALL report 0 warnings and 0 errors.
3. WHEN `cargo test` runs against the test PostgreSQL database configured in `.env.testing`, THE Test_Suite SHALL pass.
4. WHEN `bun run types:check` runs, THE Frontend_Client SHALL report 0 type errors.
5. WHEN `bun run test` runs, THE frontend Test_Suite SHALL pass.
6. WHEN `bun run check` runs, THE frontend SHALL report 0 lint and format errors.
7. THE upgrade work SHALL leave the git history unchanged and create no commit.
8. THE upgrade work SHALL delete no file and no directory, and SHALL ask the user before any deletion.
9. WHEN the upgrade work finishes, THE final report SHALL list the final dependency versions, every file group changed, every difference between the Upgrade_Guide and the installed documentation, the Baseline_Test_Count next to the final test counts, and the result of each Quality_Gate command.

### Requirement 11: Baseline test count

**User Story:** As a maintainer, I want the test counts recorded before the upgrade, so that the "same test count" criterion in Requirement 5 can be verified.

#### Acceptance Criteria

1. WHEN the Cargo_Manifest still names `laravel-rust` 0.2 and before any upgrade edit, THE upgrade work SHALL record the Rust test count produced by `cargo test -- --list`, counting the lines that end in `: test`, in the Baseline_Report.
2. WHEN the Cargo_Manifest still names `laravel-rust` 0.2 and before any upgrade edit, THE upgrade work SHALL record the frontend test count reported by `bun run test` in the Baseline_Report.
3. THE Baseline_Report SHALL state the date and the git revision at which the counts were taken.
4. WHEN the upgrade work finishes, THE upgrade work SHALL compare the `cargo test` and `bun run test` counts with the Baseline_Report and SHALL explain every difference in the final report, counting a test renamed under Requirement 6 or replaced under Requirement 8 once.
5. IF a baseline count cannot be produced, THEN THE upgrade work SHALL report the failure reason and ask the user before proceeding.
