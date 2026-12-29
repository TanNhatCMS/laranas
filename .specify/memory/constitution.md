# LaraNAS Constitution

## Core Principles

### I. Laravel Rust Idioms & Resource-Oriented Design
Backend code MUST follow `laravel-rust` (0.5+) conventions verified against the installed framework documentation rather than guessing from Laravel PHP or other Rust frameworks. Handlers MUST remain lean and resource-oriented (`index`, `show`, `create`, `store`, `edit`, `update`, `destroy`), placing non-CRUD operations in focused sub-resource handler modules. Models MUST keep their factories and policies co-located in the model file, `src/` MUST NOT contain `#[cfg(test)]` unit tests (Rust unit tests live in `tests/unit/` and feature tests in `tests/*.rs`), and `resources/js/` MUST NOT import from `tests/`.

Rationale: Prevents framework API guesswork, preserves clear domain boundaries, and keeps production bundles and test harnesses cleanly separated.

### II. Single-Writer Module Boundaries
Spatie Rust crate integrations under `src/modules/` MUST expose cohesive module entrypoints (`provider()`, `configure()`, `schedule()`, `install()`, `routes`) without leaking internal crate wiring into `src/app.rs`, `src/console/mod.rs`, or `src/routes/`. Writes to the five permission tables (`roles`, `permissions`, `model_has_roles`, `model_has_permissions`, `role_has_permissions`) MUST go exclusively through `src/services/permissions/mod.rs`, and writes to `activity_log` MUST go exclusively through `ActivityLogService::insert_row`, as enforced by gate tests (`tests/permissions_p55_single_writer.rs`, `tests/modules_single_writer.rs`).

Rationale: Guarantees consistent `guard_name = 'api'` and `model_type = 'App\Models\User'` invariants and preserves schema ownership across library upgrades.

### III. Security, Auth & API Contract Integrity
All `/api/v1/*` routes MUST reside in the `web` route group (session + CSRF via `BearerSkipsForgery`) under the `JwtAuth` dual-auth guard (`typ: "access"` for Bearer tokens, session fallback otherwise), except `/api/v1/auth/refresh` and `/api/v1/auth/logout` which sit outside the guard to handle expired tokens and token-family revocation. API validation errors MUST return HTTP 400 with the `{success: false, message}` envelope via manual `request.parse::<Value>()` (`Valid<UploadInput>` on multipart `POST /api/v1/file/upload` is the sole documented exception). `JWT_SECRET` and `URL_SIGNER_KEY` (each ≥ 32 characters) MUST remain separate, mandatory startup secrets. Manager-scoped operations MUST enforce `TeamScope` tree isolation without exposing IP addresses, and `AntdProvider` MUST preserve CSP nonce injection from `<meta property="csp-nonce">`.

Rationale: Preserves backward compatibility with the LaraNAS API contract while preventing privilege escalation, CSRF bypass, and token-replay vulnerabilities.

### IV. Storage, Quota & Database Consistency
File content and versions MUST be stored as content-addressed chunks (`blobs`, `file_chunks`, `version_chunks`) via `chunk_store` while retaining full objects at `files.path` (or original indexed paths on `disk_id`). `read_only` disks MUST NEVER be written to or deleted from, and remote disks (SFTP/FTP/WebDAV) MUST cache through the dedicated `remote_cache` or `role=cache` disk. Moving files or folders MUST go through `QuotaService::move_file` or `QuotaService::move_folder_tree` (returning 413 `MoveRefused` on quota overflow). Reference-counted mutations (such as `blobs.ref_count`) and permanent deletes (`ThumbnailService::forget_media`) MUST execute inside `db::transaction`. Database migrations MUST remain forward-only (except the Spatie permission migration). Sizes MUST use `BIGINT` (`i64`) summed via `CAST(COALESCE(SUM(..), 0) AS BIGINT)`, folder trees MUST be queried via single `WITH RECURSIVE` statements, and SQL MUST avoid locale-dependent `to_char` (use `::date::text`).

Rationale: Prevents quota drift, orphaned blobs, lost-connection retry corruption, and cross-platform PostgreSQL locale incompatibilities.

### V. Verification & Quality Gates (NON-NEGOTIABLE)
Every behavioral change MUST be verified with automated tests (`cargo test` using `.env.testing` with `FILESYSTEM_DISK=local`, `bun run test` for Vitest, and Playwright E2E where applicable) rather than throwaway scripts. Tests MUST use subsystem fakes (`ai::fake()`, `storage::fake("remote_cache")`, `queue::fake()`) instead of live external providers. Before work is declared complete, Rust code MUST pass `cargo clippy --all-targets` with zero warnings and `cargo fmt --check`, and frontend code MUST pass `bun run types:check` and `bun run check`.

Rationale: Ensures CI parity across Rust and TypeScript/React layers and catches regressions in permissions, storage, and CSP handling before merge.

## Architecture & Technology Constraints

- **Backend Stack**: Rust (edition 2024, Rust 1.99+), `laravel-rust` 0.5+, PostgreSQL 16+, optional Redis (gated on non-blank `REDIS_URL`, defaulting session/cache/queue to `database`), and S3-compatible (RustFS/MinIO/R2) or OpenDAL remote storage.
- **Frontend Stack**: Inertia v3 + React 19 + TypeScript + Tailwind CSS 4 + `antd` 6 (`AntdProvider` with `vi_VN` locale and CSP nonce), built via Vite Plus (`bun run build`).
- **Domain & UX Constraints**: User-facing strings use Vietnamese (`src/services/messages.rs`) with diacritic-insensitive search (`src/services/accents.rs`). Office and text previews (`src/services/office_preview.rs`) MUST remain server-side without external viewers or LibreOffice. `ItemRow` and `MainList` MUST avoid `antd` components that rely on responsive `matchMedia` hooks (`Avatar`, `Grid`) so jsdom unit tests remain deterministic.

## Development Workflow & Quality Gates

- **Spec-Driven Workflow**: New features and major changes SHOULD follow the Spec Kit workflow (`speckit-specify` → `speckit-plan` → `speckit-tasks` → `speckit-implement`) while honoring the runtime conventions in `AGENTS.md`.
- **Test Data & Rate Limiting**: Test users MUST be provisioned via `assign_role` or `laranas:db-seed --demo`—never via manual SQL inserts into `model_has_roles`. Rate-limit keys MUST use `request.ip_network()` rather than `request.ip()`.
- **Pre-Merge Gate**: All changes MUST pass `cargo fmt --check`, `cargo clippy --all-targets`, `cargo test`, `bun run types:check`, `bun run check`, `bun run test`, and `bun run build`.

## Governance

This constitution supersedes ad-hoc development practices. All specifications, implementation plans, task lists, and code reviews MUST verify compliance with Core Principles I–V. Any deliberate deviation (such as a new `Valid<T>` exception or non-standard migration) MUST be explicitly justified in the feature plan and documented in `AGENTS.md`.

Amendments follow semantic versioning (`MAJOR.MINOR.PATCH`):
- **MAJOR**: Backward-incompatible removal or redefinition of a core principle.
- **MINOR**: Addition of a new principle, section, or materially expanded governance rule.
- **PATCH**: Clarifications, wording improvements, or non-semantic refinements.

Runtime development guidance and environment details are maintained in `AGENTS.md` and `docs/setup.md`.

**Version**: 1.0.0 | **Ratified**: 2026-12-28 | **Last Amended**: 2026-12-28
