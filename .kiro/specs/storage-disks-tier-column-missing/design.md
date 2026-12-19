# storage-disks-tier-column-missing Bugfix Design

## Overview

At boot, `boot_disks` in `src/services/disk_registry.rs` runs `ensure_default_disk`, `sync_default_disk` and `FrameworkDisks::reload`. Each of these reads `storage_disks`, and the `StorageDisk` model selects `tier`. The dev database `laranas` has 12 pending migrations (`2026_12_11_000300` through `2026_12_13_000200`), including `2026_12_13_000100_add_tier_to_storage_disks_table`, so Postgres answers `column storage_disks.tier does not exist`. The same pending set also lacks the delta-sync tables (`blobs`, `version_chunks`, `file_chunks`, `changes`, `chunk_negotiations`, `change_prunes`) and the sync columns on `files` (Req 1.3). `boot_disks` catches the error and logs the generic warning `storage disks not loaded at boot (database not migrated?)`. The Default_Disk is not loaded.

The fix has two parts:

1. **Operational (Req 2.1, 2.3):** run `cargo run -- migrate` against `laranas`. No migration file changes, because migrations are forward-only and `laravel::db::migrations!` in `src/app.rs` already registers the pending files.
2. **Code (Req 2.2):** change the boot warning in `boot_disks` so it names the cause (pending migration) and the remedy (`cargo run -- migrate`). The server still starts and still logs at warn level (Req 3.2).

## Glossary

- **Bug_Condition (C)**: The boot-time disk load runs against a database where a migration that `StorageDisk` depends on (at least `add_tier_to_storage_disks_table`) is pending.
- **Property (P)**: After the fix, the database has all migrations applied and the Default_Disk loads with no warning. If the load still fails because the schema is behind, the warning names `cargo run -- migrate`.
- **Preservation**: Boot behavior on a migrated database, the non-blocking start on load failure, and existing migration files and data.
- **boot_disks**: Function in `src/services/disk_registry.rs` (lines 660-672) that creates or syncs the Default_Disk and reloads framework disks. It logs a warning on any error.
- **Default_Disk**: The `storage_disks` row marked `is_default`, created from `FILESYSTEM_DISK`.
- **Pending migration**: A file in `database/migrations` not yet recorded in the `migrations` table of the target database.

## Bug Details

### Bug Condition

The bug manifests when the server or queue process boots against a database that lacks the `storage_disks.tier` column. `boot_disks` then fails inside `ensure_default_disk`, `sync_default_disk` or `FrameworkDisks::reload`, and the logged hint is generic and does not name the command that fixes it.

**Formal Specification:**
```
FUNCTION isBugCondition(input)
  INPUT: input of type BootContext { db: Database }
  OUTPUT: boolean

  RETURN pendingMigrations(input.db) CONTAINS "2026_12_13_000100_add_tier_to_storage_disks_table"
         AND bootDisksSucceeds(input) = false
END FUNCTION
```

### Examples

- Dev DB `laranas` at `2026_12_11_000200`, boot: logs `column storage_disks.tier does not exist` with the generic hint. Expected after fix: no warning because the DB is migrated.
- Same DB, if someone boots before migrating: expected warning names `cargo run -- migrate`. Actual: only "database not migrated?".
- `POST /api/v1/admin/disks/tier` or `ChunkTiering` on the unmigrated DB: fails at runtime on `tier`. Expected after migrating: works.
- Delta-sync paths (chunk negotiation, `POST /api/v1/changes`, `laranas:chunks:*`) on the unmigrated DB: fail because `blobs`, `changes` and the other pending tables do not exist (Req 1.3). Expected after migrating: tables exist.
- Edge case: fully migrated DB: no warning, Default_Disk loaded (unchanged).

## Expected Behavior

### Preservation Requirements

**Unchanged Behaviors:**
- A fully migrated database loads the Default_Disk at boot with no warning.
- A failed boot-time disk load still logs at warn level, still starts the server, and `/login` still returns 200.
- Existing `storage_disks` rows keep their data and receive `tier = 'hot'` from the migration default.
- Tests on `laranas_test` apply migrations through the existing test setup.
- Already-shipped migration files are not edited.

**Scope:**
All boots where `boot_disks` succeeds are unaffected. Only the text of the warning on the failure path changes.

## Hypothesized Root Cause

1. **Migrations never run on the dev DB (confirmed by the report)**: `laranas` stopped at `2026_12_11_000200_create_health_history_table`; the 12 later migrations (placement rule constraints, delta-sync tables, `tier`, `change_prunes`) were never applied.
2. **Generic warning text**: The hint "database not migrated?" is a question and names no command, so the operator has to infer the fix.
3. **Non-blocking boot (by design)**: Boot continues on load failure, so the problem surfaces only as a log line and later runtime errors.

Migration registration and the migration SQL are not suspected: the file exists and is picked up by `laravel::db::migrations!`.

## Correctness Properties

Property 1: Bug Condition - Migrated database loads disks and failures name the remedy

_For any_ boot where the bug condition holds (a pending migration that `StorageDisk` needs), the fixed system SHALL, after `cargo run -- migrate` has been run, report no pending migrations via `migrate:status` and load the Default_Disk with no warning; and if the boot-time disk load fails because the schema is behind, the logged warning SHALL contain `cargo run -- migrate`.

**Validates: Requirements 2.1, 2.2, 2.3**

Property 2: Preservation - Boot and migration behavior outside the bug condition

_For any_ boot where the bug condition does NOT hold (database fully migrated, or a failure unrelated to pending migrations), the fixed system SHALL behave as before: the Default_Disk loads with no warning on a migrated DB, a failed load still logs at warn level and does not stop the server, and existing `storage_disks` rows keep their data with `tier = 'hot'`.

**Validates: Requirements 3.1, 3.2, 3.3, 3.4, 3.5**

## Fix Implementation

### Changes Required

**Operational step**: from `e:\workspace\projects\laranas`, run `cargo run -- migrate` with `.env` pointing `DATABASE_URL` at `laranas`, then confirm `cargo run -- migrate:status` lists nothing pending. Do not run it against any other database.

**File**: `src/services/disk_registry.rs`

**Function**: `boot_disks`

**Specific Changes**:
1. **Warning text**: the current message is `storage disks not loaded at boot (database not migrated?)` on line 670. Replace the message with one that states the cause and the command, for example `storage disks not loaded at boot; if a migration is pending, run `cargo run -- migrate``. Keep `error = %err` as a field so the Postgres message still appears.
2. **Level and flow**: keep `tracing::warn!` and keep the function returning `()`, so boot does not fail (Req 3.2).
3. **Optional narrowing**: keep the hint unconditional. Detecting "undefined column" from the error string is brittle, and the hint already says "if a migration is pending".

No change to `src/app.rs`, migration files, or the `StorageDisk` model.

## Testing Strategy

### Validation Approach

First reproduce the failure on the unmigrated dev DB, then verify the fix on the migrated DB, and check that the warning text and test DB behavior are preserved.

### Exploratory Bug Condition Checking

**Goal**: Confirm the root cause (pending migrations) before fixing.

**Test Plan**: Run `cargo run -- migrate:status` on `laranas` and boot the server on the UNFIXED code to observe the warning.

**Test Cases**:
1. **Status check**: `migrate:status` lists 12 pending migrations (`2026_12_11_000300` through `2026_12_13_000200`) including `add_tier_to_storage_disks_table` (confirms cause).
2. **Boot log check**: boot logs `column storage_disks.tier does not exist` and the generic hint (will fail the "names remedy" expectation on unfixed code).
3. **Runtime check**: `/admin/disks` or `ChunkTiering` fails on `tier` on the unmigrated DB.
4. **Edge case**: `/login` still returns 200 despite the warning (may already pass).

**Expected Counterexamples**:
- Warning lacks `cargo run -- migrate`.
- Possible causes: unapplied migrations, generic hint text.

### Fix Checking

**Goal**: Verify that for all inputs where the bug condition holds, the fixed system behaves correctly.

**Pseudocode:**
```
FOR ALL input WHERE isBugCondition(input) DO
  run migrate(input.db)
  ASSERT pendingMigrations(input.db) = []
  ASSERT bootDisksSucceeds(input) = true
  AND bootWarningMentions("cargo run -- migrate") WHEN bootDisksFails(input)
END FOR
```

### Preservation Checking

**Goal**: Verify that for all inputs where the bug condition does NOT hold, behavior is unchanged.

**Pseudocode:**
```
FOR ALL input WHERE NOT isBugCondition(input) DO
  ASSERT boot_original(input) = boot_fixed(input)
END FOR
```

**Testing Approach**: Property-based testing is not a good fit here, because the code change is a log string and the rest is an operational step. Example-based tests and the existing suite give the needed guarantees.

**Test Plan**: Observe that the existing disk boot tests pass on unfixed code, then confirm they pass after the change.

**Test Cases**:
1. **Migrated boot**: `tests/disk_boot.rs`, `tests/disk_boot_unit.rs`, `tests/disk_p22_boot_prop.rs` keep passing.
2. **Schema tests**: `tests/storage_disks_schema.rs` and `tests/chunk_maintenance.rs` keep passing on `laranas_test`.
3. **Data preservation**: the migration `2026_12_13_000100` adds `tier` as `string("tier").default("hot")` in an `alter`, so existing rows are kept and get `hot`. `tests/chunk_maintenance.rs` asserts a new disk has `tier == "hot"`; no existing test covers rows that predate the migration, so verify it manually by checking `SELECT tier, count(*) FROM storage_disks GROUP BY tier` on `laranas` after migrating (all rows `hot`).

### Unit Tests

- Extract the message into a small pure function or constant in `disk_registry.rs` and assert in `tests/unit/services/disk_registry.rs` that it contains `cargo run -- migrate`.
- Existing disk boot unit tests still pass.

### Property-Based Tests

- Not added. Existing property tests (`disk_p22_boot_prop.rs`) cover boot loading and must keep passing.

### Integration Tests

- Manual: `cargo run -- migrate`, then `cargo run -- migrate:status` shows none pending and the last applied is `2026_12_13_000200_create_change_prunes_table` (Req 2.3).
- Manual: boot `cargo run` and confirm no `storage disks not loaded` warning and `/login` returns 200.
- Run `cargo test` and `cargo clippy --all-targets` (0 warnings).
