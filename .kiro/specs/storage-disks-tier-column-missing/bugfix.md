# Bugfix Requirements Document

## Introduction

On startup, the LaraNAS server and queue processes log a warning from `app::services::disk_registry`: `storage disks not loaded at boot (database not migrated?)`, caused by `column storage_disks.tier does not exist`. The `StorageDisk` model selects a `tier` column. The development Postgres database `laranas` was never migrated past `2026_12_11_000200_create_health_history_table`, so 12 migrations are still pending, including `2026_12_13_000100_add_tier_to_storage_disks_table`, which adds `tier`. The migration file exists and is picked up by `laravel::db::migrations!` in `src/app.rs`. The defect is a schema/code mismatch in the dev database, not a missing or unregistered migration.

The app still starts and `/login` returns 200, but the Default_Disk is not loaded at boot. Disk-dependent features (uploads, tiering, `/admin/disks`) depend on that load and on the pending delta-sync tables, so they fail until the database is migrated. The pending migrations are `2026_12_11_000300` through `2026_12_13_000200` (the placement rule constraints, the delta-sync tables, `tier`, and `change_prunes`).

## Bug Analysis

### Current Behavior (Defect)

1.1 WHEN the server or queue process boots against a database where migration `2026_12_13_000100_add_tier_to_storage_disks_table` is pending THEN the system logs the warning `storage disks not loaded at boot (database not migrated?)` with `column storage_disks.tier does not exist`, and the Default_Disk is not loaded.

1.2 WHEN the boot warning is logged THEN the system continues to start and serve requests, so the missing migration is not surfaced as a blocking problem, and later requests that select or filter on `storage_disks.tier` (for example `StorageDisk` reads, `ChunkTiering`, `POST /api/v1/admin/disks/tier`) fail at runtime.

1.3 WHEN the database has pending migrations from `2026_12_11_000300` through `2026_12_13_000200` THEN the system lacks the tables and columns that the delta-sync code expects (`blobs`, `version_chunks`, `file_chunks`, `changes`, `chunk_negotiations`, `change_prunes`, sync columns on `files`), so those code paths fail against the dev database.

### Expected Behavior (Correct)

2.1 WHEN the server or queue process boots THEN the system SHALL run against a database with every migration in `database/migrations` applied, including `add_tier_to_storage_disks_table`, so `storage_disks.tier` exists (default `hot`) and the Default_Disk loads without the warning.

2.2 WHEN the boot-time disk load fails because a migration is pending THEN the system SHALL log a message that names the cause and the fix (run `cargo run -- migrate`), instead of only a generic "database not migrated?" hint.

2.3 WHEN `cargo run -- migrate` is run against the dev database `laranas` THEN the system SHALL apply all pending migrations through `2026_12_13_000200_create_change_prunes_table`, and `migrate:status` SHALL report none pending.

### Unchanged Behavior (Regression Prevention)

3.1 WHEN the database is fully migrated THEN the system SHALL CONTINUE TO load the Default_Disk at boot with no warning.

3.2 WHEN the boot-time disk load fails THEN the system SHALL CONTINUE TO start the server, log the failure at warn level, and serve `/login` with status 200.

3.3 WHEN existing `storage_disks` rows are present before the `tier` migration runs THEN the system SHALL CONTINUE TO preserve their data, and those rows SHALL receive `tier = 'hot'`.

3.4 WHEN tests run against `laranas_test` THEN the system SHALL CONTINUE TO apply migrations per the existing test setup, including `tests/storage_disks_schema.rs` and `tests/chunk_maintenance.rs`.

3.5 WHEN migrations are applied THEN the system SHALL CONTINUE TO treat them as forward-only, with no edits to already-shipped migration files.
