# laravel-health-rust

- Source URL: https://spatie.be/docs/laravel-health-rust
- Retrieval date: 2026-12-03
- Version: 0.1.2
- Fetch tool: PowerShell Invoke-WebRequest (TinyFish unavailable); HTML content converted to Markdown

---

## 

Source: https://spatie.be/docs/laravel-health-rust/v1/introduction

Using this package you can monitor the health of your application by registering one of [the available checks](available-checks/overview).

Here's an example where we'll monitor used disk space.

```
use spatie_health::{Check, Health, checks::UsedDiskSpaceCheck};

let mut check = UsedDiskSpaceCheck::new();
check.warning_threshold = 70;
check.error_threshold = 90;

let mut health = Health::new();
health.checks([check.registered()])?;
```

When the used disk space is over 70%, then a notification with a warning will be sent. If it's above 90%, you'll get an error notification. Out of the box, the package can notify you via mail, Slack and Microsoft Teams.

You'll find a [list of available checks](available-checks/overview) here. Need a custom check? No problem, you [can create your own check](basic-usage/creating-custom-checks) in no time.

The package can also display [a beautiful overview](viewing-results/on-a-webpage) of all health check results.

---

## 

Source: https://spatie.be/docs/laravel-health-rust/v1/support-us

We invest a lot of resources into creating our [best in class open source packages](https://spatie.be/open-source). You can support us by [buying one of our paid products](https://spatie.be/open-source/support-us).

We highly appreciate you sending us a postcard from your hometown, mentioning which of our package(s) you are using. You'll find our address on [our contact page](https://spatie.be/about-us). We publish all received postcards on [our virtual postcard wall](https://spatie.be/open-source/postcards).

---

## 

Source: https://spatie.be/docs/laravel-health-rust/v1/requirements

The spatie-laravel-health package requires **Rust 1.99+** and uses edition 2024. It depends on `laravel-rust` 0.1.0.

The bundled SQLite database requires a C compiler. Install rustfmt and Clippy to run the quality checks.

---

## 

Source: https://spatie.be/docs/laravel-health-rust/v1/installation-setup

Install version 0.1.2 from crates.io, selecting your application's database driver:

```
[dependencies]
spatie-laravel-health = { version = "0.1.2", features = ["database-postgres"] }
```

Requires Rust 1.99+. The package depends on `laravel-rust` 0.1.0. Enable `service-clients` for native MySQL, PostgreSQL and Redis diagnostics and optional SMTP and Reverb clients. The `rust-health` sample binary uses Laravel's console and server without an extra feature.

No database driver is enabled by default. Select `database-postgres`, `database-mysql`, or `database-sqlite` here or on your application's `laravel-rust` dependency. SQLite is enabled only for this repository's tests. Existing SQLite applications upgrading from 0.1.0 to 0.1.1 must enable `database-sqlite` explicitly.

As of 0.1.2, the optional `web::page` dashboard uses Laravel views and requires an HTML engine such as the application's `laravel-rust/minijinja` feature. Its template and stylesheet support [application vendor overrides](viewing-results/on-a-webpage). JSON endpoints and commands do not need an engine; the standalone `dashboard()` renderer remains self-contained.

`PingCheck`, `MeilisearchCheck`, and `WebhookChannel` now expose a native `laravel::http::client::Client` instead of a blocking Reqwest client. Configure custom transports through its `configure_transport` method. Ping headers must contain visible ASCII; the native client sends the last value for repeated header names. Run probes and webhook delivery inside the application scope through `integration::blocking` or `integration::run`; webhook delivery outside that scope returns an error.

### Configuring the package

Register `integration::service_provider(HealthFactory(Arc::new(|| { /* build Health */ })))` with `Application::configure().with_providers(...)`. The provider registers typed defaults, migrations, commands and the heartbeat dispatcher through package tools. The [complete example](https://github.com/spatie/laravel-health-rust/blob/main/examples/framework.rs) runs a command on the framework.

Build your runner with `Health::configured()` inside the factory to use these defaults. It stores history through `HealthHistory` for five days and enables configured notification channels. `Health::new()` starts without stores or channels.

Change typed settings in `.with_config(|config, env| { ... })` after provider defaults:

```
use spatie_health::config::{HealthConfig, StoreConfig};

let mut settings = HealthConfig::default();
settings.stores = vec![StoreConfig::Disk {
    disk: "local".into(),
    path: "health.json".into(),
}];
settings.throttle = std::time::Duration::from_secs(15 * 60);
```

Apply the settings with `config.set(settings)`, or edit `config.section_mut::<HealthConfig>()`. Set HTTP settings through `web::EndpointOptions` in the same way. Checks and factories run inside the application scope. Synchronous probes use Laravel's blocking task support, including on the native single-thread test runtime. Use `integration::run` or `integration::blocking` from async application code.

The provider reads these environment variables:

- `HEALTH_NOTIFICATIONS_ENABLED` defaults to `true`.

- `HEALTH_NOTIFICATIONS_ONLY_ON_FAILURE` defaults to `false`.

- `HEALTH_NOTIFICATION_THROTTLE_MINUTES` defaults to `60`.

- `HEALTH_TO_ADDRESS` accepts comma-separated mail recipients. `MAIL_FROM_ADDRESS` and `MAIL_FROM_NAME` set the sender.

- `HEALTH_SLACK_WEBHOOK_URL` and `HEALTH_TEAMS_WEBHOOK_URL` enable webhook channels.

- `SCHEDULE_HEARTBEAT_URL` and `HORIZON_HEARTBEAT_URL` set successful-check pings.

- `HEALTH_SECRET_TOKEN` protects routes with `X-Secret-Token`.

- `OH_DEAR_HEALTH_CHECK_SECRET` protects the Oh Dear route.

- `HEALTH_ALWAYS_SEND_FRESH_RESULTS` defaults to `false`.

- `HEALTH_JSON_RESULTS_FAILURE_STATUS` defaults to `200`.

- `HEALTH_TREAT_SKIPPED_AS_FAILURE` defaults to `true`.

Use `LaravelDatabase` and `LaravelRedis` for native named connections, `DiskBackups` for native storage and `LaravelMailer` for notification mail. Traits remain available for external diagnostic services. Routes and scheduling are application-owned and opt-in.

### Migrating the database

This package can store health check results [in various ways](storing-results/general). For the default `ModelStore<HealthHistory>`, run Laravel's `migrate` command after registering the provider. The package migration creates `health_history` on the default database. Custom models require their own migrations. Constructors do not create tables.

Laravel's database cache and queue need their own framework tables. Add migrations using `laravel::cache::tables!()` and `laravel::queue::tables!()`, then run the application's migrations. Set `CACHE_STORE=database` and `QUEUE_CONNECTION=database` with a configured SQLite connection for a shared local setup. The package does not create framework-owned tables.

No database setup is necessary when using `JsonFileStore`.

### Running the checks by scheduling a command

If you want to let your application send notifications when something is wrong, schedule `health:check` to run every minute.

```
use spatie_health::integration::register_schedule;

register_schedule(&mut scheduler);
```

Register these tasks with `.with_schedule(|schedule, _| register_schedule(schedule))`. Run Laravel's `schedule:run` every minute, or use its `schedule:work` process. Use a shared Laravel database or Redis cache for separate command and worker processes; the default memory cache is process-local.

### Running the checks by sending HTTP requests

If you want a service like Oh Dear to monitor your app, you can trigger a run by visiting the [HTTP endpoint](viewing-results/on-a-webpage) or [JSON endpoint](viewing-results/as-json) with the `?fresh` parameter.

---

## 

Source: https://spatie.be/docs/laravel-health-rust/v1/questions-issues

Found a bug? Include your Rust version, check configuration and a small example that reproduces it. Remove credentials and private health data before sharing it.

Include the adapter and service versions when reporting an integration failure.

---

## 

Source: https://spatie.be/docs/laravel-health-rust/v1/changelog

All notable changes to spatie-laravel-health are documented in the [changelog](https://github.com/spatie/laravel-health-rust/blob/main/CHANGELOG.md).

---

## 

Source: https://spatie.be/docs/laravel-health-rust/v1/testing

Run these checks from the repository root:

```
./scripts/check
cargo audit --file Cargo.lock
```

The check script runs formatting, strict Clippy with no default features and all features, integration tests, executable documentation, warning-free rustdoc and guide validation. Tests exercise real SQLite history and queue tables, a queue worker and scheduler command, cache expiry and atomic claims, and HTTP requests through Laravel routes.

Use `#[laravel::test(app = application)]` for application integration tests. The [native framework suite](https://github.com/spatie/laravel-health-rust/blob/main/tests/framework.rs) covers:

- `Application::configure().for_testing(root)` with `with_envs` for extra settings, preserving the generated application key and test defaults.

- The embedded dashboard view and stylesheet, application vendor overrides, dark theme and HTML escaping through real HTTP requests.

- `event::fake()` for starting, ended and completed events, with skipped and paused checks excluded.

- `queue::fake()` for the selected queue, named cache and custom job connection.

- `app.job(...)` to execute the heartbeat handler rather than treating dispatch as success.

- `storage::fake(...)` for backup files and result JSON.

- `.refresh_database()` for package migrations, model history, retention and a custom model on a separate connection.

- Native HTTP and console assertions, including unauthorized requests and fresh results without persistence.

- `client::fake()` for Ping retries, Meilisearch authentication and webhook failures across the blocking boundary, using `spatie.be` as a faked target rather than making live requests.

- A frozen 2034 clock for queue and scheduler heartbeat timestamps.

Mail tests use `mail::fake()` to inspect native messages and notification throttling. Probe fakes replace only individual checks; they do not replace framework services.

Loopback HTTP tests also hold a response body open and withhold response headers. They verify that Ping accepts successful headers without reading the body and fails when headers do not arrive before its timeout. Zero probe timeouts still fail immediately rather than disabling the deadline.

CI compiles separate MySQL-only and PostgreSQL-only consumer applications and rejects SQLite in their dependency trees. The ordinary tests enable SQLite only as a development dependency. Laravel 0.1.0 currently requires at least one concrete driver to compile its database crate; a zero-driver build fails upstream even though this package's default dependency graph does not select a backend.

Check the minimum supported Rust version:

```
cargo +1.99.0 test --locked --workspace --all-targets --all-features
cargo +1.99.0 test --locked --workspace --doc --all-features
```

Install `cargo-audit` with `cargo install cargo-audit --locked`. The advisory check requires network access to the RustSec database. CI runs stable checks on Linux, macOS and Windows, with separate MSRV and security audit jobs on Linux.

### Real database and Redis diagnostics

The live-service test needs disposable Redis, MySQL and PostgreSQL databases. It creates a `health_fixture` table. Never point it at production or a database containing a table with that name.

Set `HEALTH_TEST_REDIS`, `HEALTH_TEST_MYSQL` and `HEALTH_TEST_POSTGRES` to their connection URLs, then run:

```
cargo test --locked --all-features --test transports real_database_and_redis_clients -- --ignored
```

CI runs this test with service containers. Vendor mail accounts and deployed multi-process fleets still need application acceptance tests.

---

## 

Source: https://spatie.be/docs/laravel-health-rust/v1/about-us

[Spatie](https://spatie.be) is a webdesign agency based in Antwerp, Belgium.

Open source software is used in all projects we deliver. Laravel, Nginx, Ubuntu are just a few of the free pieces of software we use every single day. For this, we are very grateful. When we feel we have solved a problem in a way that can help other developers, we release our code as open source software [on GitHub](https://spatie.be/open-source).

---
