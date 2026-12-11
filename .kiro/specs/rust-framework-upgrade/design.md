# Design Document

## Overview

This design upgrades LaraNAS from `laravel-rust` 0.2 to the newest 0.3.x release. The work is a mechanical API migration plus a small set of behavior adaptations. No new feature is introduced.

The upgrade has five work streams:

1. **Dependency bump.** `Cargo.toml` moves `laravel-rust` (dependencies and dev-dependencies) and the `laravel_database` pin to 0.3.x. Spatie crates are raised only if they fail to resolve.
2. **Database API migration.** The `Any*` types, `connection_for` and `laravel::db::sqlx` are replaced by `laravel::db::{Connection, Transaction, Query, Row, QueryResult, ResultSet, AssertSqlSafe, DatabaseError}`.
3. **CSRF 403 default.** CSRF failures return 403 with `X-CSRF-Error: token-mismatch`. Rust tests, the Inertia error handler and the frontend client are adapted. No 419 compatibility layer is added.
4. **Behavioral changes.** PostgreSQL parameter typing, GET/HEAD-only fallbacks, JSON 404/405 for `/api`, and the 75-second idle timeout are checked and adapted.
5. **Verification.** The quality gate (`cargo fmt`, `cargo clippy --all-targets`, `cargo test`, `bun run types:check`, `bun run test`, `bun run check`) must pass. No commit and no file deletion happens.

### Key Design Decisions

| Decision | Rationale |
| --- | --- |
| Follow installed 0.3.x docs and the compiler over `docs/upgrade.md` when they disagree | The installed version is the source of truth (Req 2.2). Differences go in the final report. |
| Migration edits limited to import and parameter type | Forward-only rule (Req 3.3, 3.4). Schema text stays byte-identical. |
| Match `TokenMismatch` by error type in `errors.render`, not by status | A 403 can come from many causes (Req 7.3, 7.4). |
| Drop the `/api` fallback and the `PreventRequestForgery` workaround, rely on 0.3.x defaults | The Framework now returns JSON 404/405 for `/api` and fallbacks are GET/HEAD only (Req 9.2 to 9.4). |
| Frontend detects CSRF by the `x-csrf-error` header, never by status | 419 no longer exists (Req 8). |
| No `sqlx` dependency in `Cargo.toml` | Keeps the Framework as the only DB abstraction (Req 1.6). |

### Out of Scope

- A 419 compatibility layer.
- Schema or migration file renames.
- Changes to the Spatie wrapper design, except bumping a crate version that fails to resolve.
- Git commits and deletions.

## Architecture

The upgrade touches existing layers and adds no new layer.

```mermaid
flowchart TD
    subgraph Manifest
        A[Cargo.toml / Cargo.lock]
    end
    subgraph Rust app
        B[database/migrations 26 files]
        C[src/services shared_drives, file_versions]
        D[src/app.rs errors.render + BearerSkipsForgery]
        E[src/routes web.rs / api.rs fallbacks]
    end
    subgraph Tests
        F[tests/*.rs DB tests]
        G[tests/api_accept.rs, tests/jwt.rs]
        H[tests/js/lib/api.test.ts]
    end
    subgraph Frontend
        I[resources/js/lib/api.ts + lib/browser]
    end
    A --> B
    A --> C
    A --> D
    A --> E
    B --> F
    C --> F
    D --> G
    I --> H
```

### Request Flow for a CSRF Failure (after upgrade)

```mermaid
sequenceDiagram
    participant Browser
    participant Web as web group (StartSession, BearerSkipsForgery)
    participant Err as errors.render
    participant FE as api.ts
    Browser->>Web: POST /api/v1/file (no X-XSRF-TOKEN, no Bearer)
    Web-->>Err: Error TokenMismatch (403)
    Err-->>Browser: non-Inertia: default 403 + X-CSRF-Error: token-mismatch
    Browser->>FE: response
    FE->>FE: header x-csrf-error == token-mismatch
    FE-->>Browser: "page expired, retry" error
    Note over Err: Inertia request: 303 back + flash status
```

## Components and Interfaces

### 1. Cargo manifest (`Cargo.toml`, `Cargo.lock`)

- `laravel-rust = { version = "0.3", features = ["database-postgres", "redis", "s3", "sqs"] }`. The exact minor is the newest 0.3.x that resolves (`Target_Version`). The version string is confirmed on crates.io at implementation time.
- Dev-dependency `laravel-rust = { version = "0.3", features = ["database-sqlite"] }`.
- `laravel_database = { package = "laravel-rust-database", version = "=<version re-exported by Target_Version>" }`. It is read from `cargo tree -p laravel-rust` after the bump.
- Spatie crates: run `cargo update` and `cargo check`. Raise a crate only if resolution fails, to the lowest published version that resolves.
- `AGENTS.md`: replace every statement of the installed `laravel-rust` version with the Target_Version. The current text says 0.1.4 while the manifest says 0.2, so all occurrences are rewritten.

### 2. Migrations (`database/migrations/*.rs`)

Each file listed in the requirements changes only two things:

```rust
// before
use laravel::db::AnyTransaction;
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> { /* unchanged */ }

// after
use laravel::db::Transaction;
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> { /* unchanged */ }
```

Files that do not use `AnyTransaction` (those not in the list, and the permission migration that delegates to `spatie_permission::migrate(tx)`) are edited only if the compiler requires it. The `spatie_permission::migrate` signature is checked against the installed Spatie version, because it may take the old transaction type.

### 3. Application services

- `src/services/shared_drives.rs`: `fn row_to_drive(row: &laravel::db::Row) -> ...`. Field reads stay the same unless the `Row` getter names differ in 0.3.x docs.
- `src/services/file_versions.rs`: `fn row_to_version(row: &laravel::db::Row) -> ...`.
- Any `connection_for(name)` becomes `laravel::db::connection(name)`. Any `default_connection_for` becomes `laravel::db::default_connection()`.
- Database error handling uses `laravel::db::DatabaseError` with `as_server_error()`, or the helpers `db::is_unique_violation`, `db::is_foreign_key_violation`, `db::is_check_violation` and `db::is_lost_connection`.
- A repo scan found no raw SQL with `concat(` or `$n IS NULL OR`. The remaining string-binding spots are `LIKE {pattern} ESCAPE {esc}` in `src/services/search.rs`. The `LIKE` operand types text implicitly, so it is checked on PostgreSQL and cast (`{pattern}::text`) only if the 0.3.x typing makes it fail.

### 4. Error rendering (`src/app.rs`)

The existing `AuthFailure` renderer stays unchanged. A second renderer is added in `with_errors`:

```rust
errors.render(|_error: &laravel::http::TokenMismatch, request, _status| {
    if !request.is_inertia() {            // no X-Inertia header: Framework default
        return None;
    }
    Some(
        laravel::redirect()
            .back()
            .with_status(303)
            .flash("status", messages::page_expired()),
    )
});
```

- The exact type path of `TokenMismatch`, the Inertia detection method, and the redirect/flash builder names are taken from the installed 0.3.x docs. The block above shows intent.
- `messages::page_expired()` is a new function in `src/services/messages.rs` returning the Vietnamese text. The English text in the requirement ("The page expired. Please try again.") is the meaning, and the string follows the existing Vietnamese message style.
- The renderer matches the error type, so other 403 responses (for example `abort(403)` from a handler) are untouched.

### 5. CSRF middleware wrapper

`BearerSkipsForgery` keeps its behavior (skip validation when a Bearer is present, otherwise delegate to `PreventRequestForgery`). Only the doc comments that mention 419 change to describe the 403 Token_Mismatch_Response. The `app.rs` `middleware.remove::<PreventRequestForgery>()` plus `web.append(BearerSkipsForgery::new())` wiring stays, because the type-replacement limitation still holds unless the 0.3.x docs say otherwise.

### 6. Routing (`src/routes/web.rs`, `src/routes/api.rs`)

- The catch-all in `web.rs` (`route.fallback(...)`, currently returning `abort(404)` for `/api/`) is reviewed. Under 0.3.x the Framework registers `/api/{fallback}` and answers JSON 404/405. If the web fallback's `/api/` branch becomes dead, it is removed so unknown `/api/...` URIs reach the Framework fallback and return `{"message":"Not Found"}`.
- The requirement mentions `route.fallback(async || laravel::abort(404))` in `api.rs`. The scan found the fallback in `web.rs`, so the implementation locates every `fallback` registration and applies Req 9.2 to 9.5 where it exists. It does not add one.
- A fallback that must accept non-GET methods is registered with `route.any("/{*path}", ..)`. The current fallback only redirects GET to `/`, so no change is expected.
- Any `PreventRequestForgery` `without_middleware` workaround on a fallback is removed.

### 7. Frontend client (`resources/js/lib/api.ts`, `resources/js/lib/browser/`)

A small helper is added in `api.ts` and reused by the upload clients:

```ts
export const CSRF_ERROR_HEADER = 'x-csrf-error';
export const CSRF_MISMATCH_VALUE = 'token-mismatch';

export function isCsrfFailure(response: Response): boolean {
  return response.headers.get(CSRF_ERROR_HEADER) === CSRF_MISMATCH_VALUE;
}
```

- `apiPost` and each upload client check `isCsrfFailure` before the status handling. A CSRF failure throws an `Error` with the page-expired message, in the same Vietnamese style as the existing messages.
- A 403 without the header, or with a different header value, goes through the existing authorization-denied path.
- Any check for status 419 is removed.

### 8. Tests

| Area | Change |
| --- | --- |
| DB tests (`tests/*.rs`) | `AnyConnection`, `AnyTransaction`, `AnyRow`, `AnyQueryResult`, `AnyResultSet` become `Connection`, `Transaction`, `Row`, `QueryResult`, `ResultSet`. `AssertSqlSafe` is imported from `laravel::db`. |
| `Migrator` users | Updated to the 0.3.x `laravel_database::db::migrations::Migrator` signature, assertions unchanged. |
| `tests/api_accept.rs` | `api_csrf_cross_site_without_accept_returns_419_html` is renamed (for example `api_csrf_cross_site_without_accept_returns_403_token_mismatch`). It asserts 403, `X-CSRF-Error: token-mismatch`, and the content type the Framework returns without an `Accept` header, determined by running the test. |
| `tests/jwt.rs` | `session_post_without_xsrf_is_rejected_when_cross_site` asserts 403 and the header. |
| New feature test | Inertia vs non-Inertia `TokenMismatch` behavior (Req 7.6). |
| `tests/js/lib/api.test.ts` | The 419 test is replaced by three tests: 403 with header, plain 403, header with another value. |

## Data Models

No schema or model change. The only data-shape interactions are:

- **`laravel::db::Row`** replaces `AnyRow` as input to `row_to_drive` and `row_to_version`. Output structs `SharedDrive` and `FileVersion` are unchanged.
- **Token_Mismatch_Response**: status 403, error type `TokenMismatch`, header `X-CSRF-Error: token-mismatch`.
- **Flash payload** for Inertia expiry: key `status`, value the page-expired message.
- **JSON 404/405 bodies** on `/api`: `{"message":"Not Found"}` and `{"message":"Method Not Allowed"}`. These differ from the LaraNAS `{success, message}` envelope, which only applies to handler-produced responses.

Environment documentation: `.env.example` or `AGENTS.md` gains a note that `SERVER_IDLE_TIMEOUT` (default 75 s) must exceed the idle timeout of any reverse proxy. `.env.example` gains the optional `statement_cache_capacity=0` hint for PgBouncer only if the doc fits the existing variable style. No pooler is in use, so `.env.example` is otherwise unchanged.

## Error Handling

| Situation | Handling |
| --- | --- |
| Installed docs or compiler contradict `docs/upgrade.md` | Follow installed docs and the compiler. Record the difference in the final report (Req 2.2). |
| A Spatie crate does not resolve against 0.3.x | Raise that crate to the lowest resolving version. |
| `spatie_permission::migrate` expects the old transaction type | Raise the Spatie crate, or adapt the call site. The migration file name and schema stay the same. |
| The Framework API needed for `TokenMismatch` rendering differs from the sketch | Use the documented API. If no type-based render exists, match the error through the documented downcast. Never match on status alone. |
| A string/JSON/Ulid parameter fails PostgreSQL typing | Add an explicit cast (`$1::text`). Do not change query semantics. |
| A zero `Decimal` snapshot fails | Update the expected value to keep column scale, for example `"0.00"`. |
| Cross-site CSRF test returns an unexpected content type | Assert the type the Framework actually returns for a request without `Accept`, and note it in the report. |
| Quality gate command fails | Fix the cause and rerun. A failure that cannot be fixed is reported as unresolved, not hidden. |
| Any step would delete a file or directory | Stop and ask the user (Req 10.8). |

## Testing Strategy

**Dual approach.** Property tests cover behavior that varies with input (CSRF gating, error rendering, fallbacks, row mapping, frontend header detection). Example and smoke checks cover static facts (manifest versions, absence of removed APIs, documentation).

**Property-based testing tools.** Rust uses `proptest` (already a dev-dependency) with at least 100 cases per property. Because HTTP feature tests run in a rolled-back transaction per test, properties that issue requests use a bounded generator set and run inside one test body, following the conversion pattern in `tests/support/mod.rs`. The frontend uses `fast-check` if it is already in `package.json`. If it is not, the frontend properties are written as table-driven vitest cases over a fixed value set, and adding a dependency is not part of this upgrade.

**Tag format.** Each property test carries the comment `Feature: rust-framework-upgrade, Property N: <text>`.

**Not property-tested** (examples, smoke or integration):

- Manifest and lockfile versions, absence of Legacy_DB_API, documentation notes: `cargo tree`, `grep` scan from Req 2.3, compile success.
- `migrate` on an empty and on an already-migrated PostgreSQL database: run the command and compare schema. The existing `migration_preservation_prop` stays.
- Test count parity (Req 5.6): compare `cargo test` totals before and after.
- Edge cases (SQL casts, zero-Decimal scale): run the existing suite and fix failures.
- Quality gate: run the six commands and record exit codes.

**Verification order.** `cargo update` and `cargo check`, then migrations and services, then tests, then CSRF and routing, then frontend, then the quality gate and the repository scan.

## Correctness Properties

*A property is a characteristic or behavior that should hold true across all valid executions of a system, essentially a formal statement about what the system should do. Properties serve as the bridge between human-readable specifications and machine-verifiable correctness guarantees.*

Criteria 6.1 and 6.2 are merged into Property 1, criteria 6.6 to 6.8 into Property 2, and criteria 8.1 to 8.3 into Property 7. Criteria 4.1 and 4.2 stay separate because they test different mappers.

### Property 1: Missing CSRF token is rejected with a token-mismatch response

For any state-changing request (POST, PUT, PATCH or DELETE) to a CSRF-protected `/api/v1` route that is cross-site, has no Bearer token and has no valid `X-XSRF-TOKEN`, the response status is 403 and carries the header `X-CSRF-Error: token-mismatch`.

**Validates: Requirements 6.1, 6.2**

### Property 2: CSRF gate admits exactly the exempt requests

For any request to an `/api/v1` route, CSRF validation does not reject the request when it carries a Bearer token, when it has a valid `X-XSRF-TOKEN`, or when the route is registered with `.without_middleware::<BearerSkipsForgery>()` (login, refresh, share routes, file-request upload, `/csp-report`). The response is then not a Token_Mismatch_Response.

**Validates: Requirements 6.6, 6.7, 6.8**

### Property 3: No route returns status 419

For any request (any method, path, header and token combination), the response status is not 419.

**Validates: Requirements 6.3**

### Property 4: Inertia requests get a back redirect on token mismatch

For any web page path, any referrer and any request carrying `X-Inertia` that fails with `TokenMismatch`, the response is a 303 redirect back with the flash `status` set to the page-expired message.

**Validates: Requirements 7.1**

### Property 5: Non-Inertia token mismatch keeps the Framework default

For any request without the `X-Inertia` header that fails with `TokenMismatch`, the response is the Framework default: status 403 with `X-CSRF-Error: token-mismatch`, and not a redirect.

**Validates: Requirements 7.2**

### Property 6: Other 403 responses are unchanged

For any request, including requests with `X-Inertia`, that produces a 403 not caused by `TokenMismatch` (for example an authorization abort in a handler), the response status stays 403 and is not turned into a redirect.

**Validates: Requirements 7.3, 7.4**

### Property 7: Frontend classifies CSRF failures by header only

For any response status and body, the frontend client reports a CSRF failure (page-expired message) if and only if the `x-csrf-error` header equals `token-mismatch`. A 403 with no header or a different header value follows the existing authorization-denied handling.

**Validates: Requirements 8.1, 8.2, 8.3**

### Property 8: Unknown API paths return JSON 404

For any path of the form `/api/<segments>` that matches no registered route, the response is 404 with the JSON body `{"message":"Not Found"}`.

**Validates: Requirements 9.3**

### Property 9: Unsupported methods on API routes return JSON 405

For any registered `/api` route and any HTTP method that the route does not support, the response is 405 with the JSON body `{"message":"Method Not Allowed"}`.

**Validates: Requirements 9.4**

### Property 10: Shared drive row mapping round trip

For any valid shared drive stored in the database, reading it through the service (which uses `row_to_drive` over `laravel::db::Row`) returns a `SharedDrive` equal to the one stored.

**Validates: Requirements 4.1**

### Property 11: File version row mapping round trip

For any valid file version stored in the database, reading it through the service (which uses `row_to_version` over `laravel::db::Row`) returns a `FileVersion` equal to the one stored.

**Validates: Requirements 4.2**
