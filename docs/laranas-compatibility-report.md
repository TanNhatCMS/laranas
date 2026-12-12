# LaraNAS compatibility report

Compares the LaraNAS database and services with the Spatie Rust packages documented in `docs/spatie-rust/`. Sections are added one package at a time. This file is documentation only: no change was made to `src`, `database`, `resources` or `Cargo.toml`.

## laravel-permission-rust

Scope: Requirements 1.10 and 2.1 to 2.15.

### Sources

| Tag | Source |
|---|---|
| [RD] | `docs/spatie-rust/laravel-permission-rust.md` (package `spatie-laravel-permission` 0.1.1, retrieved 2026-12-03 with PowerShell `Invoke-WebRequest` because TinyFish was unavailable). Cited by section heading. |
| [RS] | `database/migrations/2024_07_18_205049_create_permission_tables.rs` (Rust migration, unchanged) |
| [PHP] | `reference/file-manager/database/migrations/2024_07_18_205049_create_permission_tables.php` |
| [PS] | `src/services/permissions.rs` (Permission_Service) |

### Key finding: the Reference_Doc does not document the table schema

[RD] has no section that lists the package's tables, columns, types, indexes or keys. The package migration is mentioned only in passing ("Install and connect the application": "Register the permission migration once"; "Console commands": "The package migration already includes team columns"; "Custom models and IDs": `spatie_permission::migrate_for::<AppRole>(tx)`). The column-by-column comparison below therefore uses two kinds of evidence:

- **Documented**: stated in [RD], with the section cited.
- **Not stated**: [RD] is silent. These items are **unverified** and need a check against the crate source (`spatie-laravel-permission` 0.1.1 on crates.io, migration fixtures listed by `cargo package --list`) before any adoption decision.

### Column-by-column comparison (Requirement 2.1)

Expected columns come from [RD]. Names the package exposes as configurable constants appear in "Custom models and IDs": `ROLE_PIVOT_KEY` = `role_id`, `PERMISSION_PIVOT_KEY` = `permission_id`, `MODEL_MORPH_KEY` = `model_id`, `TEAM_FOREIGN_KEY` = `team_id`. Model fields shown in the same section: `id`, `name`, `guard_name`, `team_id` (roles).

#### `permissions`

| Column | LaraNAS [RS] | Expected by package [RD] | Match |
|---|---|---|---|
| `id` | `big_increments` | integer key by default; "Custom models and IDs" ("default models use integer role and permission keys") | yes |
| `name` | string | `NAME` column, string ("Custom models and IDs") | yes |
| `guard_name` | string | `GUARD` column, string; guards partition permissions ("Roles and permissions") | yes |
| `created_at`, `updated_at` | `timestamps()` | not stated for default models; timestamps are an opt-in via `GrantModel::additional_columns` ("Custom models and IDs") | unverified |
| unique (`name`, `guard_name`) | present | not stated; `create_permission` is idempotent ("Console commands"), which implies a lookup by name and guard | unverified |

#### `roles`

| Column | LaraNAS [RS] | Expected by package [RD] | Match |
|---|---|---|---|
| `id` | `big_increments` | integer key | yes |
| `name`, `guard_name` | string, string | `NAME`, `GUARD` | yes |
| `team_id` | **absent** | `RoleModel::TEAM` = `team_id`, a string column in the example model; "Global roles have an empty `team_id`" ("Roles and permissions"); "The package migration already includes team columns" ("Console commands") | **missing** (nullability and type not stated) |
| `created_at`, `updated_at` | `timestamps()` | not stated | unverified |
| unique | (`name`, `guard_name`) | with teams, the same name can exist per team ("Roles and permissions": "When both share a name, lookup prefers the team-specific role"), so the package unique key very likely includes `team_id` | **differs** (inferred, not stated) |

#### `model_has_permissions`

| Column | LaraNAS [RS] | Expected by package [RD] | Match |
|---|---|---|---|
| `permission_id` | big integer, FK to `permissions` cascade | `PERMISSION_PIVOT_KEY` | yes |
| `model_type` | string | morph alias per account model ("Querying users and bulk assignment": "Morph identity comes from the account model's metadata"); example alias `"account"` | **value differs** (see model_type below) |
| `model_id` | big integer | `MODEL_MORPH_KEY` | yes |
| `team_id` | **absent** | `TEAM_FOREIGN_KEY`; "The package migration already includes team columns" | **missing** |
| primary key | (`permission_id`, `model_id`, `model_type`) | not stated; with teams the PHP package includes the team column in the key | **differs** (inferred) |
| index (`model_id`, `model_type`) | present | not stated | unverified |

#### `model_has_roles`

| Column | LaraNAS [RS] | Expected by package [RD] | Match |
|---|---|---|---|
| `role_id` | big integer, FK to `roles` cascade | `ROLE_PIVOT_KEY` | yes |
| `model_type` | string | morph alias | **value differs** |
| `model_id` | big integer | `MODEL_MORPH_KEY` | yes |
| `team_id` | **absent** | `TEAM_FOREIGN_KEY` | **missing** |
| `created_at` | timestamp `use_current()` (extra column) | not mentioned anywhere in [RD] | **extra column** (see below) |
| primary key | (`role_id`, `model_id`, `model_type`) | not stated | **differs** (inferred, as above) |

#### `role_has_permissions`

| Column | LaraNAS [RS] | Expected by package [RD] | Match |
|---|---|---|---|
| `permission_id`, `role_id` | big integer, both FKs cascade | `ROLE_PERMISSIONS` pivot, `PERMISSION_PIVOT_KEY`, `ROLE_PIVOT_KEY`; "Role/Permission deletion cascades through real foreign keys" ("Cache and events") | yes |
| primary key | (`permission_id`, `role_id`) | not stated | unverified |

### Differences between the Rust and PHP migrations (Requirement 2.2)

| # | Item | PHP [PHP] | Rust [RS] |
|---|---|---|---|
| 1 | `model_has_roles.created_at` | `$table->timestamp('created_at')->useCurrent()`, added after the primary key with the comment "add created_at". The reference project adds this column too, so it is not a Rust-only addition. | `table.timestamp("created_at").use_current()`, same position, comment says it was added for `listFoldersOfUser` sorting |
| 2 | Teams | `config('permission.teams')` controls `team_foreign_key` on `roles`, `model_has_permissions`, `model_has_roles` and the primary keys | no teams code; behaves as teams disabled |
| 3 | `permission.testing` branch | `roles` gets a nullable `team_foreign_key` and a three-column unique key when `permission.testing` is set (SQLite fix) | absent |
| 4 | Table and column names | read from `config('permission.table_names')` and `column_names` | hard-coded defaults (`model_id`, `role_id`, `permission_id`) |
| 5 | Config guard clauses | throws if config is not loaded | none |
| 6 | Cache invalidation | `forget(config('permission.cache.key'))` after creation | none |
| 7 | `down()` | drops the five tables | none shown in [RS]; the Migration_Set file has only `migrate` |
| 8 | Column order | `roles.team_id` before `name` when teams are on | not applicable |
| 9 | Index and key names | `model_has_permissions_model_id_model_type_index`, `model_has_permissions_permission_model_type_primary`, `model_has_roles_model_id_model_type_index`, `model_has_roles_role_model_type_primary`, `role_has_permissions_permission_id_role_id_primary` | same names, no difference |
| 10 | Column types | `bigIncrements`, `unsignedBigInteger`, `string` | `big_increments`, `big_integer` (signed), `string`. The signedness of the Rust builder type is not verified here. |

With teams disabled, the PHP and Rust schemas are the same apart from items 3 to 7, which do not change the stored shape. The Rust migration matches the reference project's schema including `created_at`.

### Per-table verdicts (Requirement 2.3)

| Table | Verdict | Reason |
|---|---|---|
| `permissions` | compatible | Same columns as the documented model (`id`, `name`, `guard_name`). Timestamps and the unique key are unverified but harmless for a package that does not require them. |
| `roles` | compatible with change | Missing `team_id` column that the package model exposes (`RoleModel::TEAM`), and the unique key probably needs `team_id`. |
| `model_has_permissions` | compatible with change | Missing `team_id`; primary key probably needs it; existing `model_type` values may not match the package morph alias. |
| `model_has_roles` | compatible with change | Same as above, plus the extra `created_at` column, which stays valid only if the package's inserts leave it to the default (see below). |
| `role_has_permissions` | compatible | Two integer keys and cascading foreign keys, matching [RD] ("Cache and events"). |

No table is judged `incompatible`, but every verdict that depends on "not stated" items is provisional until the crate source is read.

### `model_type` (Requirement 2.4)

- LaraNAS writes and reads the literal `App\Models\User` ([PS] `MODEL_TYPE`), the same value the PHP reference project stores, so existing data keeps its morph value.
- [RD] documents a different convention: a morph **alias** taken from the account model's metadata (`Subject::new("account", 42, "web")`; `assign_to_model_ids([42, 81], "account", None)` in "Querying users and bulk assignment"). The query functions read the alias from the model.
- [RD] does not say whether the alias can be set to `App\Models\User`, or whether the package accepts a fully qualified class string. Until that is shown, assume the package would read and write `model_type = <alias of the LaraNAS User model>`, and would not see rows written with `App\Models\User` unless the alias is configured to that value.
- Consequence: adopting the package without aligning the alias leaves existing `model_has_roles` and `model_has_permissions` rows invisible to the package. Fix options: configure the alias of `User` to `App\Models\User` (if the model metadata allows it), or a data migration that rewrites `model_type`. A rewrite would break the Permission_Service, which hard-codes `MODEL_TYPE`, unless both change together.

### Guard `api` (Requirement 2.5)

- The package supports arbitrary guard names: `guard_name` partitions permissions and roles and "is not a session-guard selector" ("Roles and permissions"). `Subject::new(..., "api")` and `PermissionMiddleware::guard("api")` select the namespace ("Authenticated routes and policies").
- The default is `web` (`PERMISSION_GUARD`, "Configuration"). Existing rows use `api` ([PS] `GUARD`), so the application must pass `"api"` on every call or set `PERMISSION_GUARD=api`.
- "Subject guard and persisted model guard must agree": rows with `guard_name = 'api'` work only with an `api` subject.
- Verdict: supported, provided the guard is set explicitly.

### `model_has_roles.created_at` (Requirement 2.6)

- [RD] never mentions `created_at` on the pivot. Whether the package's inserts omit it is **not stated**.
- The column is declared `timestamp("created_at").use_current()` in [RS], so an insert that omits it gets the `CURRENT_TIMESTAMP` default (the Permission_Service already inserts this way in `assign_role`). An insert that names the column would also work. The risk is only in a package migration that creates the table itself: it would not create `created_at`, so the column must stay outside the package migration (we would not run that migration, see Recommendation).
- Verdict: expected valid because of the default; to be confirmed by one test insert through the package (`assign_role`) against a Postgres copy of the schema.
- `listFoldersOfUser` needs `created_at` ordering ([PS] `roles_with_created_at`). The package has no API that returns pivot `created_at`, so that ordering would stay a raw query.

### Teams (Requirement 2.7)

- The package supports teams (`PERMISSION_TEAMS`, default `false`; `Subject::for_team`; `create_role(name, guard, Some("17"))`; `query_team`), see "Install and connect the application" and "Roles and permissions".
- The existing LaraNAS schema has **no** `team_foreign_key` column (`team_id`) on `roles`, `model_has_permissions` or `model_has_roles` ([RS]).
- [RD] says "The package migration already includes team columns" and "Enable teams in configuration before migrating a new application". It does not say whether the columns exist when teams are off, whether queries reference `team_id` when teams are off, or whether `team_id` is nullable. If queries reference `team_id` regardless, the package fails against the current schema. This is **not stated** and is the main unknown behind "compatible with change".
- LaraNAS does not need teams: folder membership is encoded in role names (`Folder.3.admin`), not a team column.

### Cache behaviour (Requirement 2.8)

- "Cache and events": authorization reads the database on every check; "There are no cached user authorization decisions"; revocation takes effect on the next check.
- Only the **permission-name catalog** (`cached_permission_names(guard)`) is cached (key `spatie.permission.names`, TTL 86400 s, store from `PERMISSION_CACHE_STORE`). It is "an administrative listing" and must not be used for authorization.
- The Permission_Service writes directly to the tables ([PS] `ensure_permission`, `ensure_role`, `assign_role`, `give_permission_to_role`). Direct SQL or ORM edits leave the catalog stale until `forget_cached_permissions()`, `permission:cache-reset` or TTL expiry. Authorization checks made by the package remain correct, because they do not use the catalog.
- Events (`RoleAttached` and others) are off by default and are not emitted for direct SQL writes.
- Verdict: stale cache entries can appear only in the catalog listing, and only after Permission_Service writes. No authorization decision is affected.

### Tested database drivers (Requirement 2.9)

- [RD] ("Introduction", "Integration tests"): "Only SQLite is currently tested" and "Other database backends are not tested." The PostgreSQL and MySQL checks are compile-only ("These are compilation and dependency checks, not MySQL/PostgreSQL runtime tests").
- LaraNAS runs on Postgres (`Cargo.toml`: `laravel-rust` with feature `database-postgres`).
- **Risk flag: Postgres is absent from the tested list.** The package works with Postgres only on the strength of compilation, not runtime tests.

### Dotted role names such as `Folder.3.admin` (Requirement 2.10)

- [RD] has no statement about dots in role names.
- Role and permission arguments: "Integers are IDs; strings, including `"123"`, are names" ("Roles and permissions"). `Folder.3.admin` is not an integer, so it resolves as a name.
- Dots matter only in wildcard mode (`PERMISSION_WILDCARD`, default `false`): grants such as `articles.*.create,edit` are split on dots and commas, empty parts are invalid, and prefix grants imply descendants. With wildcard off, `Folder.3.read` is an ordinary name. With wildcard on, `Folder.3.read` would match `Folder.3.read.something` and a permission containing commas would be rejected.
- The `create_role` console command splits permission names on `|` ("Console commands"), which does not affect dots.
- Verdict: supported as plain names while wildcard stays off. Not verified by [RD] tests; add one test with `Folder.3.admin` before relying on it.

### Function mapping of the Permission_Service (Requirement 2.11)

| Function in [PS] | Package call [RD] | Notes |
|---|---|---|
| `FolderPermissions` struct, `all_true`, `from_csv` | no replacement | Value type of LaraNAS, not a database operation |
| `role_names(user_id)` | `registrar.user(Subject::new(<alias>, id, "api"))?.get_role_names()` | Method name not shown in [RD]; "Roles and permissions" shows `has_role`, `get_all_permissions`, `get_permission_names` only. **Unverified** |
| `roles_with_created_at(user_id)` | no replacement | The package returns roles without pivot `created_at` |
| `has_role(user_id, role)` | `user.has_role(role).await?` | Documented in "Roles and permissions"; unknown role returns false, same as [PS] |
| `has_permission(user_id, perm)` | `user.has_permission_to(...)` or `user.check_permission_to(...)` | `has_permission_to` errors for an unknown permission, `check_permission_to` returns false. [PS] returns false, so `check_permission_to` is the equivalent. Direct and inherited grants are both covered |
| `folder_permissions(user_id, folder_id)` | no replacement | Composition: admin bypass plus four checks; could call `user.has_role("admin")` and `check_permission_to` four times |
| `role_id_by_name(name)` | `registrar.find_role(name, "api", None).await?` | `find_role` appears in "Querying users and bulk assignment"; its return type is not shown. Returns an error or a role for unknown names: **unverified** |
| `permission_id_by_name(name)` | no replacement shown | [RD] shows `create_permission` and role lookup only, no `find_permission` |
| `ensure_role(name)` | `registrar.create_role(name, "api", None)` | `permission:create-role` is idempotent ("Console commands"); the idempotence of the library call is not stated |
| `ensure_permission(name)` | `registrar.create_permission(name, "api")` | Same note for idempotence |
| `give_permission_to_role(role_id, perm_id)` | `registrar.role(&role).await?.give_permission_to(&perm).await?` | "Roles and permissions" |
| `assign_role(user_id, role_name)` | `user.assign_role(&role)` | Requires an existing role: "Assignment still requires an existing role", so the `ensure_role` step stays |
| `remove_role(user_id, role_name)` | `user.sync_roles(...)` or role-side `remove_from_models(&[subject])` | There is no `remove_role` call in [RD] |
| `users_with_role(role_name)` | `registrar.query_role(&scope, &[role_name.into()], false, User::query())` | "Querying users and bulk assignment" |

Of the 13 async functions, six map to a documented call (`has_role`, `has_permission`, `give_permission_to_role`, `assign_role`, `ensure_role`, `ensure_permission`). Four map to calls whose signature or behaviour is not shown in the Reference_Doc (`role_names`, `role_id_by_name`, `remove_role`, `users_with_role`). Three have no replacement: `roles_with_created_at`, `permission_id_by_name` and `folder_permissions` (a LaraNAS composition that could be rebuilt from `has_role` and `check_permission_to`). The `FolderPermissions` type and its helpers also have no replacement.

### Corrective migration (Requirement 2.12)

Differences exist (`team_id` columns and keys, morph value, unverified indexes), so a corrective migration is proposed. It is a new file; `2024_07_18_205049_create_permission_tables.rs` stays unchanged:

`database/migrations/2026_12_04_000000_add_team_columns_to_permission_tables.rs`

Contents, only if the package source confirms they are required while teams are disabled:

- add nullable `team_id` (string, to match the package model) to `roles`, `model_has_permissions` and `model_has_roles`;
- replace the unique key on `roles` and the primary keys of the two pivot tables with versions that include `team_id`, using the names the package expects;
- keep `model_has_roles.created_at` and its default.

A second, separate file would be needed if the morph alias cannot be set to `App\Models\User`: `database/migrations/2026_12_04_000100_rewrite_permission_model_type.rs`. That rewrite also requires changing `MODEL_TYPE` in the Permission_Service in the same release, so it is not recommended.

Both names are later than the last existing migration (`2026_12_03_100000_create_refresh_tokens_table.rs`) and stay within Requirement 5.1 and 5.7.

### Framework version blocker (relates to Requirement 4.5)

[RD] states the package "uses `laravel-rust` 0.1.0" and its dependency line is `laravel = { package = "laravel-rust", version = "=0.1.0", ... }` ("Install and connect the application"). `Cargo.lock` pins `laravel-rust` 0.1.5. An exact `=0.1.0` requirement cannot resolve together with 0.1.5, so the package **cannot be added to `Cargo.toml` as it is**. This mismatch alone blocks adoption until the package publishes a release that accepts 0.1.5.

### Recommendation (Requirement 2.13)

**Keep the Permission_Service.**

Evidence:

1. The framework version conflict above (`=0.1.0` against locked 0.1.5) prevents adding the crate.
2. Postgres is not runtime-tested ("Only SQLite is currently tested").
3. The package schema is not documented in [RD], so the compatibility of every table beyond `role_has_permissions` and `permissions` is unverified.
4. The morph alias convention differs from the stored `App\Models\User`, so existing rows would not be found without extra configuration.
5. The package needs `team_id` columns that LaraNAS lacks.
6. Seven of the 13 Permission_Service functions have no replacement or only a partly documented one, and the `created_at` ordering has none.

Coexistence rule (Requirements 2.14 and 2.15): every existing permission check stays on the Permission_Service (`src/services/permissions.rs`). Only **new** permission checks may call laravel-permission-rust directly, and only after the version, Postgres, morph alias and `team_id` points above are resolved. New code that calls the package must pass guard `api` and must not write to the permission tables through any path other than the package or the Permission_Service, to keep a single writer per code path.

Re-evaluate to `adopt after change` when all of these hold: a release compatible with `laravel-rust` 0.1.5, a Postgres runtime test (CI or local), confirmation of the morph alias setting, and confirmation of the `team_id` requirement when teams are off.

> **Superseded.** The recommendation above, the version blocker and the coexistence rule describe the state before the package was pinned. The conclusion is now **Adopted**; see the next section. The analysis above is kept as the record of the original blockers.

### Conclusion update: Adopted (Requirements 16.1, 21.28, 21.41)

**Conclusion: Adopted.** `spatie-laravel-permission` is a dependency of LaraNAS and `src/services/permissions/mod.rs` calls it directly through `library.rs`. The `legacy` backend, the `Backend` switch and the `PERMISSIONS_BACKEND` variable have been removed (Task 17.2). Rollback now means restoring `legacy.rs` and the switch from git.

**Library version:** crates.io `spatie-laravel-permission` 0.1.3 (and `spatie-laravel-medialibrary` 0.1.6, used for thumbnail storage only), set by `version` in `Cargo.toml` and recorded in `Cargo.lock`. This replaces the earlier TanNhatCMS fork pinned at commit `3cbab6d`.

#### How each old blocker was removed

| Old blocker | How it was removed |
|---|---|
| `=0.1.0` framework pin could not resolve with locked `laravel-rust` 0.1.5 | The crate is taken from the git commit above instead of the 0.1.1 release. `cargo check --all-targets --locked` succeeds with `Cargo.lock` changed only in the `spatie-laravel-permission` entry. |
| PostgreSQL was not runtime-tested | The full test suite was run against PostgreSQL in both backend modes before `legacy` was removed (results below). |
| Package schema not documented | The schema was read from the library source at the pinned commit (`schema.rs`) instead of the Reference_Doc. With `teams = false` it creates `permissions`, `roles`, `role_has_permissions`, `model_has_roles` and `model_has_permissions`. |
| `team_id` columns missing | With `PERMISSION_TEAMS=false` the library creates no `team_id` column, so the LaraNAS schema needs none. Teams stay off (`PERMISSION_TEAMS=false`, wildcard off), and a configuration test asserts both. |
| Morph alias differed from the stored `App\Models\User` | `User` declares `#[model(morph = "App\\Models\\User")]`, so the library reads and writes the literal value LaraNAS already stores. Existing `model_has_roles` rows stay visible and no data rewrite is needed. |
| Guard `api` | The provider is configured with guard `api`; existing rows keep `guard_name = 'api'`. |
| `model_has_roles.created_at` unknown to the package | The library does not create this column. The new migration `2026_12_06_000200_add_created_at_to_model_has_roles_table` adds it (see below). |
| Functions with no replacement | The service keeps its public functions. The `library` backend implements them with library calls, except `roles_with_created_at` (see known gap). |

#### PostgreSQL test results (checkpoint 4)

| Run | Result |
|---|---|
| Legacy backend | 273 passed, 11 failed. All 11 failures were `pool timed out` under parallel load. Rerunning `seed` and `set_role` alone passed. |
| Library backend | 284 passed (162 + 122) across all 101 test files, 0 failed. |
| `cargo clippy --all-targets` | 0 warnings |
| Schema tests `permissions_schema`, `permissions_schema_sqlite_prop`, `permissions_old_schema`, `permissions_bigint` | passed in both modes |

#### Why the Requirement 16.1 exception was used

Requirement 16.1 forbids editing a migration that has already run. LaraNAS made one exception: the body of `database/migrations/2024_07_18_205049_create_permission_tables.rs` was edited, and the user confirmed it. The file name is unchanged. The reason is that the library's own migration is the only source of the five tables for a new install, and a second migration that creates the same tables would conflict with the first. No other existing migration was changed.

Because `schema` is a private module in crates.io `spatie-laravel-permission` 0.1.3, the actual call is `spatie_permission::migrate(tx)`, the public re-export of `schema::migrate`.

A new install gets index names and primary key names generated by the library. These differ from the hand-written ones (`model_has_roles_model_id_model_type_index`, `model_has_roles_role_model_type_primary` and the matching names on `model_has_permissions`). PostgreSQL ignores the builder's `.name(...)` on a primary key, and no code looks up an index or primary key by name, so the difference has no effect. Existing databases keep their old names.

#### Result of checking `Migrator::pending` (Requirement 21.41)

`laravel-rust-database` 0.2.0, `src/db/migrations.rs` around line 268: `Migrator::pending` reads `migration` from the `migrations` table and keeps the migrations whose names are not in that set. It compares migration names only. The `migrations` table has only `id`, `migration` and `batch`, so no checksum or content hash is stored. Editing the body of `2024_07_18_205049` is therefore not detected, and **existing databases do not re-run it**: their five tables keep the old schema, names and `created_at`. Property 65 tests this (`tests/permissions_p65_name_only_prop.rs`).

#### Change to `created_at`

The library migration does not create `model_has_roles.created_at`, which `listFoldersOfUser` ordering needs. Migration `2026_12_06_000200_add_created_at_to_model_has_roles_table` adds it with `use_current()` only when `has_column` reports it missing. A new install gets the column; an existing database already has it, so the migration does nothing and is recorded as run.

#### Known gap

`roles_with_created_at` on the library backend does not sort by assignment time. The library has no API that returns the pivot `created_at`, so the ordering by assignment time existed only in the legacy backend, which has since been removed.

## laravel-medialibrary-rust

Scope: Requirements 1.10 and 3.1 to 3.10.

### Sources

| Tag | Source |
|---|---|
| [MD] | `docs/spatie-rust/laravel-medialibrary-rust.md` (package `spatie-laravel-medialibrary` 0.1.2, retrieved 2026-12-03 with PowerShell `Invoke-WebRequest` because TinyFish was unavailable). Cited by page and section heading. |
| [FILES] | `database/migrations/2024_07_18_142328_create_files_table.rs`, `database/migrations/2024_08_22_104722_modify_files_name_nullable.rs` |
| [FOLDERS] | `database/migrations/2024_07_18_142327_create_folders_table.rs` |
| [JOBS] | `database/migrations/0001_01_01_000002_create_jobs_table.rs` (`laravel::queue::tables!()`) |
| [FS] | `src/config/filesystems.rs`, `src/services/storage.rs` |
| [PS] | `src/services/permissions.rs` (`MODEL_TYPE = "App\\Models\\User"`) |

The Reference_Doc was fetched successfully (status `fetched`), so this package is **verified** against its documentation, not "unverified" (Requirement 1.10 does not apply).

### Absence of a `media` table (Requirement 3.1)

- LaraNAS has no `media` table. The Migration_Set (`database/migrations`) contains `users`, cache, `jobs`, `personal_access_tokens`, `folders`, `files`, the five permission tables, `folder_shortcuts`, `file_shortcuts`, `jwt_blacklist` and `refresh_tokens`. No file creates `media` or `temporary_uploads`.
- The Reference_Project depends only on `spatie/laravel-permission` (see the Requirements introduction) and has no `media` migration either.

### Schema the package requires

[MD] states the tables but **not their columns, indexes or keys**. The only schema statements are:

- "The package creates `media` and `temporary_uploads`" ("Installation and setup", "Temporary uploads").
- The migrations ship inside the crate and run with the application's `migrate --force`; "consuming applications do not copy package migrations" ("Installation and setup").
- Queue tables: install the framework's `jobs` and `failed_jobs` migrations when using the database queue ("Installation and setup").
- Morph and column hints, all indirect:
  - A model gets its media owner from `HasMedia::media_owner`, and `library.register_model(&article)` and `register_collection(&your_model.kind, ...)` key collections on a model kind ("Installation and setup").
  - Collection names are strings (`"images"`, `"documents"`).
  - Rows have an integer `id` (`delete_media(i64::MAX)`), a revision that is compared on update (`Error::Conflict`), a UUID per original and custom properties as JSON ("Storage and delivery", "Temporary uploads").
  - `temporary_uploads` maps a session id, a UUID with a unique index, a media id and an epoch-second upload time ("Attaching and validation").
  - Native soft deletes are unavailable ("Storage and delivery").

| Item | Documented in [MD] | Status |
|---|---|---|
| Tables | `media`, `temporary_uploads` | documented |
| `media` columns (owner type, owner id, collection name, file name, disk, conversions disk, size, mime, order, custom properties, generated conversions, uuid, revision, timestamps) | not listed; only implied by the behaviours above | **unverified** |
| `media` indexes and keys | not stated | **unverified** |
| Morph keys | `HasMedia::media_owner` returns an owner; the column names of the morph pair are not stated | **unverified** |
| `temporary_uploads` unique index | UUID index ("retain a unique UUID index") | documented |
| `temporary_uploads` columns | session id, UUID, media id, upload time (epoch seconds) | documented (names not given) |
| Queue tables | `jobs`, `failed_jobs` | documented |

The exact `media` schema was later checked against the crate source (`spatie-laravel-medialibrary` 0.1.6 `migrations/`), see the Recommendation below.

### Comparison with `files` and `folders` (Requirement 3.2)

| Aspect | `files` [FILES] | `media` (package) | Overlap |
|---|---|---|---|
| Purpose | the user's file: one row per uploaded file, link or document | a derived asset attached to an owner model: original plus conversions, per collection | different roles |
| Name | `name` string, nullable, unique with `folder_id` | file name per media row (column not listed) | partial |
| Location | `path` string, nullable (`files/<name>` on the default disk) | path built by a `PathGenerator`; the original gets a UUID in a generated directory ("Storage and delivery") | **conflict**: two path schemes for the same bytes |
| Type | enum `link`, `document`, `image`, `video`, `audio`, `file` | detected MIME type | partial |
| Size | `size` **string**, default `"0"` | integer bytes | type differs |
| Folder | `folder_id` FK, cascade on delete | none; the owner is the grouping | no equivalent |
| User | `user_id` FK, cascade on delete | none stated | no equivalent |
| Soft deletes | `deleted_at` | "Native soft deletes are unavailable" | **conflict**: trashed files would need explicit owner deletion hooks |
| Timestamps | `created_at`, `updated_at` | timestamps (assumed) | same |

`folders` [FOLDERS] has no counterpart in `media`: it has `name`, `permission` CSV, a self FK `folder_id` and soft deletes. Folders never own media in the thumbnail use case.

Verdict on overlap: the models **overlap** on name, path, type and size. If a `media` row were created for every file, the bytes would exist twice (once under `files/<name>`, once under the package path) unless `preserving_original` and a custom path generator pointing at the existing object were configured ("Installation and setup": `library.add_media(...).preserving_original()`, `path_generator(...)`). Thumbnail generation does not need an original `media` row to store the file itself. The package has no documented way to register an existing disk object as an original without copying it. This is **not stated** in [MD].

### `model_type` the package would write (Requirement 3.3)

- [MD] never states the morph column values. The owner comes from `media_owner()`, and models are registered with `register_model(&article)` ("Installation and setup"). The owner value is derived from the model, so the package would write the model's own morph identifier for `App\Models\File` or its Rust equivalent.
- The laravel-permission-rust Reference_Doc uses a morph **alias** from the model's metadata (for example `account`), and the earlier analysis of that package left open whether it can be set to a class string.
- LaraNAS stores the literal `App\Models\User` in `model_has_roles.model_type` ([PS]). A `File` model has no morph value stored anywhere today, because `files` is not polymorphic.
- Consistency: **not established**. If both packages derive their morph value from the same model metadata, a `File` row would carry a `model_type` in the package's convention (alias style), not `App\Models\File`, and it would be consistent with permission-rust's alias convention but **not** with the literal stored in existing permission rows. This does not affect existing data, because no media rows exist yet. It needs one test that creates a media row for a `File` and reads `model_type` back.

### Storage layout fit (Requirement 3.4)

LaraNAS layout [FS]:

- `Filesystems::from_env` provides the default `local` and `public` disks, selected by `FILESYSTEM_DISK`; `s3` is registered again when `AWS_ENDPOINT`, `AWS_BUCKET` and `AWS_DEFAULT_REGION` are set (MinIO or RustFS, path-style).
- Files are stored under the fixed prefix `files/<unique name>` on the default disk through `laravel::storage::put`, read through `storage::read_stream` and `storage::get_with_limit` (64 MiB cap), and deleted through `storage::delete`.
- Downloads go through the signed `/view/{base64}` route, which prepends `files/`.

Package expectation ([MD], "Installation and setup"): named disks from the application's `config.filesystems`, `MEDIA_DISK` (default `public`) and optional `MEDIA_CONVERSIONS_DISK`; it generates its own path with a UUID per original and a separate path for each conversion.

Fit:

- **Disks**: the package uses the framework disks that [FS] already configures, so a conversions disk or the `public` disk can host thumbnails without new disk code. Local disks may not support signed URLs ("Storage and delivery"); `/view/{base64}` would not serve package paths without a new route.
- **Source object**: conversions read the original from the media row's disk and path. The LaraNAS original lives at `files/<name>` and is not a media row, so conversions cannot run against it unless the file is first added as media, which copies or moves it ("Storage and delivery": copy/move and `download` buffer at most the per-file limit, default 10 MiB, `MEDIA_MAX_FILE_SIZE`).
- **Limits**: the default input limit (10 MiB) is below LaraNAS's own cap for reads (64 MiB) and below the upload limit `UPLOAD_MAX_SIZE_MB`, so images between those limits would be rejected unless `MEDIA_MAX_FILE_SIZE` is raised. Raster transforms are capped at 32,768 px per axis, 64 million pixels and 256 MiB of decode memory.
- **External tools**: PDF thumbnails need Poppler, video frames need FFmpeg, advanced filters and animated images need ImageMagick 7 ("Requirements"). The LaraNAS deployment has none of these declared.
- **Verdict**: conversions can run against the framework's disk abstraction, but not against the existing `files/<name>` layout without ingesting each file as media (a second stored copy) or a custom path generator that maps onto existing objects. The second option is not documented.

### Queue needs against the `jobs` table (Requirement 3.5)

- Conversions and cleanup are queued by default (`QUEUE_CONVERSIONS_BY_DEFAULT=true`, queue name `media`, `MEDIA_QUEUE_CONNECTION` selects a connection or falls back to the application default) and run with `queue:work --queue=media` ("Setting up a queue").
- The package uses the framework's native queue and states it needs the `jobs` and `failed_jobs` migrations when the database queue is used ("Installation and setup").
- LaraNAS has a `jobs` migration [JOBS] through `laravel::queue::tables!()`. The Migration_Set has **no separate `failed_jobs` file**; whether the macro creates it is not visible from the file and must be checked.
- `Cargo.toml` enables the `redis` and `sqs` features of `laravel-rust`, so other queue drivers exist; the package works with any native queue connection through `MEDIA_QUEUE_CONNECTION`.
- Verdict: **the existing `jobs` queue table is sufficient** if the `database` queue connection is the one in use, with one extra worker process listening on the `media` queue. A different driver is not required. Delivery is not atomic: a crash between commit and push can lose a conversion job ("Transactions and retries"), so LaraNAS would need its own regeneration path.

### Supported database drivers (Requirement 3.6)

- [MD] ("Installation and setup"): the package enables the framework's backend-neutral `database` feature, and the application selects `database-sqlite`, `database-postgres` or `database-mysql` on its Laravel dependency; "SQLite above is an example, not a package requirement".
- [MD] ("Testing"): integration tests run on SQLite. CI "compiles PostgreSQL-only and MySQL-only consuming applications and checks their feature graphs exclude SQLite".
- Supported drivers: **SQLite, PostgreSQL, MySQL**. LaraNAS uses `database-postgres` in `Cargo.toml`.
- Postgres is present in the Reference_Doc's supported drivers, so no Postgres risk flag is recorded for this package (Requirement 3.10).

### Other blockers
- **Soft deletes**: native soft deletes are unavailable ("Storage and delivery"). Files in the trash keep their row and their media; every permanent delete must remove the media explicitly through `delete_owner`.
- **Second copy**: the package stores its own object under its own path scheme and has no documented way to adopt an existing object as an original. The user's original in `files/<name>` would be duplicated.
- **Dynamic disks**: LaraNAS registers Storage_Disks at runtime as `disk_<id>` in its own `StorageManager` (`src/services/disk_registry.rs`). The package resolves disks by name through `laravel::storage::disk`, which only knows the disks in the configuration, so originals on a `disk_<id>` cannot be referenced.
- **Size limit**: the input limit defaults to 10 MiB (`MEDIA_MAX_FILE_SIZE`, `Config::max_file_size`), below the 100 MiB upload limit of LaraNAS.
- **Upload flow**: package uploads (`temporary_uploads`) are tied to the web session and have no chunked or resumable transfer, while LaraNAS uploads use JWT bearer tokens and resumable upload sessions (Requirement 11).
### Recommendation (Requirement 3.7)
**Partially adopted: thumbnail storage only.**
Earlier blockers that no longer apply:
- The framework version: `spatie-laravel-medialibrary` 0.1.6 accepts `laravel-rust >=0.1.0, <1.0`, and `Cargo.lock` resolves it with `laravel-rust` 0.2.0.
- The undocumented schema: the crate source ships the migrations (`migrations/2026_11_30_000000_create_media_table.rs`: `id`, `owner_kind`, `owner_id`, `collection_name`, `revision`, JSON `data`, index on `owner_kind, owner_id, collection_name`; `migrations/2026_12_01_000001_create_temporary_uploads.rs`: `id`, `session_id`, unique nullable `uuid`, `media_id`, `uploaded_at`). The provider registers them, and the Rust migrator runs pending migrations by name, so they also run on a database that already ran later LaraNAS migrations.
How LaraNAS uses it:
1. `src/app.rs` registers `spatie_medialibrary::service_provider()` and replaces the library singleton with one that registers the collection `thumbnail` (single file) for the `File` kind and stores objects under `media/`.
2. `File` implements `HasMedia`; its owner key is `i64::try_from(file.id)`.
3. `ThumbnailService::generate` still makes the PNG with the `image` crate and stores it with `add_media_from_bytes(..).to_media_collection("thumbnail", Some(<FILESYSTEM_DISK>))`. The thumbnail route reads it through `MediaLibrary::download` and falls back to a legacy `thumbnails/{id}.png` object.
4. Every permanent delete (file, folder tree, trash purge, user deletion) calls `delete_owner` inside its transaction; the package's cleanup job removes the object after commit, on queue `MEDIA_QUEUE` (default `default`).
Originals stay in `files` and are not adopted, for the reasons in "Other blockers".## Baseline for the remaining ten packages

Scope: Requirements 1.10 and 4.1 to 4.5. Each package has its own section below. All ten Reference_Docs were fetched (status `fetched` in `docs/spatie-rust/README.md`), so none is "unverified" as a whole.

### Shared facts

| Item | Value |
|---|---|
| `Cargo.toml` | `laravel-rust = { version = "0.1", features = ["database-postgres", "redis", "s3", "sqs"] }` |
| `Cargo.lock` | `laravel-rust` 0.1.5 (all `laravel-rust-*` crates 0.1.5) |
| LaraNAS driver | Postgres (`DB_CONNECTION=postgres` in `.env.example`) |
| Existing tables (from `database/migrations`) | `users`, `sessions`, `cache`, `cache_locks`, `jobs`, `failed_jobs`, `personal_access_tokens`, `folders`, `files`, `permissions`, `roles`, `model_has_permissions`, `model_has_roles`, `role_has_permissions`, `folder_shortcuts`, `file_shortcuts`, `jwt_blacklist`, `refresh_tokens`. `cache`, `cache_locks`, `jobs` and `failed_jobs` come from `laravel::cache::tables!()` and `laravel::queue::tables!()`; their exact names follow the `.env.example` defaults and are not listed in the migration source. |

Version rule used below: a package is `blocked` when its Reference_Doc requires `laravel-rust` 0.1.0 (most of them as the exact requirement `=0.1.0`) while `Cargo.lock` pins 0.1.5. Cargo cannot resolve `=0.1.0` together with 0.1.5, so the crate cannot be added to `Cargo.toml`. Packages that do not depend on `laravel-rust` are not affected.

Source tags: [RD] is the package's file in `docs/spatie-rust/`. Section names refer to headings of that file.

## laravel-activitylog-rust

| Item | Finding |
|---|---|
| Package and version | `spatie-laravel-activitylog` 0.1.1 [`docs/spatie-rust/laravel-activitylog-rust.md`] |
| Required `laravel` crate | `laravel = { package = "laravel-rust", version = "=0.1.0", default-features = false, features = ["database-sqlite"] }` ("Installation and setup") |
| Cargo.toml / Cargo.lock | `0.1` / 0.1.5 |
| Version verdict | **`blocked`**: exact `=0.1.0` cannot resolve with 0.1.5 |
| Drivers | Select `database-sqlite`, `database-mysql` or `database-postgres` on the application's Laravel dependency. Runtime tests use SQLite only; PostgreSQL and MySQL are compile-only checks ("MySQL/PostgreSQL runtime behavior is not tested here"). **Risk flag: Postgres has no runtime test.** LaraNAS already selects `database-postgres`. |
| Tables created | `activity_log` (default name). `Config.table_name` and `Config.database_connection` select another table or connection; the application then creates that schema itself. |
| Name collision | None. No file in `database/migrations` creates `activity_log` or a table with that name. |
| Existing-table caution | [RD] says not to run the create-table migration over an existing table ("Back up existing tables before importing data"). Not relevant today because the table is absent. |

**Columns:** [RD] does not list the columns of `activity_log`. It says properties and changes are JSON, timestamps use `laravel::time::Timestamp`, and "Polymorphic IDs are text, including integer IDs, UUIDs, ULIDs and string IDs such as `007`". The full column list, indexes and keys are therefore **unverified** and must be read from the crate's bundled migration before task 4.3 adjusts the `activity_log` shape (Requirement 4.1 note in the task).

**`subject_type` / `causer_type` values:** [RD] never prints values for `subject_type` or `causer_type`, and the strings do not appear in the document. What it does say:
- Subject and causer are polymorphic, with ID columns stored as text (so `files.id` and `users.id` integers are stored as text such as `"42"`).
- Observers are registered per model (`observe_with_model::<Subject, Audit>`), and a causer is set with `with_causer(actor, future)`.
- The type string is not documented, so it is expected to come from the model's morph identity, in the same way as laravel-permission-rust (a model alias, not the PHP class string). LaraNAS stores `App\Models\User` for permission rows ([PS] `MODEL_TYPE` in `src/services/permissions.rs`). Whether `causer_type` would match that literal is **not stated**; treat it as an alias until a test row is read back. Planned values for LaraNAS would be one per model kind: the `User` model for the causer, and `File` or `Folder` models for subjects. This is an assumption, not a fact from [RD].

**Can `activity_log` be created by a Migration_Set file?** Yes, with two ways, both stated in [RD] ("Installation and setup"):
1. Register the package provider; it adds the bundled migration to the normal migrator, and `migrate` records it in `migrations`.
2. Add `spatie_activitylog::migrations()` to the application's own migration set. The text says "Do not register it twice", so choose one way.

A hand-written LaraNAS file under `database/migrations` (in the style of `0001_01_01_000000_create_users_table.rs`) can also create the table, because [RD] allows an application-owned schema when `Config.table_name` or the connection is customized. That route needs the column list, which is unverified. The package's `build.rs` watches `database/migrations` of the package itself, so an application file needs no build script. Migration names must stay unique across the application and the package.

**Verdict for this section:** `blocked` (version). A hand-written `activity_log` migration is possible but depends on the unverified schema.
**Conclusion update: partially adopted: write path only** (crates.io `spatie-laravel-activitylog` 0.2.4).
- The `=0.1.0` blocker is gone: 0.2.4 requires `laravel-rust >=0.1.0, <1.0`. `Cargo.lock` keeps a single `laravel-rust` 0.2.0; the only other change is `serde_json` 1.0.154 to 1.0.157.
- Write path: `ActivityLogService::insert_row` logs through `ActivityLog` (`in_log("drive")`, `ModelRef::new` with the unchanged LaraNAS morph strings, `description` = `event` = action). The provider is registered with `.without_migrations()`, so the bundled migration never runs. The LaraNAS migration owns the table; forward-only migration `2026_12_10_000600_add_event_and_attribute_changes_to_activity_log` adds the nullable `event` and `attribute_changes` columns the library writes.
- `activitylog:clean` is available; `clean_after_days` = 3650 and `default_log_name` = `drive` (set in `src/app.rs`).
- Read side kept on LaraNAS SQL: `ActivityQuery` has no descending order, date range, description filter or join to `users`.
- PostgreSQL is still not covered by the package's own tests (SQLite only); LaraNAS tests cover the write path on SQLite and the full suite runs on PostgreSQL.
- Behavior difference: a record without properties now stores `[]` in `properties` (the library writes empty JSON as a list) where it used to store NULL.

## laravel-responsecache-rust

| Item | Finding |
|---|---|
| Package and version | `spatie-laravel-responsecache` 0.1.1 [`docs/spatie-rust/laravel-responsecache-rust.md`] |
| Required `laravel` crate | `version = "=0.1.0"`, features `database-sqlite`, default features off ("Installation and setup") |
| Cargo.toml / Cargo.lock | `0.1` / 0.1.5 |
| Version verdict | **`blocked`** |
| Drivers | Uses `laravel::cache::store(name)`; it does not create its own cache. Tests run on SQLite; key-length regression tests run on MySQL 8.4 and MariaDB 11.8 with the database cache store. Postgres is **not mentioned** as tested. LaraNAS uses `CACHE_STORE=database`, so the `cache` table is the backing store. |
| Tables created | None. For the database cache store the application creates the framework tables with `laravel::cache::tables!()` ("Installation and setup"). |
| Name collision | None. LaraNAS already has these tables through `0001_01_01_000001_create_cache_table.rs`, which calls `laravel::cache::tables!()`. |
| Notes | The package states "Put authorization and other hit-time policies outside the cache". LaraNAS authenticates per request with JWT and permissions, so caching authenticated responses is unsafe without a profile that excludes them. The middleware needs the native web group for sessions and CSRF. Primary keys are `VARCHAR(255)`; key-length limits apply. |

**Verdict for this section:** `blocked` (version).

## laravel-package-tools-rust

| Item | Finding |
|---|---|
| Package and version | `spatie-laravel-package-tools` 0.1.2 [`docs/spatie-rust/laravel-package-tools-rust.md`] |
| Required `laravel` crate | `laravel = { package = "laravel-rust", version = "=0.1.0", default-features = false }` ("Installation and setup") |
| Cargo.toml / Cargo.lock | `0.1` / 0.1.5 |
| Version verdict | **`blocked`** |
| Drivers | None of its own. `.migrations(...)` needs the `database` feature and a driver selected on the application's `laravel` dependency; the `sqlite` feature selects SQLite for tests. Postgres works through the application's dependency; its runtime behaviour is not tested in [RD]. |
| Tables created | None. It is a toolkit for authors of packages (providers, commands, migrations, views, assets). |
| Name collision | None. Migrations registered through `laravel::db::migrations!("migrations")` need names unique across all packages and the application ("Migrations"). |
| Notes | LaraNAS is an application, not a package. A direct dependency is only useful if LaraNAS code is split into a reusable crate, which no requirement asks for. The spatie packages above already depend on it internally, and that dependency carries the same `=0.1.0` pin. |

**Verdict for this section:** `blocked` (version); no LaraNAS item needs it.

## laravel-query-builder-rust

| Item | Finding |
|---|---|
| Package and version | `spatie-laravel-query-builder` 0.1.0 [`docs/spatie-rust/laravel-query-builder-rust.md`] |
| Required `laravel` crate | `laravel = { package = "laravel-rust", version = "=0.1.0", default-features = false, features = ["database-sqlite"] }` ("Installation and setup") |
| Cargo.toml / Cargo.lock | `0.1` / 0.1.5 |
| Version verdict | **`blocked`** |
| Drivers | "Tests execute against SQLite. Other database drivers are not tested by this package." The package enables the database API without selecting a driver; choose `database-postgres` on the application's dependency. **Risk flag: Postgres is not tested.** |
| Tables created | None. It builds queries over the application's own tables. |
| Name collision | None. |
| Notes | It would filter, sort and include relations for list endpoints such as the file search. The existing handlers use `db::table(...)` and `col(...)` directly. |

**Verdict for this section:** `blocked` (version).

## laravel-suspicious-login-rust

| Item | Finding |
|---|---|
| Package and version | `spatie-laravel-suspicious-login` 0.1.1 [`docs/spatie-rust/laravel-suspicious-login-rust.md`] |
| Required `laravel` crate | `laravel-rust =0.1.0` ("Installation and setup") |
| Cargo.toml / Cargo.lock | `0.1` / 0.1.5 |
| Version verdict | **`blocked`** |
| Drivers | `sqlite`, `mysql` or `postgres` feature selects the driver; none is on by default. Dependency example uses `features = ["mysql"]`. A `postgres` feature exists. Runtime tests use isolated SQLite; the all-feature check "does not prove MySQL/PostgreSQL runtime behavior". **Risk flag: Postgres is compile-only.** |
| Tables created | `suspicious_login_attempts`, created by an **application-owned** migration that calls `spatie_suspicious_login::migrate(tx)` ("Provider and migration"). The provider never creates tables. A custom table is possible with `migrate_table(tx, "custom_table")`. Columns stated: account identifiers (`user_type`, `user_id`, `identifier`), success and blocked flags, `observed_at` as Unix seconds (indexed), and the serialized observation in JSON `data`. |
| Name collision | None. No existing table is named `suspicious_login_attempts`. The `user_type` / `user_id` pair is polymorphic and would not collide with `users`. |
| Notes | The package needs `LoginUser::suspicious_login_email` on the account model; LaraNAS users have no email column (`users` has `name`, `username`, `password`), so every user would return `None` and no warning mail would be sent. Mail also needs a mail configuration that LaraNAS does not have in its migrations. |

**Verdict for this section:** `blocked` (version).

## laravel-missing-page-redirector-rust

| Item | Finding |
|---|---|
| Package and version | `spatie-laravel-missing-page-redirector` 0.1.1 [`docs/spatie-rust/laravel-missing-page-redirector-rust.md`] |
| Required `laravel` crate | `laravel = { package = "laravel-rust", version = "=0.1.0", default-features = false }` ("Installation and setup") |
| Cargo.toml / Cargo.lock | `0.1` / 0.1.5 |
| Version verdict | **`blocked`** |
| Drivers | None needed. "No database schema or container binding is required" for a `Redirector` implementation; rules default to an empty ordered set configured in code. |
| Tables created | None |
| Name collision | None |
| Notes | LaraNAS routes are `/api/v1/...` JSON endpoints plus `/view/{path}`; a 404 redirect layer has no matching roadmap item. |

**Verdict for this section:** `blocked` (version).

## laravel-health-rust

| Item | Finding |
|---|---|
| Package and version | `spatie-laravel-health` 0.1.2 [`docs/spatie-rust/laravel-health-rust.md`] |
| Required `laravel` crate | "depends on `laravel-rust` 0.1.0" ("Installation and setup"). The exact `=` operator is not printed for this package, so whether a 0.1.x range would resolve is not stated. |
| Cargo.toml / Cargo.lock | `0.1` / 0.1.5 |
| Version verdict | **`blocked`**: the document names 0.1.0 and `Cargo.lock` has 0.1.5. Re-check the crate's `Cargo.toml` to see whether the requirement is a caret range; if it is, the status changes to compatible. |
| Drivers | `features = ["database-postgres"]` is the example in "Installation and setup". Not enabled by default. Tests exercise real SQLite history; the live-service test needs disposable Redis, MySQL and PostgreSQL databases (`HEALTH_TEST_POSTGRES`). The Postgres client (`service-clients` feature) is tested for diagnostics only. History-store runtime tests on Postgres are **not stated**. |
| Tables created | `health_history` on the default database, created by the package migration after the provider is registered and `migrate` runs. Custom models need their own migrations. It does not create cache or queue tables ("The package does not create framework-owned tables"). |
| Name collision | None. No `health_history` in `database/migrations`. Cache and queue tables exist already (`laravel::cache::tables!()`, `laravel::queue::tables!()`). |
| Notes | The live-service test creates a `health_fixture` table. Never run it against the production database. The HTML dashboard needs an HTML engine (`laravel-rust/minijinja`), which LaraNAS does not enable. JSON endpoints and commands do not need an engine. |

**Verdict for this section:** `blocked` (version, to be confirmed).

## image-optimizer-rust

| Item | Finding |
|---|---|
| Package and version | `spatie-image-optimizer` 1.0.3 [`docs/spatie-rust/image-optimizer-rust.md`] |
| Required `laravel` crate | None. It is a plain crate: `spatie-image-optimizer = "1.0.3"`, Rust 1.89 or newer ("Installation and setup"). |
| Cargo.toml / Cargo.lock | Not applicable. `rust-version = "1.99"` in `Cargo.toml` satisfies 1.89. |
| Version verdict | compatible (no `laravel-rust` dependency) |
| Drivers | None. No database. |
| Tables created | None |
| Name collision | None |
| Notes | It runs external encoder programs (for example `avifenc`/`avifdec` for AVIF, SVGO via Node) that must be on `PATH` or set with `set_binary_path`; the LaraNAS deployment does not install them. It works on a private temporary copy beside the destination, so the destination directory must be local and writable. LaraNAS files live on `local` or S3 disks (`src/config/filesystems.rs`), so an S3 object must be downloaded to a local path first. |

**Verdict for this section:** compatible; needs encoder binaries in the deployment.

## url-signer-rust

| Item | Finding |
|---|---|
| Package and version | `spatie-url-signer`, version not stated in [RD] [`docs/spatie-rust/url-signer-rust.md`] |
| Required `laravel` crate | None. `cargo add spatie-url-signer`, Rust 1.89 or newer ("Installation and setup"). "The crate runs without external programs or services." |
| Cargo.toml / Cargo.lock | Not applicable |
| Version verdict | compatible (no `laravel-rust` dependency) |
| Drivers | None |
| Tables created | None |
| Name collision | None |

**Does it validate the LaraNAS `/view/{base64}` URLs? No.**

How LaraNAS issues them:
- `src/http/handlers/files.rs` (around line 396) encodes the basename with `base64::engine::general_purpose::STANDARD` and calls `storage_service::temporary_file_url(&encoded, exp_minutes)`.
- `src/services/storage.rs` (`temporary_file_url`) calls `laravel::url::temporary_signed_route(files::view_file, minutes, encoded_path)`.
- The route is `route.get("/view/{path}", files::view_file)` in `src/routes/web.rs`. The handler `view_file` calls `request.has_valid_signature()`, returns 401 on failure, then decodes `{path}` from standard base64 and prepends `files/`.

How the framework signs (`laravel-rust-http` 0.1.5, `src/routing/signed.rs`):
- Query parameters are `expires` (Unix seconds) and `signature`, the same names the package uses by default.
- The signature is `hmac::sign(key, [payload(origin, path, query)])` with the application's `APP_KEY` (current and previous keys are accepted). The payload covers the origin (scheme and host), path and query string.

How `spatie-url-signer` signs ([RD] "Usage", "URL normalization and shared links"):
- Hex HMAC-SHA256 over `url::expiration`, using the signer's own key (`Sha256UrlSigner::new("key")`), with the URL text before `?` unchanged and the query re-built (duplicate keys collapsed, spaces to `+`, dots in names to underscores).
- The signer's key is not `APP_KEY`, and the framework's payload is built from origin, path and query rather than from `url::expiration`. A URL issued by `temporary_signed_route` therefore does not validate with `Sha256UrlSigner`, and the reverse also fails. Identical byte-level payloads were not compared, since the framework's `payload` function and encoding were not read; the key and payload design differ in any case, so the answer is **no** unless a test shows otherwise.
- Base64 standard alphabet in the path can contain `/`, `+` and `=`. The route parameter is the single segment `{path}`; `/` in that segment is not expected because the value is a basename encoding. [RD] says only that the URL text before `?` is signed unchanged, so base64 in the path is not an obstacle.

Conclusion: LaraNAS already signs and validates `/view/{base64}` with the framework (`temporary_signed_route` and `has_valid_signature`), so the package adds nothing for that route. It would be useful only for a **new** link family that must interoperate with the PHP `spatie/url-signer` (share links, requirement 5 and later), and then both sides need the same key and normalization settings ([RD] "URL normalization and shared links").

**Verdict for this section:** compatible, but not needed for `/view/{base64}`.

## temporary-directory-rust

| Item | Finding |
|---|---|
| Package and version | `spatie-temporary-directory` `1` (dependency `spatie-temporary-directory = "1"`); version of the document not stated [`docs/spatie-rust/temporary-directory-rust.md`] |
| Required `laravel` crate | None. Rust 1.89 or newer; "No PHP runtime or external programs are required" ("Installation and setup") |
| Cargo.toml / Cargo.lock | Not applicable |
| Version verdict | compatible (no `laravel-rust` dependency) |
| Drivers | None |
| Tables created | None |
| Name collision | None |
| Notes | Generated names "avoid ordinary collisions but are not cryptographically unpredictable", so do not use them where the name must be secret. `empty()` is destructive and not atomic. `Cargo.toml` already uses `tokio` with `fs`; the crate is synchronous, so file work inside async handlers should run in a blocking task. |

**Verdict for this section:** compatible.

## Version verdicts of the remaining ten packages (Requirement 4.5)

| Package | Needs `laravel-rust` | Locked | Verdict |
|---|---|---|---|
| laravel-activitylog-rust | `=0.1.0` | 0.1.5 | `blocked` |
| laravel-responsecache-rust | `=0.1.0` | 0.1.5 | `blocked` |
| laravel-package-tools-rust | `=0.1.0` | 0.1.5 | `blocked` |
| laravel-query-builder-rust | `=0.1.0` | 0.1.5 | `blocked` |
| laravel-suspicious-login-rust | `=0.1.0` | 0.1.5 | `blocked` |
| laravel-missing-page-redirector-rust | `=0.1.0` | 0.1.5 | `blocked` |
| laravel-health-rust | 0.1.0 (operator not shown) | 0.1.5 | `blocked` (confirm in crate manifest) |
| image-optimizer-rust | none | n/a | compatible |
| url-signer-rust | none | n/a | compatible |
| temporary-directory-rust | none | n/a | compatible |

## Summary of all twelve packages (Requirement 4.6)

Each row gives the verdict of the package's own section and the roadmap item it affects. Roadmap items are the Requirement numbers 5 to 14 of the spec: 5 migrations, 6 share links and file permissions, 7 file versions, 8 storage quota, 9 Starred, Recent, Shared with me and trash purge, 10 thumbnails and preview, 11 chunked and folder upload, 12 comments and activity log, 13 advanced search and admin dashboard, 14 shared drives and file requests. "None" means no item from Requirement 5 to 14 uses the package.

| # | Package | Verdict | Reason | Affected roadmap item |
|---|---|---|---|---|
| 1 | laravel-permission-rust | `Adopted` (crates.io `spatie-laravel-permission` 0.1.3; was `keep the Permission_Service`) | Blockers removed, see "Conclusion update: Adopted" in the laravel-permission-rust section | Requirement 6 (file permissions); Requirement 14 (shared drive roles) |
| 2 | laravel-medialibrary-rust | `partially adopted: thumbnail storage only` (crates.io `spatie-laravel-medialibrary` 0.1.6) | Originals not adopted: second stored copy of each file, no native soft deletes, dynamic `disk_<id>` disks not resolvable by name, 10 MiB input limit, session-bound uploads without chunk/resume | Requirement 10 (thumbnails, criterion 10.7) |
| 3 | laravel-activitylog-rust | `partially adopted: write path only` (crates.io `spatie-laravel-activitylog` 0.2.4) | `=0.1.0` blocker gone; Postgres not covered upstream; read side kept because `ActivityQuery` lacks desc order, date range, description filter and join | Requirement 12 (activity log); Requirement 13 (audit log in the admin dashboard) |
| 4 | laravel-responsecache-rust | `blocked` (version) | `=0.1.0` against 0.1.5 | None |
| 5 | laravel-package-tools-rust | `blocked` (version) | `=0.1.0` against 0.1.5; no LaraNAS item needs it | None |
| 6 | laravel-query-builder-rust | `blocked` (version) | `=0.1.0` against 0.1.5 | Requirement 13 (filters and sorting) |
| 7 | laravel-suspicious-login-rust | `blocked` (version) | `=0.1.0` against 0.1.5 | Requirement 13 (admin dashboard, unusual logins) |
| 8 | laravel-missing-page-redirector-rust | `blocked` (version) | `=0.1.0` against 0.1.5; no matching roadmap item | None |
| 9 | laravel-health-rust | `blocked` (version, to be confirmed in the crate manifest) | Document names 0.1.0, `Cargo.lock` has 0.1.5; operator not shown | Requirement 13 (admin dashboard); Requirement 8 (disk space next to the quota meter) |
| 10 | image-optimizer-rust | compatible | No `laravel-rust` dependency; needs encoder binaries in the deployment | Requirement 10 (optimising images next to thumbnails) |
| 11 | url-signer-rust | compatible, not needed for `/view/{base64}` | Does not validate the URLs LaraNAS already issues; only useful for a new link family | Requirement 6 (share links) |
| 12 | temporary-directory-rust | compatible | No `laravel-rust` dependency, no tables | Requirement 11 (temporary directory for upload parts) |

Totals: one package is `Adopted` (row 1), eight are `blocked` by the framework version or replaced by an in-house build (rows 2 to 9), and three are compatible (rows 10 to 12). Three packages affect no roadmap item (rows 4, 5 and 8). No Spatie Rust crate is added to `Cargo.toml` by this report.
