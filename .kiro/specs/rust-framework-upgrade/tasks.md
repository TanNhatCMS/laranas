# Implementation Plan: rust-framework-upgrade

## Overview

Upgrade LaraNAS from `laravel-rust` 0.2 to the newest 0.3.x release. Implementation language: Rust (backend and tests) and TypeScript (frontend client and vitest tests). The order is: manifest bump, migrations, services, Rust tests, CSRF 403 handling, routing fallbacks, frontend client, then the repository scan and quality gate.

Rules that apply to every task:
- Read the Markdown docs shipped with the installed 0.3.x crate before changing any API call. Follow the installed docs and the compiler over `docs/upgrade.md`, and note every difference for the final report.
- Do not delete any file or directory. Ask the user first.
- Do not create a git commit.
- Do not change migration file names or schema definitions (Forward_Only_Rule).

## Tasks

- [x] 1. Bump dependencies and update documentation
  - [x] 1.1 Bump `Cargo.toml` and `Cargo.lock` to laravel-rust 0.3.x
    - Set `laravel-rust` to `0.3` in `[dependencies]` (features `database-postgres`, `redis`, `s3`, `sqs`) and in `[dev-dependencies]` (feature `database-sqlite`)
    - Run `cargo update`, read the re-exported `laravel-rust-database` version from `cargo tree -p laravel-rust`, and pin `laravel_database` to `=<that version>`
    - Raise a `spatie-*` crate only if it fails to resolve, to the lowest version that resolves
    - Confirm no direct `sqlx` dependency exists
    - _Requirements: 1.1, 1.2, 1.3, 1.4, 1.5, 1.6, 1.7, 2.1_

  - [x] 1.2 Update `AGENTS.md` and `.env.example`
    - Replace every statement of the installed `laravel-rust` version in `AGENTS.md` with the Target_Version
    - Add a note that `SERVER_IDLE_TIMEOUT` (default 75 s) must exceed the idle timeout of any reverse proxy in front of LaraNAS
    - Add `statement_cache_capacity=0` as a documented PgBouncer option in `.env.example` only if it fits the existing variable style; otherwise leave `.env.example` unchanged
    - _Requirements: 1.8, 9.7, 9.10_

- [x] 2. Migrate migration files to the unified database types
  - [x] 2.1 Replace `AnyTransaction` with `Transaction` in `database/migrations/*.rs`
    - In each listed file change `use laravel::db::AnyTransaction;` to `use laravel::db::Transaction;` and the parameter to `&mut Transaction<'_>`
    - Change nothing else unless the compiler requires it; keep file names, tables, columns, indexes and foreign keys
    - Check that `spatie_permission::migrate(tx)` in `2024_07_18_205049_create_permission_tables` accepts the new type; raise the Spatie crate or adapt the call site if not
    - _Requirements: 3.1, 3.2, 3.3, 3.4_

- [x] 3. Migrate application services
  - [x] 3.1 Replace Legacy_DB_API in `src/`
    - `row_to_drive` in `src/services/shared_drives.rs` and `row_to_version` in `src/services/file_versions.rs` take `&laravel::db::Row`
    - Replace `connection_for` and `default_connection_for` with `laravel::db::connection` and `laravel::db::default_connection`
    - Use `laravel::db::DatabaseError` with `as_server_error()` or the `db::is_*_violation` and `db::is_lost_connection` helpers where `src/` inspects database errors
    - Use `PostgresOptions`, `MySqlOptions`, `SqliteOptions` and `SslMode` from `laravel::config::database` wherever a connection is configured in code
    - Keep returned `SharedDrive` and `FileVersion` values identical
    - _Requirements: 4.1, 4.2, 4.3, 4.4, 4.5, 4.6_

  - [x] 3.2 Add explicit PostgreSQL casts to untyped string parameters
    - Scan `src/` raw SQL for `concat(`, `$n IS NULL OR` and other string, Ulid, JSON or Vector binds without a type hint, including `LIKE {pattern} ESCAPE {esc}` in `src/services/search.rs`
    - Add `::text` (or the matching cast) only where 0.3.x typing makes a query fail or where the pattern matches Req 9.1; keep query semantics unchanged
    - _Requirements: 9.1_

  - [x] 3.3 Write property test for shared drive row mapping
    - New file `tests/shared_drive_row_prop.rs`, using `proptest` and the conversion pattern in `tests/support/mod.rs`
    - **Property 10: Shared drive row mapping round trip**
    - **Validates: Requirements 4.1**

  - [x] 3.4 Write property test for file version row mapping
    - New file `tests/file_version_row_prop.rs`
    - **Property 11: File version row mapping round trip**
    - **Validates: Requirements 4.2**

- [x] 4. Migrate Rust tests
  - [x] 4.1 Replace Legacy_DB_API in `tests/`
    - Import `AssertSqlSafe` from `laravel::db`
    - Replace `AnyConnection`, `AnyTransaction`, `AnyRow`, `AnyQueryResult`, `AnyResultSet` with `Connection`, `Transaction`, `Row`, `QueryResult`, `ResultSet` in every `tests/*.rs` and `tests/unit/` file the compiler reports (including `last_admin_guard_prop`, `migration_preservation_prop`, `permissions_*` files)
    - Update `laravel_database::db::migrations::Migrator` usage to the 0.3.x signature, keeping each test's assertions
    - Keep the documented test exceptions in their current files
    - _Requirements: 5.1, 5.2, 5.3, 5.4, 5.5_

  - [x] 4.2 Fix route-list and Decimal expectations
    - Add the `/api/{fallback}` route to any test or snapshot that lists registered routes
    - Keep column scale for any stringified zero `Decimal` expectation (for example `"0.00"`)
    - Confirm `cargo test` reports the same test count as before the upgrade, excluding tests changed in task 6
    - _Requirements: 5.6, 9.6, 9.9_

- [x] 5. Checkpoint - Ensure all tests pass
  - Ensure `cargo check --all-targets` and `cargo test` pass for the migrated code, ask the user if questions arise.

- [x] 6. Apply the CSRF 403 default
  - [x] 6.1 Add the page-expired message
    - Add `messages::page_expired()` in `src/services/messages.rs`, in the existing Vietnamese message style (meaning: "The page expired. Please try again.")
    - _Requirements: 7.1_

  - [x] 6.2 Render `TokenMismatch` for Inertia requests in `src/app.rs`
    - Add an `errors.render` handler that matches the `TokenMismatch` error type (never the status code) and, only for requests with `X-Inertia`, returns a 303 back redirect with flash `status` set to `messages::page_expired()`; otherwise return `None` for the Framework default
    - Keep the existing `AuthFailure` renderer unchanged
    - Use the module-level form `laravel::db::migrations!(fn migrations = "database/migrations");`
    - Keep the `BearerSkipsForgery` wiring unless the 0.3.x docs say otherwise
    - Use the exact type paths and builder names from the installed 0.3.x docs
    - _Requirements: 6.6, 6.7, 7.1, 7.2, 7.3, 7.4, 7.5, 9.8_

  - [x] 6.3 Update 419 comments
    - Change comments that name status 419 in `src/http/middleware/bearer_skips_forgery.rs` and `src/routes/api.rs` to describe the 403 Token_Mismatch_Response
    - _Requirements: 6.9_

  - [x] 6.4 Update CSRF assertions in `tests/api_accept.rs` and `tests/jwt.rs`
    - Rename `api_csrf_cross_site_without_accept_returns_419_html` (for example `api_csrf_cross_site_without_accept_returns_403_token_mismatch`); assert status 403, header `X-CSRF-Error: token-mismatch`, and the content type the Framework returns without an `Accept` header (determine it by running the test)
    - Update `session_post_without_xsrf_is_rejected_when_cross_site` to assert 403 and the header
    - _Requirements: 6.1, 6.2, 6.3, 6.4, 6.5_

  - [x] 6.5 Add a feature test for Inertia and non-Inertia token mismatch
    - New file `tests/csrf_token_mismatch.rs` using `#[laravel::test]`
    - Inertia request: 303 back redirect with flash `status`. Non-Inertia request: Framework default 403 with `X-CSRF-Error: token-mismatch`. Include a 403 that is not a `TokenMismatch` and stays unchanged
    - _Requirements: 7.1, 7.2, 7.3, 7.4, 7.6_

  - [x] 6.6 Write property test for missing CSRF token rejection
    - New file `tests/csrf_missing_token_prop.rs`
    - **Property 1: Missing CSRF token is rejected with a token-mismatch response**
    - **Validates: Requirements 6.1, 6.2**

  - [x] 6.7 Write property test for the CSRF exempt set
    - New file `tests/csrf_exempt_prop.rs`
    - **Property 2: CSRF gate admits exactly the exempt requests**
    - **Validates: Requirements 6.6, 6.7, 6.8**

  - [x] 6.8 Write property test that no route returns 419
    - New file `tests/no_419_prop.rs`
    - **Property 3: No route returns status 419**
    - **Validates: Requirements 6.3**

  - [x] 6.9 Write property test for Inertia token mismatch redirect
    - New file `tests/csrf_inertia_redirect_prop.rs`
    - **Property 4: Inertia requests get a back redirect on token mismatch**
    - **Validates: Requirements 7.1**

  - [x] 6.10 Write property test for non-Inertia token mismatch
    - New file `tests/csrf_non_inertia_prop.rs`
    - **Property 5: Non-Inertia token mismatch keeps the Framework default**
    - **Validates: Requirements 7.2**

  - [x] 6.11 Write property test for unrelated 403 responses
    - New file `tests/other_403_unchanged_prop.rs`
    - **Property 6: Other 403 responses are unchanged**
    - **Validates: Requirements 7.3, 7.4**

- [x] 7. Adapt routing fallbacks
  - [x] 7.1 Review and update fallbacks in `src/routes/web.rs` and `src/routes/api.rs`
    - Locate every `fallback` registration. Drop any `.without_middleware::<PreventRequestForgery>()` workaround, and drop the `route.fallback(async || laravel::abort(404))` form and any dead `/api/` branch so unknown `/api/...` URIs return JSON `{"message":"Not Found"}`
    - Register any fallback that must accept non-GET methods with `route.any("/{*path}", ..)`. Do not add a new fallback
    - _Requirements: 9.2, 9.3, 9.4, 9.5_

  - [x] 7.2 Write property test for unknown API paths
    - New file `tests/api_not_found_prop.rs`
    - **Property 8: Unknown API paths return JSON 404**
    - **Validates: Requirements 9.3**

  - [x] 7.3 Write property test for unsupported methods
    - New file `tests/api_method_not_allowed_prop.rs`
    - **Property 9: Unsupported methods on API routes return JSON 405**
    - **Validates: Requirements 9.4**

- [x] 8. Checkpoint - Ensure all tests pass
  - Ensure `cargo fmt --check`, `cargo clippy --all-targets` and `cargo test` pass, ask the user if questions arise.

- [x] 9. Update the frontend CSRF handling
  - [x] 9.1 Detect CSRF failures by header in the frontend client
    - In `resources/js/lib/api.ts` export `CSRF_ERROR_HEADER`, `CSRF_MISMATCH_VALUE` and `isCsrfFailure(response)`
    - Check `isCsrfFailure` before status handling in `apiPost` and in each upload client under `resources/js/lib/browser/`; throw an `Error` with a page-expired message in the existing Vietnamese style
    - Keep the authorization-denied path for a 403 without the header or with another header value
    - Remove any check for status 419
    - _Requirements: 8.1, 8.2, 8.3, 8.4_

  - [x] 9.2 Replace the 419 test in `tests/js/lib/api.test.ts`
    - Remove `HTTP 419 không message -> reject Error("HTTP 419")`
    - Add tests for 403 with `x-csrf-error: token-mismatch`, a plain 403, and a 403 with a different header value
    - _Requirements: 8.5, 8.6_

  - [x] 9.3 Write property test for header-only CSRF classification
    - New file `tests/js/lib/csrf-failure.prop.test.ts`; use `fast-check` only if it is already in `package.json`, otherwise a table-driven vitest case over a fixed set of statuses, bodies and header values
    - **Property 7: Frontend classifies CSRF failures by header only**
    - **Validates: Requirements 8.1, 8.2, 8.3**

- [x] 10. Repository scan and quality gate
  - [x] 10.1 Scan for leftovers and fix them
    - Search `src/`, `tests/`, `database/`, `resources/js/` and `config/` for `Any[A-Z]`, `connection_for`, `default_connection_for`, `sqlx`, `ConnectOptions`, `Backend`, `419` and `Page Expired`
    - Fix any real leftover; list intentional matches (for example unrelated words) for the report
    - _Requirements: 2.3, 3.2, 4.3, 5.3, 6.3, 8.4_

  - [x] 10.2 Run the Quality_Gate and verify migrations
    - Run `cargo fmt`, `cargo clippy --all-targets`, `cargo test`, `bun run types:check`, `bun run test`, `bun run check` and record each exit code. Fix every failure and rerun
    - Run `cargo run -- migrate` on an empty PostgreSQL database and again on the migrated one; confirm the second run has nothing to migrate and the schema is unchanged
    - Prepare the final report: final dependency versions, file groups changed, differences between `docs/upgrade.md` and the installed docs, and each gate result. Make no commit and delete nothing
    - _Requirements: 3.5, 3.6, 10.1, 10.2, 10.3, 10.4, 10.5, 10.6, 10.7, 10.8, 10.9_

- [x] 11. Final checkpoint - Ensure all tests pass
  - Ensure all tests pass, ask the user if questions arise.

## Notes

- Tasks marked with `*` are optional and can be skipped for faster MVP
- Each task references specific requirements for traceability
- Checkpoints ensure incremental validation
- Property tests validate universal correctness properties from the design
- No 419 compatibility layer is added, no file is deleted, and no commit is made

## Task Dependency Graph

```json
{
  "waves": [
    { "id": 0, "tasks": ["1.1"] },
    { "id": 1, "tasks": ["1.2", "2.1"] },
    { "id": 2, "tasks": ["3.1"] },
    { "id": 3, "tasks": ["3.2", "4.1"] },
    { "id": 4, "tasks": ["3.3", "3.4", "4.2"] },
    { "id": 5, "tasks": ["5"] },
    { "id": 6, "tasks": ["6.1", "6.3"] },
    { "id": 7, "tasks": ["6.2", "6.4", "7.1"] },
    { "id": 8, "tasks": ["6.5", "6.6", "6.7", "6.8", "6.9", "6.10", "6.11", "7.2", "7.3"] },
    { "id": 9, "tasks": ["8"] },
    { "id": 10, "tasks": ["9.1"] },
    { "id": 11, "tasks": ["9.2", "9.3"] },
    { "id": 12, "tasks": ["10.1"] },
    { "id": 13, "tasks": ["10.2"] },
    { "id": 14, "tasks": ["11"] }
  ]
}
```
