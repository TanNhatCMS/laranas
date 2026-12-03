# laravel-permission-rust

- Source URL: https://spatie.be/docs/laravel-permission-rust
- Retrieval date: 2026-12-03
- Version: 0.1.1
- Fetch tool: PowerShell Invoke-WebRequest (TinyFish unavailable); HTML content converted to Markdown

---

## Introduction

Source: https://spatie.be/docs/laravel-permission-rust/v1/introduction

This package stores roles and permissions using Laravel's native models and database.
A permission names an ability such as `edit articles`. A role groups permissions so you can
assign them together. Users can also receive permissions directly.

Start with [installation](installation-laravel), then [assign and check permissions](basic-usage).
The [authorization guide](authorization) connects these checks to authenticated routes and
typed policies. [Console commands](commands), [user queries and bulk assignment](querying-users),
and [custom models and IDs](models-and-ids) cover administrative and application-specific usage.

Authorization reads persisted grants on each check. See [cache and events](cache-and-events)
for transaction behavior and [integration tests](testing) for the tested database and HTTP setup.

The package uses `laravel-rust` 0.1.0 and Rust 1.99+. Install
[`spatie-laravel-permission` 0.1.1 from crates.io](https://crates.io/crates/spatie-laravel-permission).
Only SQLite is currently tested.

---

## Install and connect the application

Source: https://spatie.be/docs/laravel-permission-rust/v1/installation-laravel

Install version 0.1.1 from crates.io and follow the migration setup in the [README](https://github.com/spatie/laravel-permission-rust/blob/main/README.md).
Rust 1.99+ is required by the framework.

```
[dependencies]
spatie-laravel-permission = "0.1.1"
laravel = { package = "laravel-rust", version = "=0.1.0", default-features = false, features = ["database-sqlite"] }
```

The package enables only Laravel's backend-neutral `database` feature. Select
`database-sqlite`, `database-mysql` or `database-postgres` on your application's Laravel
dependency. Enable `inertia` or `minijinja` there only when your application needs them.
When upgrading from 0.1.0 to 0.1.1, explicitly select your database driver and any UI features you
previously received transitively. Authentication and model customization are unchanged.
This patch release changes default features; review these selections before updating.

Your account model must implement Laravel's `Model` and `Authenticatable`. Use the framework
derive and real provider. This is the same setup the integration tests use:

```
use laravel::{Application, auth::{Authenticatable, RememberToken}, hash::PasswordHash, model::{self, model}};
use spatie_permission::{PermissionConfig, Role, service_provider};

#[model(table = "accounts")]
#[derive(Authenticatable)]
pub struct Account {
    pub id: i64,
    pub email: String,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option,
}

let app = Application::configure()
    .with_providers(|providers| { providers.add(service_provider::()); })
    .with_config(|config, _| {
        let mut permissions = config.section::().clone();
        permissions.teams = true;
        config.set(permissions);
    })
    .with_auth(|auth, _| { auth.session::>(); })
    .create();
```

Create your `accounts` table in its own registered migration, with an ID, unique email,
password and remember token. Configure the SQLite connection with `DB_CONNECTION=sqlite` and
`DATABASE_URL=sqlite://app.sqlite?mode=rwc`. Real web routes need `APP_KEY` for encrypted cookies.
The framework's `.for_testing(...)` generates a test key; it is not a production key.

The package does not own the application or open a parallel database connection. Every query
uses Laravel's current application context and its ambient transaction. Outside HTTP, use
`app.scope(async || { ... })`. Register the permission migration once; it is not run by the
registrar's constructor.

The default models use integer role and permission keys. For application-owned models, UUIDs,
ULIDs, custom columns or timestamps, see [custom models and IDs](models-and-ids). Use the same
model selection for the registrar, migration, commands and middleware.

### Configuration

The provider reads `PermissionConfig` through Laravel's `Env` parser. Invalid booleans or
durations fail application startup. Application `.with_config` callbacks run after provider
defaults; application `.with_services` bindings may replace `Registrar<Role>` entirely.

- `PERMISSION_GUARD`: default namespace, `web`.

- `PERMISSION_TEAMS`: enable team contexts, `false`.

- `PERMISSION_WILDCARD`: enable wildcard checks, `false`.

- `PERMISSION_EVENTS`: dispatch assignment events, `false`.

- `PERMISSION_DISPLAY_PERMISSION` and `PERMISSION_DISPLAY_ROLE`: include required names in
middleware denials, both `false` to avoid disclosing application abilities.

- `PERMISSION_CACHE_KEY`: permission-name catalog key, `spatie.permission.names`.

- `PERMISSION_CACHE_SECONDS`: catalog TTL in seconds, `86400`.

- `PERMISSION_CACHE_STORE`: named Laravel cache store, unset or `default` uses the application default.

Select models with provider generics and native model traits, not runtime class-name strings.
Set `PermissionConfig::wildcard` to an `Arc<dyn Wildcard>` for custom interpretation.
The provider does not create a user model, register authentication, run migrations or install
middleware implicitly. Use one selected registrar type consistently throughout the application.

---

## Roles and permissions

Source: https://spatie.be/docs/laravel-permission-rust/v1/basic-usage

```
use spatie_permission::{Identifier, PermissionConfig, PermissionRegistrar, Subject};

let registrar = PermissionRegistrar::new(PermissionConfig { teams: true, ..Default::default() })?;
let edit = registrar.create_permission("edit articles", "web").await?;
let writer = registrar.create_role("writer", "web", Some("17")).await?;
registrar.role(&writer).await?.give_permission_to(&edit).await?;

let user = registrar.user(Subject::new("account", 42, "web").for_team(17))?;
user.assign_role(&writer).await?;
user.give_permission_to(&edit).await?;
assert!(user.has_role("writer").await?);
assert!(user.has_permission_to(&edit).await?);
assert!(user.has_all_permissions(["edit articles"]).await?);
assert_eq!(user.get_all_permissions().await?.len(), 1);

user.revoke_permission_to(&edit).await?;
assert!(user.has_permission_to(&edit).await?); // Still inherited from writer.
registrar.role(&writer).await?.revoke_permission_to(&edit).await?;
assert!(!user.has_permission_to(&edit).await?);
user.sync_roles(Vec::::new()).await?;
```

- Role/Permission arguments are reloaded. Integers are IDs; strings, including `"123"`, are names.

- An unknown permission errors in `has_permission_to`; `check_permission_to` returns false only
for that missing-permission case. It does not swallow database errors.

- Sync resolves every input before changing assignments and runs in a native transaction/savepoint.

- Empty any-checks return false, empty all-checks return true, and exact-role checks compare
distinct role identities without depending on input order.

Unknown role names return false from role predicates. Assignment still requires an existing role.
`get_permission_names`, `has_any_direct_permission` and `has_all_direct_permissions` inspect direct
grants only; they never include inherited permissions. `registrar.role(&writer).await?` also has
`has_permission_to`, `has_any_permission` and `has_all_permissions`, including wildcard checks.
Convenience methods on the supplied `Role` resolve the application's configured registrar;
use `registrar.role` when working with an explicit registrar or custom model set.

Guards partition permissions and roles. `guard_name` is not a session-guard selector. Subject
guard and persisted model guard must agree. Teams must be enabled in `PermissionConfig` before
using `for_team`. Global roles have an empty `team_id`; team-specific roles are visible only in
that team, and assignments of global roles are still scoped to the user's current team. When
both share a name, lookup prefers the team-specific role. An explicit empty team ID is invalid.
The application must validate team membership before constructing the context.

Set `enable_wildcard_permission: true` to use grants such as `articles.*.create,edit`. They match
`articles.17.edit` but not `articles.17.delete`. Prefix grants imply descendants. Requested names
need not have a separate row in wildcard mode. Empty dot/comma parts are invalid.
Custom interpreters implement `Wildcard` and are selected with `PermissionConfig::wildcard`.

Use native model relations for inverse role-permission queries and eager loading, for example
`writer.permissions().query().get().await?` or `permission.roles().query().get().await?`. Native
relation writes are lower-level operations; use the package helpers when guard validation is
needed. Application transactions can combine account changes and package calls using
`laravel::db::transaction(async |_| { ... })`.

---

## Authenticated routes and policies

Source: https://spatie.be/docs/laravel-permission-rust/v1/authorization

Use Laravel's real `routing.web`, session provider and `Authenticate` middleware. The package
middleware asks the request for its authenticated model; it does not accept a user ID header.
This route example compiles with the same account model as the installation page:

```
use laravel::{Application, auth::{Authenticatable, Authenticate, RememberToken}, hash::PasswordHash, model::model};
use spatie_permission::{MiddlewareKind, PermissionMiddleware, PermissionRegistrar};

Application::configure().with_routing(|routing, _| {
    routing.web(|route| {
        route.middleware(Authenticate).group(|route| {
            route.get("/articles", || async { "Articles" }).middleware(
                PermissionMiddleware::::new(
                    PermissionRegistrar::default(), MiddlewareKind::Permission, ["edit articles"],
                )
            );
        });
    });
});
```

`Role`, `Permission` and `RoleOrPermission` are OR checks over their supplied names. An empty
list denies. Stack middleware to require several independent conditions. `.guard("api")`
selects the grant namespace, not authentication. `.team(17)` is a fixed, application-validated
route context; for dynamic teams, validate membership in application middleware and construct
the corresponding `Subject` in the handler/policy. Guests receive 401 unless the application's
native login-page configuration redirects them. Authenticated denials are 403.

Integrate permission checks in a typed policy method and let Laravel enforce its result:

```
use laravel::{auth::{Authenticatable, RememberToken, policy}, hash::PasswordHash, http::Request, model::model};
use spatie_permission::PermissionRegistrar;

pub struct ArticlePolicy;

#[policy]
impl ArticlePolicy {
    fn before(user: &Account) -> Option { user.super_admin.then_some(true) }

    pub async fn edit(user: &Account) -> laravel::Result {
        let registrar = laravel::resolve::().await?;
        registrar.for_model(user)?.check_permission_to("edit articles").await
    }
}

async fn edit(request: Request) -> laravel::Result {
    request.authorize(ArticlePolicy::edit, ()).await?;
    Ok("Allowed")
}
```

Install the package provider as shown in the installation page. The policy's
`before` override applies only to that policy. Role/permission middleware remains an exact grant
check and does not silently inherit a global super-admin bypass. The framework's `request.can`
and the user's `Authorizable::can` accept these same typed methods.

Required role/permission names are hidden in middleware errors by default. Opt in using
`display_role_in_exception` or `display_permission_in_exception`. `RoleOrPermission` requires
both flags before revealing its shared list, so enabling one never discloses the other kind.

Use native policies, `RequestGuard`/`Authenticate::via`, and explicitly computed template data
to authorize requests and render controls. Applications may attach native queued listeners
to package assignment events.

---

## Querying users and bulk assignment

Source: https://spatie.be/docs/laravel-permission-rust/v1/querying-users

Scopes accept a real Laravel `Builder<Account>` and return a builder. Existing filters,
ordering, limits and pagination stay on that builder. Morph identity comes from the account
model's metadata, while the scope supplies the guard and team.

```
use laravel::model::model;
use spatie_permission::{PermissionRegistrar, Scope, Subject};

let registrar = PermissionRegistrar::default();
let scope = Scope { guard: "web", team: None };

let writers = registrar.query_role(
    &scope, &["writer".into()], false, Account::query(),
).await?.order_by(Account::email).limit(20).get().await?;

let editors = registrar.query_permission(
    &scope, &["edit articles".into()], false, Account::query(),
).await?.filter(Account::email.ends_with("@example.test")).get().await?;

let without_roles = registrar.query_without_roles(&scope, Account::query())?.get().await?;
let loaded = registrar.models_with_relations(&scope, Account::query()).await?;
```

Bulk assignments accept model IDs without loading each account:

```
use spatie_permission::{PermissionRegistrar, Subject};

let writer = registrar.find_role("writer", "web", None).await?;
let assignments = registrar.role(&writer).await?;
assignments.assign_to_model_ids([42, 81], "account", None).await?;
let desired = Subject::new("account", 81, "web");
assignments.sync_models(std::slice::from_ref(&desired), None).await?;
assert_eq!(assignments.models("account", None).await?.len(), 1);
assignments.remove_from_models(&[desired]).await?;
```

`query_role` and `query_permission` match any supplied role or permission. Set `without` to
`true` to exclude those matches. An empty input matches nobody, or everybody when excluding.
Unknown names return an error. Permission scopes include both direct and role-inherited grants;
they match persisted permission identities, not arbitrary wildcard ability strings.

`models_with_relations` batch loads roles and direct permissions for the selected models.
It returns each model with `roles` and `permissions` lists, using five queries regardless of
the number of selected users. Role and permission model query filters still apply. Native
role-permission relations remain available for further eager loading.

Bulk assignment methods accept trusted `Subject` values or explicit model IDs and a morph
alias. These are administrative APIs; they do not authenticate an ID or check user existence.
For interactive command-line assignment, use the [console command](commands), which loads
the configured account model. Never pass unchecked HTTP input into bulk assignment.

`assign_to_models`, `remove_from_models` and `sync_models` run in real transactions and emit
the same optional assignment events as individual user helpers. `sync_models(subjects, team)`
replaces this role's users across morph types in the selected team only. Every desired subject
must have that team and the role's guard. Other roles and teams are untouched; an empty list
clears only the selected team. Validation or database failures roll back the entire operation.

Direct permissions have the same bulk API through `registrar.permission(&permission).await?`:
`assign_to_model_ids`, `assign_to_models`, `remove_from_models`, `sync_models` and `models`.
Sync replaces only that permission's direct assignments in the selected team. Inherited grants
and other permissions are untouched.

### Querying teams

With teams enabled, `registrar.query_team("web", [17, 29], false, Account::query())?` finds
accounts with any role in either team. Set `without` to `true` to exclude them. Multiple roles
in a team do not duplicate accounts; direct permissions alone do not imply team membership.

For a user's team records, pass your own native team-model builder to `user.teams(Team::query())?`
and call `.get().await?`. Package code uses the model's real key; your builder retains filters,
ordering and scopes. There is no package-owned default team model.

---

## Console commands

Source: https://spatie.be/docs/laravel-permission-rust/v1/commands

Install `service_provider::<Account, Role>()`, as shown in
[installation](installation-laravel). It registers all five commands and the registrar.
`Account` is your real authenticatable model. The
assignment command looks it up in its native model table before writing a grant.

Run commands through your Laravel application's executable:

```
cargo run -- permission:create-permission "edit articles" web
cargo run -- permission:create-role writer web "edit articles|publish articles"
cargo run -- permission:assign-role writer 42 web
cargo run -- permission:show web
cargo run -- permission:cache-reset
```

Omit the guard argument to use `PermissionConfig::default_guard`. Create commands are
idempotent. `permission:create-role` creates missing pipe-separated permissions and attaches
them through the role's native relation. The role and permission writes share one database
transaction. Invalid input rolls them all back.

`permission:create-role` and `permission:assign-role` accept `--team-id=17` when teams are
enabled. An assignment is scoped to that team; creating a team role does not assign it globally.
The account model is selected at registration, not by a caller-supplied morph name. Missing
accounts fail without creating a role or assignment.

`permission:show [GUARD]` prints a native console table with guard, team, role and permission
columns. It includes roles without permissions and permissions without roles. Omitting the
guard lists all namespaces. `permission:cache-reset` clears the administrative permission-name
catalog; authorization checks always read live grants.

All commands use Laravel's command runner, argument validation, help and exit codes. Use
`permission:create-role --help`, for example, to inspect its arguments. For application-owned
role models, install `service_provider::<Account, AppRole>()`. For manual registration,
`register_commands::<Account, AppRole>` remains available; bind the matching `Registrar<AppRole>`.

Enable teams in configuration before migrating a new application. The package migration
already includes team columns; no separate team-upgrade command is needed.

---

## Custom models and IDs

Source: https://spatie.be/docs/laravel-permission-rust/v1/models-and-ids

`PermissionRegistrar` uses the supplied integer-keyed `Role` and `Permission` models.
Use `Registrar<AppRole>` to select application-owned models. The role model names its permission
model through `RoleModel::Permission`. Both use the same key type, which may be `i64`, Laravel's
`Uuid` or `Ulid`, or `String`. UUIDs and ULIDs are generated by the native ORM. String-keyed
factories must supply their own keys.

This example uses UUIDs and different model, table and pivot names. These are native `#[model]`
structs, with native typed columns and many-to-many relations:

```
use laravel::{db::Builder, model::{model, create, BelongsToMany, Column, ManyToMany}, str::Uuid};
use spatie_permission::{GrantModel, PermissionModel, RoleModel, Registrar};

#[model(table = "app_permissions")]
pub struct AppPermission {
    pub id: Uuid,
    pub name: String,
    pub guard_name: String,
    #[belongs_to_many(table = "app_role_permissions", foreign_join_key = "permission_id", related_join_key = "role_id")]
    pub roles: BelongsToMany,
}

#[model(table = "app_roles")]
pub struct AppRole {
    pub id: Uuid,
    pub name: String,
    pub guard_name: String,
    pub team_id: String,
    #[belongs_to_many(table = "app_role_permissions", foreign_join_key = "role_id", related_join_key = "permission_id")]
    pub permissions: BelongsToMany,
}

impl GrantModel for AppPermission {
    const NAME: Column = Self::name;
    const GUARD: Column = Self::guard_name;
    fn query() -> Builder { Self::query() }
}
impl PermissionModel for AppPermission {
    const MODEL_PERMISSIONS: &'static str = "app_model_permissions";
    async fn create_permission(name: &str, guard: &str) -> laravel::Result {
        create!(AppPermission { name, guard_name: guard }).await
    }
}
impl GrantModel for AppRole {
    const NAME: Column = Self::name;
    const GUARD: Column = Self::guard_name;
    fn query() -> Builder { Self::query() }
}
impl RoleModel for AppRole {
    type Permission = AppPermission;
    const TEAM: Column = Self::team_id;
    const MODEL_ROLES: &'static str = "app_model_roles";
    const ROLE_PERMISSIONS: &'static str = "app_role_permissions";
    async fn create_role(name: &str, guard: &str, team: &str) -> laravel::Result {
        create!(AppRole { name, guard_name: guard, team_id: team }).await
    }
    fn permission_relation(&self) -> ManyToMany { self.permissions() }
}

async fn migration(tx: &mut laravel::db::AnyTransaction) -> laravel::Result {
    spatie_permission::migrate_for::(tx).await
}

let registrar = Registrar::::default();
let role = registrar.create_role("writer", "web", None).await?;
let permission = registrar.create_permission("edit articles", "web").await?;
registrar.role(&role).await?.give_permission_to(permission.identifier()).await?;
```

Install `service_provider::<Account, AppRole>()` and use `PermissionMiddleware<Account, AppRole>` on
routes. Policies resolve that same `Registrar<AppRole>` type.
Give each database/model set its own cache key when sharing a store.

`GrantModel::NAME`, `GUARD` and `RoleModel::TEAM` may point to differently named string columns.
The primary key and table name come from native model metadata, including `#[key]` and
`#[column("...")]`. Pivot table names come from the model traits. Override these `RoleModel`
constants to select pivot columns:

- `ROLE_PIVOT_KEY`, default `role_id`.

- `PERMISSION_PIVOT_KEY`, default `permission_id`.

- `MODEL_MORPH_KEY`, default `model_id`.

- `TEAM_FOREIGN_KEY`, default `team_id`.

Keep native relation attributes consistent with those names. Migrations, queries, bulk helpers,
cleanup and events all use the same selection. Models and pivots must use the application's
default connection for atomic transactions.

Add extra columns or timestamps through `GrantModel::additional_columns(&mut Blueprint)`.
For example, call `table.timestamps()` for native timestamp fields. The model's create methods
set application defaults using the real `create!` macro. A filtered `GrantModel::query()` applies
an application scope to package lookups, lists and authorization; it does not change what a raw
SQL query or direct native relation returns. The integration tests exercise renamed columns,
extra fields, timestamps and scoped permission models for both UUID and ULID keys.

Role/permission deletion is a hard delete with foreign-key cascades. The framework does not
provide ORM soft deletes. The provider listens to native `Deleted<Account>` events and removes
that account's polymorphic assignments in the deletion's transaction. Query deletes or muted
model events skip lifecycle listeners; call `delete_model_assignments` explicitly for those paths.

---

## Cache and events

Source: https://spatie.be/docs/laravel-permission-rust/v1/cache-and-events

Authorization queries the real database on each check. Native ORM revocation or rename takes
effect on the next check, even if a registrar or session has been kept alive. There are no
cached user authorization decisions.

`cached_permission_names(guard).await?` is an administrative listing stored in Laravel's selected
cache store. Configure `cache_store`, `cache_key` and `cache_expiration` on `PermissionConfig`.
`None` or `Some("default")` uses Laravel's default store; a name selects `cache::store(name)`.
An unknown store errors rather than silently falling back. The cache key must
be unique per database/application when the store is shared. Creating/deleting a permission
through the registrar resets the listing after the surrounding transaction commits. Direct
ORM/SQL edits require `forget_cached_permissions().await?` or waiting for TTL. Inside a transaction,
the listing can remain stale until commit. Cache misses are stored only after commit, so rolled-back
names cannot populate the shared cache. Do not use that listing to make authorization decisions.
Cache backend errors propagate. A post-commit reset failure does not undo committed database writes.

Set `events_enabled: true` to dispatch events through Laravel's real event dispatcher:

- `RoleAttached` and `RoleDetached` for user role changes.

- `PermissionAttached` and `PermissionDetached` for direct user grants and role permissions.

- `AssignmentChanged` for a combined delta, retaining the existing API.

The four specific events contain `subject` and typed `ids`. For a role's permission changes,
the subject uses the selected role model's morph alias and key. Generic event keys follow the
selected model, including UUIDs and ULIDs.

Register a typed listener with `.with_events(|events, _| { events.listen(listener); })`.
`AssignmentChanged` contains `subject`, `relation` (`role_id` or `permission_id`), `attached` and `detached`. Repeating
an assignment emits no change. Native transaction rollback discards listeners; successful outer
commit runs them. Listener failures after commit do not roll back the grant.

These events cover package user, role-permission and bulk assignment helpers. Direct SQL,
native relation attach/detach and cascade deletes do not emit them. Model creation/update/deletion use
Laravel's native ORM lifecycle events.

The provider registers an at-dispatch listener for native `Deleted<Account>` events. It removes
the selected account model's assignments before dispatch returns, inside the deletion transaction.
For other subject types, query deletes, or muted model events, call
`registrar.delete_model_assignments(morph, key).await?` in the same transaction or native model hook.
Polymorphic pivots cannot reference every application table with a database foreign key.
Role/Permission deletion cascades through real foreign keys.

---

## Integration tests

Source: https://spatie.be/docs/laravel-permission-rust/v1/testing

Run from the package root with Rust 1.99+, Cargo, a linker and the native dependencies needed
to build SQLite. The lockfile is committed; CI must use `--locked`.

```
cargo fmt --all --check
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo test --all-targets --all-features --locked
cargo test --doc --all-features --locked
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --all-features --features laravel/database-sqlite --locked
cargo audit --deny warnings
```

Run `python3 scripts/check-features.py` to inspect a driver-neutral dependency graph and
compile isolated PostgreSQL-only and MySQL-only consumers. It rejects transitive SQLite, Inertia and MiniJinja features;
using separate consumers prevents test-only dependencies from hiding feature leaks.
These are compilation and dependency checks, not MySQL/PostgreSQL runtime tests.
Laravel 0.1.0 requires at least one database driver to compile database support.
Rustdoc, docs.rs and archive verification explicitly select SQLite because these builds
do not use dev-dependencies. This does not enable a driver for consuming applications.

All integration tests use `#[laravel::test]` and the framework's test runtime.
`tests/support/mod.rs` creates a fresh real framework application per test and a temporary
file-backed SQLite database. `tests/migrations` registers the package migration plus a real
authenticatable account table. The fixture executes the framework's `migrate` console command;
it does not call a fake migration trait or hand-build substitute permission tables.

`tests/permissions.rs` checks inheritance, real inverse relations, duplicates, persistence after
opening a second application, guard/team/morph isolation, atomic failed sync, outer rollback and
nested savepoints, real cache invalidation, direct native ORM changes, backend errors, wildcards
and cascading deletes. `tests/web.rs` submits real credentials to `Auth::attempt`, then carries
the response's encrypted cookies into actual web requests. It checks guest rejection, invalid
passwords, authorized and denied users, native policy methods and their `before` override,
empty middleware, guard isolation, and grant/revoke changes within an existing session.

The same suite runs the native console parser/command runner, including idempotent creates,
account lookup, invalid-input rollback, team arguments, help and cache reset. Query tests compose
native builders with role/permission predicates, exclusions, filters, limits and eager loading.
Bulk assignment tests cover multiple morph types and rollback when one subject is invalid.

`tests/custom_models.rs` repeats the integration for UUID and ULID application models: renamed
tables and columns, custom primary-key names, extra fields, timestamps, scoped permission
queries, native inverse relations, console assignment and password/session-authenticated HTTP.
Both model sets use registered migrations against fresh file-backed SQLite databases.

`tests/features.rs` uses `#[laravel::test]`, native `refresh_database`, in-memory SQLite and
`event::fake()`. PHP-derived cases cover unknown-role denials, direct-only checks, role checks,
bulk permission sync, custom wildcards and deep matching boundaries, custom team-model queries,
native account-deletion cleanup and rollback. Provider tests exercise environment defaults,
application config/container overrides and named cache-store isolation. Custom-model tests
also rename every pivot column and exercise provider-registered commands and deletion listeners.

The package does not write files or dispatch jobs, so storage and queue fakes are not needed.
Assignment event tests use the framework fake; real listener and commit behavior remain covered
by the file-backed integration suite. HTTP tests also verify default-hidden and opt-in error names.

The HTTP suite uses Laravel's in-process request testing API. It executes web middleware,
routing, database-backed user loading, sessions and error handling without opening a TCP socket.
It does not use `acting_as` or inject a principal into a substitute request type.

CI runs formatting, warning-free Clippy, tests and rustdoc on stable Linux/macOS/Windows, plus
Rust 1.99 and dependency audit jobs on Linux. Other database backends are not tested.

- Missing public documentation and missing `Debug` implementations are warnings, denied in CI.

- Selected Clippy pedantic checks cover ownership, reference-counted clones and statement style.
Scalar-key builders accept values intentionally so calls such as `.team(17)` stay concise.

- `cargo test --doc` discovers every Markdown guide recursively. Database examples use a
temporary SQLite database and execute the package migrations and operations they demonstrate.

- `cargo package --list --locked` lists the included sources, guides and migration fixtures.
The current package line is 0.1.1 and uses the published package-tools 0.1 API.
Run `cargo package --locked --features laravel/database-sqlite` to verify a registry archive without publishing it.

---
