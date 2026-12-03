# laravel-activitylog-rust

- Source URL: https://spatie.be/docs/laravel-activitylog-rust
- Retrieval date: 2026-12-03
- Version: 0.1.1
- Fetch tool: PowerShell Invoke-WebRequest (TinyFish unavailable); HTML content converted to Markdown

---

## 

Source: https://spatie.be/docs/laravel-activitylog-rust/v1/introduction

Record application activity and native model changes in `activity_log`. Manual logging
uses an async fluent builder; automatic observers listen to real create/update/delete
events and store selected old and new values.

Start with [installation](installation-and-setup),
[logging activity](basic-usage/logging-activity) or
[logging model events](advanced-usage/logging-model-events).
Read [upgrading](upgrading) when updating the dependency or provider registration.

Install [`spatie-laravel-activitylog` 0.1.1 from crates.io](https://crates.io/crates/spatie-laravel-activitylog).

---

## 

Source: https://spatie.be/docs/laravel-activitylog-rust/v1/support-us

We invest a lot of resources into creating [best in class open source packages](https://spatie.be/open-source). You can support us by [buying one of our paid products](https://spatie.be/open-source/support-us).

We highly appreciate you sending us a postcard from your hometown, mentioning which of our package(s) you are using. You'll find our address on [our contact page](https://spatie.be/about-us). We publish all received postcards on [our virtual postcard wall](https://spatie.be/open-source/postcards).

---

## 

Source: https://spatie.be/docs/laravel-activitylog-rust/v1/requirements

Requires Rust 1.99 or newer, edition 2024, and `laravel-rust = 0.1.0` with `database-sqlite`.
SQLite dependencies need a C compiler. Tests use the framework's real SQLite database,
migrator, ORM, dispatcher, container, console and database queue worker.

---

## 

Source: https://spatie.be/docs/laravel-activitylog-rust/v1/installation-and-setup

Install version 0.1.1 from crates.io:

```
[dependencies]
spatie-laravel-activitylog = "0.1.1"
laravel = { package = "laravel-rust", version = "=0.1.0", default-features = false, features = ["database-sqlite"] }
```

Use Rust 1.99 or newer. The package enables Laravel's backend-neutral `database` feature,
not a database driver. Select `database-sqlite`, `database-mysql` or `database-postgres`
on the application's Laravel dependency. When upgrading from 0.1.0 to 0.1.1, explicitly enable the
driver your application uses. SQLite is enabled only for this package's own tests.
This patch release changes default features; review your driver selection before updating.
The framework crate's Rust import is `laravel`.

Register the provider at application boot:

```
use laravel::Application;
use spatie_activitylog::{service_provider, Config};

let app = Application::configure()
    .replace_env(laravel::config::Env::default())
    .with_providers(|providers| { providers.add(service_provider()); })
    .with_config(|config, _| {
        config.set(Config {
            default_log_name: Some("application".into()),
            ..Config::default()
        });
    })
    .create();
assert_eq!(app.config().section::().clean_after_days, 365);
```

The Cargo package is `spatie-laravel-activitylog`; Rust imports remain `spatie_activitylog`.
The provider uses `spatie-laravel-package-tools` 0.1.0 from crates.io.
CI uses `SPATIE_GITHUB_TOKEN` for Git authentication when set. Public dependencies do not require it.

`ACTIVITYLOG_ENABLED` defaults to true. `ACTIVITYLOG_BUFFER_ENABLED` defaults to false.
Invalid environment values fail native environment validation. Global buffering is rejected
at boot because transient observers cannot own a shared flush lifecycle. Use an explicit
buffer for manual logging. Application `with_config` sections override environment defaults.

Configure the framework's `DB_CONNECTION=sqlite` and `DATABASE_URL`. Run the application's
`migrate` command. The provider adds the package's native migration to the normal migrator,
which records it in `migrations`. Alternatively, add `spatie_activitylog::migrations()`
to your own migration set. Do not register it twice.

The package's `build.rs` watches `database/migrations`, so adding or renaming a bundled
migration triggers recompilation. Application-owned migration directories need their
own Cargo directory watch, as described in Laravel's package development guide.

`Activity` is a native ORM model over the default `activity_log` table. Properties and
changes are JSON; timestamps use `laravel::time::Timestamp`. Polymorphic IDs are text,
including integer IDs, UUIDs, ULIDs and string IDs such as `007`.

The provider registers a transient logger. A fresh resolution starts with fresh state,
so a previous request's causer or disabled flag cannot leak. Keep and clone one logger
within a request when you need shared overrides. To include automatic observers, use
`with_causer(actor, future)` or `without_logging(future)`. See [buffering](advanced-usage/buffering).

### A different table or connection

Set `Config.table_name` and `Config.database_connection` to select a table and an existing
framework connection name. Create that schema with an application migration on the target
database. The bundled migration always creates `activity_log` on the connection being migrated.
The package query and cleanup methods use the configured destination; `Activity::query()`
uses its model's default table and connection. Use the former for custom destinations.

### Database transactions

Use `laravel::db::transaction`. Immediate activity writes on the default connection join
the transaction and its savepoints. A rollback removes both the model change and its log.
Observers run through the native dispatcher's `listen_at_dispatch`, inside the transaction.

Named audit destinations wait for the source transaction's outer commit using
`db::after_commit`. Rollbacks discard them. Different databases are not atomic: if an audit
insert fails after commit, the model remains committed and the framework reports an
after-commit error. Use an application outbox if you require crash-safe cross-database delivery.

---

## 

Source: https://spatie.be/docs/laravel-activitylog-rust/v1/questions-and-issues

Find yourself stuck using the package? Found a bug? Do you have general questions or suggestions for improving the package? Include your Rust version and a small example that shows the problem when reporting an issue.

If you've found a bug regarding security please mail [security@spatie.be](mailto:security@spatie.be) instead of using a public issue tracker.

---

## 

Source: https://spatie.be/docs/laravel-activitylog-rust/v1/changelog

All notable changes to activitylog are documented in the [changelog on GitHub](https://github.com/spatie/laravel-activitylog-rust/blob/main/CHANGELOG.md).

---

## 

Source: https://spatie.be/docs/laravel-activitylog-rust/v1/upgrading

### From 0.1.0 to 0.1.1

Select `database-sqlite`, `database-mysql` or `database-postgres` on your application's
Laravel dependency. This patch release no longer enables SQLite transitively.
Transactional observers, authentication and custom activity models are unchanged.

Version 0.2.0 was published before the patch-only policy and contains the same fixes.
Applications staying on the 0.1 line should select `spatie-laravel-activitylog = "0.1.1"`.
No data migration is required between these releases.

### From an earlier checkout

- Register hooks with `logger.before_logging(|draft| { ...; Ok(()) })` instead of
wrapping callbacks in `Arc`. The `BeforeLogging` type is now internal.

- Read logger settings with `logger.config()`. Configure a logger at construction;
destination and buffering settings can no longer change while it holds pending records.

- Build queries through `ActivityQuery::default()` and its fluent methods instead of
setting query fields directly.

- Match validation failures using `Error::InvalidRetention`, `RetentionOutOfRange`,
`ReservedColumn(name)`, `InvalidModelAttributes`, `UnsupportedColumnValue` or
`BufferedObservers` instead of inspecting `Error::Invalid` strings. Application hooks
can convert their errors through `laravel::Error` into `Error::Framework`.

- Change the Cargo dependency to `spatie-laravel-activitylog` and update its Git revision.
Rust imports remain `spatie_activitylog`. Regenerate your lockfile.

- Register `service_provider()` instead of the former provider unit type. Model observers
are now registered through `observe::<Model>(events)` in `with_events`.

- To select an application activity model, use `service_provider_with_model::<Audit>()`,
resolve `ModelActivityLog<Audit>`, and register `observe_with_model::<Subject, Audit>`.
See [custom activity models](advanced-usage/customizing-actions).

- The Rust command type is now `CleanActivityLog<Audit>` (the standard `Activity` model
is the default type). The provider registers it automatically. Custom models can
override `ActivityRecord::clean_activities` for retention rules.

- Defaults read `ACTIVITYLOG_ENABLED` and `ACTIVITYLOG_BUFFER_ENABLED`. Application typed
config runs afterward. Keep automatic buffering disabled; explicit buffers require `flush`.

- Default actors now resolve when `log` executes or before `tap`. Explicit builder actors
and changes made in `tap` remain authoritative. Use `with_causer` for actor overrides
spanning automatic model events, and `without_logging` to suppress those events' logs.

- CI uses `SPATIE_GITHUB_TOKEN` only when set; public Git dependencies work without it.
The current crate line is 0.1.1 on crates.io.

Back up existing tables before importing data. Do not run the create-table migration over
an existing table. Custom schemas and model destinations remain application-owned.

---

## 

Source: https://spatie.be/docs/laravel-activitylog-rust/v1/about-us

[Spatie](https://spatie.be) is a webdesign agency based in Antwerp, Belgium.

Open source software is used in all projects we deliver. Laravel, Nginx, Ubuntu are just a few
of the free pieces of software we use every single day. For this, we are very grateful.
When we feel we have solved a problem in a way that can help other developers,
we release our code as open source software [on GitHub](https://spatie.be/opensource).

---

## 

Source: https://spatie.be/docs/laravel-activitylog-rust/v1/testing

Run `./scripts/check` from the package directory. It runs formatting, strict Clippy,
integration tests, executable Rust documentation, strict rustdoc, local link validation
and `cargo audit --deny warnings`. Install `cargo-audit` with
`cargo install cargo-audit --locked` first. Auditing requires RustSec database access.

Run `python3 scripts/check-features.py` to inspect a driver-neutral dependency graph and
compile isolated PostgreSQL-only and MySQL-only consumers. It rejects transitive SQLite and UI features without unifying
the package's dev-dependencies. MySQL/PostgreSQL runtime behavior is not tested here.
The normal suite continues to execute on test-only SQLite.
Laravel 0.1.0 requires at least one database driver to compile database support.
Rustdoc, docs.rs and archive verification explicitly select SQLite because these builds
do not use dev-dependencies. This does not enable a driver for consuming applications.

Integration tests boot real applications with temporary SQLite files, run the actual
migrator and verify saved activities through the native ORM. There are no fake database,
event dispatcher, container or worker implementations. New application tests use
`#[laravel::test]` and native `event::fake` with selected event types. Each application
uses a fresh database and runs the native `migrate` command. The framework's
`refresh_database` currently panics when serializing Windows SQLite paths through SQLx;
using the migrator keeps the same test coverage on every operating system.
The queue test selects the database driver explicitly, checks that dispatch left a
pending job and an unchanged model, then
runs the native worker and checks the changed model, audit record and empty queue.

The custom activity model test covers a named database connection, tenant column, native
model events, buffering, typed queries and cleanup. Scoped-actor tests cover nested anonymous
overrides, errors, concurrent futures, lazy resolution, and independent model listeners.

CI runs stable checks on Linux, macOS and Windows, plus a Rust 1.99 MSRV job and an audit
job on Linux. Run the MSRV checks locally with `cargo +1.99.0 test --locked --all-targets`
and `cargo +1.99.0 test --locked --doc` after installing that toolchain.

The current package line is 0.1.1. Run `cargo package --locked --features laravel/database-sqlite` to verify a local archive without publishing it.
Git authentication through `SPATIE_GITHUB_TOKEN` is optional for public dependencies.

---
