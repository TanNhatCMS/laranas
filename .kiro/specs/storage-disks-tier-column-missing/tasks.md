# Implementation Plan

- [x] 1. Write bug condition exploration test
  - **Property 1: Bug Condition** - Boot Warning Names Cause And Remedy
  - **CRITICAL**: This test MUST FAIL on unfixed code - failure confirms the bug exists
  - **DO NOT attempt to fix the test or the code when it fails**
  - **NOTE**: This test encodes the expected behavior - it will validate the fix when it passes after implementation
  - **GOAL**: Surface counterexamples that demonstrate the bug exists
  - **Scoped PBT Approach**: The bug is deterministic, so scope the property to the concrete failing case: boot-time disk load fails because `add_tier_to_storage_disks_table` is pending
  - From `e:\workspace\projects\laranas`, run `cargo run -- migrate:status` against `laranas` and record that 12 migrations (`2026_12_11_000300` to `2026_12_13_000200`) are pending, including `add_tier_to_storage_disks_table`
  - Add a unit test in `tests/unit/services/disk_registry.rs` asserting the boot-failure warning message from `disk_registry.rs` contains `cargo run -- migrate` (isBugCondition: pending migration makes `boot_disks` fail)
  - Run the test on UNFIXED code
  - **EXPECTED OUTCOME**: Test FAILS (the message only says "database not migrated?")
  - Document counterexamples (for example "warning text lacks `cargo run -- migrate`", "`column storage_disks.tier does not exist` on boot")
  - Mark task complete when the test is written, run, and the failure is documented
  - _Requirements: 1.1, 1.2, 1.3, 2.2_

- [x] 2. Write preservation property tests (BEFORE implementing fix)
  - **Property 2: Preservation** - Boot And Migration Behavior On Non-Buggy Inputs
  - **IMPORTANT**: Follow observation-first methodology
  - Observe on UNFIXED code against `laranas_test` (fully migrated, so isBugCondition is false): `boot_disks` loads the Default_Disk with no warning
  - Observe: `tests/chunk_maintenance.rs` asserts a new disk has `tier == "hot"`. No existing test covers `storage_disks` rows that predate the `tier` migration, and the `tier` column does not exist on `laranas` before migrating, so that case is checked manually in task 3.3 (Req 3.3)
  - Run the existing tests that capture this behavior: `tests/disk_boot.rs`, `tests/disk_boot_unit.rs`, `tests/disk_p22_boot_prop.rs` (property-based), `tests/storage_disks_schema.rs`, `tests/chunk_maintenance.rs`
  - Property-based testing is limited to the existing `disk_p22_boot_prop.rs`; the code change is a log string, so no new property tests are added
  - Run tests on UNFIXED code
  - **EXPECTED OUTCOME**: Tests PASS (this confirms baseline behavior to preserve)
  - Mark task complete when the tests have been run and pass on unfixed code
  - _Requirements: 3.1, 3.2, 3.3, 3.4, 3.5_

- [x] 3. Fix for storage_disks.tier column missing at boot

  - [x] 3.1 Implement the fix
    - In `src/services/disk_registry.rs`, extract the boot-failure message in `boot_disks` (around lines 659-672) into a constant or small pure function, for example "storage disks not loaded at boot; if a migration is pending, run `cargo run -- migrate`"
    - Keep `error = %err` as a field, keep `tracing::warn!`, and keep `boot_disks` returning `()` so boot never fails
    - Do not edit `src/app.rs`, existing migration files or the `StorageDisk` model
    - Operational step: from `e:\workspace\projects\laranas`, with `.env` `DATABASE_URL` pointing at `laranas`, run `cargo run -- migrate`; confirm with `cargo run -- migrate:status` that nothing is pending and that the last applied migration is `2026_12_13_000200_create_change_prunes_table`. Do not run it against any other database
    - _Bug_Condition: isBugCondition(input) where pendingMigrations(input.db) contains "2026_12_13_000100_add_tier_to_storage_disks_table" and bootDisksSucceeds(input) = false_
    - _Expected_Behavior: after migrate, pendingMigrations(db) = [] and the Default_Disk loads with no warning; if the load fails because the schema is behind, the warning contains `cargo run -- migrate`_
    - _Preservation: migrated DB boots with no warning; failed load still warns, server still starts and `/login` returns 200; existing rows keep data with `tier = 'hot'`; migrations stay forward-only_
    - _Requirements: 2.1, 2.2, 2.3, 3.1, 3.2, 3.3, 3.4, 3.5_


  - [x] 3.2 Verify bug condition exploration test now passes
    - **Property 1: Expected Behavior** - Boot Warning Names Cause And Remedy
    - **IMPORTANT**: Re-run the SAME test from task 1 - do NOT write a new test
    - The test from task 1 encodes the expected behavior
    - Run `cargo test --test unit disk_registry` and `cargo run -- migrate:status`
    - Confirm `migrate:status` shows the last applied migration is `2026_12_13_000200_create_change_prunes_table` (Req 2.3)
    - **EXPECTED OUTCOME**: Test PASSES and `migrate:status` reports none pending, with `2026_12_13_000200_create_change_prunes_table` as the last applied (confirms bug is fixed)
    - _Requirements: 2.1, 2.2, 2.3_

  - [x] 3.3 Verify preservation tests still pass
    - **Property 2: Preservation** - Boot And Migration Behavior On Non-Buggy Inputs
    - **IMPORTANT**: Re-run the SAME tests from task 2 - do NOT write new tests
    - Run `tests/disk_boot.rs`, `tests/disk_boot_unit.rs`, `tests/disk_p22_boot_prop.rs`, `tests/storage_disks_schema.rs`, `tests/chunk_maintenance.rs`
    - Manual data check (Req 3.3), after migrating `laranas`: run `SELECT tier, count(*) FROM storage_disks GROUP BY tier` and confirm every pre-existing row has `tier = 'hot'` and the row count matches the count before migrating (record it first with `SELECT count(*) FROM storage_disks` if the table is readable)
    - Boot `cargo run` manually: confirm no `storage disks not loaded` warning and `/login` returns 200
    - **EXPECTED OUTCOME**: Tests PASS (confirms no regressions)

- [-] 4. Checkpoint - Ensure all tests pass
  - Run `cargo test` and `cargo clippy --all-targets` (0 warnings), and `cargo fmt`
  - Ensure all tests pass, ask the user if questions arise.
