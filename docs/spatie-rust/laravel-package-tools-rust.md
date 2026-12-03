# laravel-package-tools-rust

- Source URL: https://spatie.be/docs/laravel-package-tools-rust
- Retrieval date: 2026-12-03
- Version: 0.1.2
- Fetch tool: PowerShell Invoke-WebRequest (TinyFish unavailable); HTML content converted to Markdown

---

## 

Source: https://spatie.be/docs/laravel-package-tools-rust/v1/introduction

Package tools gives package authors one place to register their package's resources. A `Package` implements the framework's `ServiceProvider` trait, so applications add it with `with_providers`.

- Set typed defaults before application configuration.

- Register embedded migrations without running them.

- Add typed commands, namespaced views and routes.

- Use the native registrar for services, events, schedules and discovery.

- Run installation steps only when the application's operator invokes the install command.

The application owns its configuration overrides, service replacements, authentication and route choices. Packages with no bootstrap work do not need a provider.

Continue with [installation](installation-and-setup) and [usage](usage).

---

## 

Source: https://spatie.be/docs/laravel-package-tools-rust/v1/support-us

You can support our open source work by [buying one of our paid products](https://spatie.be/open-source/support-us).

We appreciate postcards too. You'll find our address on [our contact page](https://spatie.be/about-us).

---

## 

Source: https://spatie.be/docs/laravel-package-tools-rust/v1/installation-and-setup

- Requires Rust 1.99 or newer and `laravel-rust` 0.1.0. Install Rust using [rustup](https://rustup.rs/).

- Install version 0.1.2 from crates.io.

- Commit `Cargo.lock` so applications and CI use the same resolved dependencies.

```
[dependencies]
laravel = { package = "laravel-rust", version = "=0.1.0", default-features = false }
spatie-laravel-package-tools = "0.1.2"
```

- The default features do not select a database driver.

- Enable `database` for `.migrations(...)`. The application must select a native database driver on its `laravel` dependency.

- Enable `sqlite` to select the native SQLite driver and migration support together.

- Register providers explicitly with `Application::configure().with_providers(...)`.

For local development, replace the registry dependency with `{ path = "../laravel-package-tools-rust" }`.

---

## 

Source: https://spatie.be/docs/laravel-package-tools-rust/v1/usage

### Configuration and services

Return a provider from a function. Configuration is typed, and the application can replace defaults before services register:

```
use laravel::foundation::ServiceProvider;
use spatie_package_tools::Package;

#[derive(Clone)]
struct Options { enabled: bool }

fn service_provider() -> impl ServiceProvider {
    Package::new("my-package")
        .config_defaults(Options { enabled: true })
        .register(|app| {
            app.singleton(|app| async move {
                Ok(app.config().section::().clone())
            });
        })
}

let app = laravel::Application::configure()
    .replace_env(laravel::config::Env::default())
    .with_providers(|providers| { providers.add(service_provider()); })
    .with_config(|config, _| { config.set(Options { enabled: false }); })
    .create();
assert!(!app.config().section::().enabled);
```

- Config sections passed to `.config_defaults(...)` must implement `Clone + Send + Sync + 'static`.

- Each call adds a config hook. Later values of the same type replace earlier ones.

- The application can override package sections in `with_config` and bindings in `with_services`.

- There is no configuration file to publish.

For environment-backed settings, derive Laravel's `Section` and discover the package's sections during `.config(...)`:

```
use laravel::config::Section;
use spatie_package_tools::Package;

#[derive(Clone, Debug, Section)]
pub struct Options {
    #[env("PACKAGE_ENABLED", default = true)]
    pub enabled: bool,
}

let provider = Package::new("my-package")
    .config(|config, env| {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    });
```

Call `env!("CARGO_CRATE_NAME")` in the package that defines the sections, not in package tools or the consuming application. Packages must opt into discovery; Laravel only discovers the application's sections automatically. The application can change one setting with `config.section_mut::<Options>().enabled = false` in `with_config`. Derived sections also record malformed environment values as startup errors instead of silently ignoring them.

Use `.config_defaults(...)` for values constructed in Rust. When deriving `Section` does not fit a custom configuration type, `.config(...)` can construct it and call `config.set(...)` directly.

### Commands

- Register commands by type with `.command::<YourCommand>()`.

- Define names and arguments using the native `#[console::command]` macro and clap.

- Add `clap = { version = "4", features = ["derive"] }` to the package's dependencies when defining commands.

- Repeated registrations follow the framework's last-registration-wins behavior.

```
use laravel::console::{Console, clap};
use spatie_package_tools::Package;

#[derive(clap::Parser)]
#[command(name = "package:greet")]
struct Greet { name: String }

#[laravel::console::command]
impl Greet {
    async fn handle(self, console: &mut Console) {
        console.line(format!("Hello {}", self.name));
    }
}

let provider = Package::new("my-package").command::();
```

### Migrations

- Enable the `database` feature and select a driver in your application's `laravel` dependency, or enable `sqlite` for SQLite.

- Pass `laravel::db::migrations!("migrations")` to `.migrations(...)`. The macro resolves the directory in the calling package and embeds its migrations in the binary.

- Migrations register with the application in native name order.

- Registration does not execute SQL.

- The operator runs the application's `migrate` command explicitly.

- Migration names must be unique across all packages and the application.

Add a directory watch to the **package's** `build.rs`, using the same path you pass to `migrations!`:

```
fn main() {
    println!("cargo:rerun-if-changed=migrations");
}
```

If a build script already exists, add the `println!` to its `main` function. This tells Cargo to rebuild when migrations are added, removed or renamed. Package tools cannot watch another crate's source directory at runtime. Package migrations are embedded at compile time; registration never runs them during boot.

### Views and routes

- Pass `laravel::embed!("resources/views")` to `.views("my-package", ...)`.

- Render with the native name `my-package::view-name`.

- To override one template, the application adds `resources/views/vendor/my-package/view-name.html`. Laravel checks that file before the embedded template; other package views keep their defaults.

- The application can replace the entire namespace in `with_views` instead.

- Directory sources are also accepted, but relative paths resolve against the application, not the package's source tree.

Use the native routing builder inside `.routes(...)`. Make named handlers public and re-export them if their module is private, so consuming applications can link to them with `route!(your_package::status)?`. Import `route` from `laravel::prelude`:

```
use laravel::prelude::route;
use spatie_package_tools::Package;

pub async fn status() -> &'static str {
    "ok"
}

let provider = Package::new("status")
    .routes(|routing, _config| {
        routing.api(|route| { route.get("/package-status", status); });
    });
```

- Routes see final configuration. Each routes call adds registrations.

- Authentication and middleware remain explicit native routing decisions.

### Assets and other registrations

Use `.register(|app| { ... })` for Laravel's native builders. No additional package-tools wrapper is needed:

- Register assets with `app.routing().assets("my-package", laravel::embed!("public"))`. Reference them with `vendor_asset` so URLs include the content hash. Applications override individual files under `public/vendor/my-package/`.

- Build Vite assets before `cargo publish`, embed the built directory and include it explicitly in Cargo's package file list, even when Git ignores it. Applications should not need Node or access to your package's source tree.

- Add middleware through `app.middleware()` using final settings from `app.config()`. Applications can remove package middleware in their `with_middleware` callback.

- Discover attributed services, listeners, command functions and scheduled tasks with `app.discover(env!("CARGO_CRATE_NAME"))`. Config section discovery is separate and belongs in `.config(...)`.

- Register schedules and ticks with `app.schedule()` and `app.ticks()`. Map domain errors and attach custom tracing layers with `app.errors()` and `app.logging()`.

- Register custom drivers through the native subsystem builders. Authentication guards belong to the application, not package providers.

Keep `laravel-rust` default features disabled. Enable only package-required features such as `database`, and put test-only database drivers or MiniJinja support in dev-dependencies. An application's view engine can render embedded package views without forcing a production MiniJinja dependency.

Run `cargo package --list` before publishing. Confirm that every embedded view, asset and migration is present and that build dependencies such as `node_modules/` are absent. Laravel serves embedded resources directly; there is no PHP-style config, view or asset publishing step.

### Lifecycle hooks

- All provider config hooks run before application configuration.

- All registration hooks run after configuration and before application registration callbacks.

- `.register(...)` accepts the native registrar. Use it for lazy bindings, events, schedules, assets or `app.discover(env!("CARGO_CRATE_NAME"))`.

- `.boot(|app| async move { ... })` receives a shared container handle after registration. Reserve it for startup checks. An error stops startup and later boot hooks, and identifies the package by the name passed to `Package::new`.

- Repeated hooks accumulate in declaration order within each phase, even when builder calls from different phases are interleaved.

- Resolve dependencies in service factories rather than during registration.

- Boot hooks and install steps return `laravel::Result<()>`. Boot failures gain native error context without erasing the original error type or cause. Install steps propagate errors unchanged. Callers retain the framework's error reporting and downcasting.

See [install commands](install-commands) for explicit setup workflows.

---

## 

Source: https://spatie.be/docs/laravel-package-tools-rust/v1/install-commands

An install command belongs to the package. Define a typed native command and register it with `.install_command::<Install>()`. Its clap definition owns the name and options; package tools does not infer a name or install providers into application source files.

Use `InstallCommand` to run named asynchronous steps in order:

```
use laravel::console::{Console, clap};
use spatie_package_tools::{InstallCommand, Package};

#[derive(clap::Parser)]
#[command(name = "my-package:install")]
struct Install;

#[laravel::console::command]
impl Install {
    async fn handle(self, console: &mut Console) -> laravel::Result {
        InstallCommand::new("my-package")
            .step("Welcome", |console| Box::pin(async move {
                console.line("Installing my-package");
                Ok(())
            }))
            .step("Application", |console| Box::pin(async move {
                console.line(format!("Application: {}", laravel::config::config().app.name));
                Ok(())
            }))
            .run(console)
            .await
    }
}

let app = laravel::Application::configure()
    .replace_env(laravel::config::Env::default())
    .with_providers(|providers| {
        providers.add(Package::new("my-package").install_command::());
    })
    .create();
```

- Registration and application boot never run installation steps.

- Each step receives the native console, including its prompt and non-interactive behavior.

- Steps run inside the command's application context, so they can resolve services through native APIs.

- The first error propagates unchanged and prevents later steps and the completion message.

- Earlier successful steps are not rolled back. Make retryable steps idempotent where possible.

- Destructive actions and migrations must be explicit decisions in your command, with appropriate confirmation or flags. No migration, resource overwrite or network request is added automatically.

---

## 

Source: https://spatie.be/docs/laravel-package-tools-rust/v1/changelog

See the [changelog on GitHub](https://github.com/spatie/laravel-package-tools-rust/blob/main/CHANGELOG.md).

---

## 

Source: https://spatie.be/docs/laravel-package-tools-rust/v1/testing

### Test a package in a native application

Define a fresh application for each integration test in `tests/package.rs`. Use `for_testing` for an isolated testing environment, encryption key and in-memory defaults. Register the provider through the same public entry point that consuming applications use.

```
use laravel::foundation::ApplicationBuilder;
use laravel::testing::prelude::*;
use spatie_package_tools::Package;

#[derive(Clone)]
struct Options { label: &'static str }

struct Greeting(&'static str);

fn configure() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(
                Package::new("greeting")
                    .config_defaults(Options { label: "package" })
                    .register(|app| {
                        app.singleton(|app| async move {
                            Ok(Greeting(app.config().section::().label))
                        });
                    }),
            );
        })
        .with_config(|config, _| {
            config.section_mut::().label = "application";
        })
}

fn create() -> Application {
    configure().create()
}

#[laravel::test(app = create)]
async fn application_configuration_wins(app: Application) {
    let greeting = app.resolve::().await;
    assert_eq!(greeting.0, "application");
}
```

Return a builder from `configure()` so individual tests can add `with_config`, `with_env` or `with_services` overrides before calling `create()`. With a custom builder inside a test, use `#[laravel::test]` without an `Application` argument. Keep direct application construction in tests that exercise lifecycle order or startup failures.

For packages that ship migrations, enable a database driver in dev-dependencies and add `.refresh_database()` to the test builder. Keep a separate test without refreshing when checking that registration alone does not execute migrations. Never share a booted application between tests. If several test files need the same setup, move `configure` and `create` into `tests/common/mod.rs` and use `#[laravel::test(app = common::create)]`.

### Check the package

Run these checks from the package directory:

```
cargo fmt --all -- --check
cargo check --locked --no-default-features
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-targets --all-features
cargo test --locked --doc --all-features
cargo doc --locked --no-deps --all-features
cargo package --locked
```

Set `RUSTDOCFLAGS` to `-D warnings` when running the documentation commands. In POSIX shells, prefix each command with `RUSTDOCFLAGS='-D warnings'`. In PowerShell, first run `$env:RUSTDOCFLAGS = '-D warnings'`.

README.md and all Markdown pages in docs/ participate in rustdoc tests. Setup lines prefixed with `# ` compile and execute but are hidden in rendered rustdoc. Assertions check the examples' results.

Check the minimum supported Rust version:

```
rustup toolchain install 1.99.0 --profile minimal
cargo +1.99.0 test --locked --all-targets --all-features
cargo +1.99.0 test --locked --doc --all-features
```

Check security advisories:

```
cargo install cargo-audit --locked
cargo audit
```

CI runs stable checks on Linux, macOS and Windows, and the MSRV and audit checks on Linux. An audit requires access to the RustSec advisory database.

---
