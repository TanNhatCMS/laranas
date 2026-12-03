# laravel-query-builder-rust

- Source URL: https://spatie.be/docs/laravel-query-builder-rust
- Retrieval date: 2026-12-03
- Version: 0.1.0
- Fetch tool: PowerShell Invoke-WebRequest (TinyFish unavailable); HTML content converted to Markdown

---

## 

Source: https://spatie.be/docs/laravel-query-builder-rust/v1/introduction

- Apply JSON:API-style filters, sorts and includes to native Laravel queries.

- Install [`spatie-laravel-query-builder` 0.1.0 from crates.io](https://crates.io/crates/spatie-laravel-query-builder).

Start with a native model query and explicit request data:

```
let request = QueryBuilderRequest::from_query("filter[name]=John&sort=-score")?;
let users = QueryBuilder::new(User::query(), request)
    .allowed_filters([AllowedFilter::partial("name", User::name)])
    .allowed_sorts(["score"])
    .get().await?;
```

- 

In an HTTP handler, replace `from_query` with `QueryBuilderRequest::from_request(&request)`, using Laravel's `http::Request`. The URL query remains separate from JSON/form body input.

- 

Laravel owns SQL, model hydration, relations and pagination. `build()` returns a native query for further operations.

- 

Begin with [installation](installation-setup), then read about [filtering](features/filtering), [sorting](features/sorting), [relationships](features/including-relationships), and [fields](features/selecting-fields).

---

## 

Source: https://spatie.be/docs/laravel-query-builder-rust/v1/requirements

- Rust 1.99 or newer, edition 2024, and `laravel-rust` 0.1.0.

- Select a database driver through Laravel's features.

- A C compiler when selecting bundled SQLite.

- Database work runs asynchronously inside Laravel's application context.

- Tests execute against SQLite. Other database drivers are not tested by this package.

- Install version 0.1.0 from crates.io.

---

## 

Source: https://spatie.be/docs/laravel-query-builder-rust/v1/about-us

[Spatie](https://spatie.be) is a webdesign agency based in Antwerp, Belgium.

Open source software is used in all projects we deliver. Laravel, Nginx, Ubuntu are just a few
of the free pieces of software we use every single day. For this, we are very grateful.
When we feel we have solved a problem in a way that can help other developers,
we release our code as open source software [on GitHub](https://spatie.be/opensource).

---

## 

Source: https://spatie.be/docs/laravel-query-builder-rust/v1/installation-setup

Install version 0.1.0 from crates.io.

```
[dependencies]
laravel = { package = "laravel-rust", version = "=0.1.0", default-features = false, features = ["database-sqlite"] }
spatie-laravel-query-builder = "0.1.0"
```

- Cargo downloads Laravel and package-tools from crates.io.

- Configure the application's database connection and migrations normally.

- Execute queries inside a Laravel HTTP request, command or `Application::scope`.

Package settings are caller-owned. Pass `.config(config)` to each builder:

```
use spatie_query_builder::{Config, Parameters};

let config = Config {
    delimiter: "|".into(),
    parameters: Parameters { sort: "order".into(), ..Parameters::default() },
    ..Config::default()
};
```

- Parameter names default to `filter`, `sort`, `include`, `fields`, and `append`, with a comma delimiter.

- Set `parameters.filter` to `None` to read top-level filter parameters.

- `filter_value_splitting_enabled` controls splitting for filters only.

- The three `disable_invalid_*_query_exception` flags ignore unknown filters, sorts or includes without granting access to them. Fields always require an exact allowlist.

### Typed application configuration

Register the package-tools provider when multiple handlers share environment-backed settings:

```
use laravel::Application;
use spatie_query_builder::{Config, service_provider};

let app = Application::configure()
    .with_providers(|providers| {
        providers.add(service_provider());
    })
    .create();
```

- Read `laravel::config().section::<Config>().clone()` inside an application context and pass it to `.config(...)`. A handler can also take a native `laravel::config::Section<Config>` argument.

- Application `with_config` callbacks run after provider defaults and can replace or adjust the typed section.

- Query builders never read global configuration implicitly. The provider is optional when you pass settings directly.

- No installation command or generated configuration file is required.

`Config::from_env` reads these variables through Laravel's environment reader:

- `QUERY_BUILDER_DELIMITER` defaults to `,`.

- `QUERY_BUILDER_FILTER_PARAMETER`, `QUERY_BUILDER_SORT_PARAMETER`, `QUERY_BUILDER_INCLUDE_PARAMETER`, `QUERY_BUILDER_FIELDS_PARAMETER`, and `QUERY_BUILDER_APPEND_PARAMETER` default to the corresponding names above.

- `QUERY_BUILDER_FILTER_VALUE_SPLITTING_ENABLED` defaults to `true`.

- `QUERY_BUILDER_DISABLE_INVALID_FILTER_QUERY_EXCEPTION`, `QUERY_BUILDER_DISABLE_INVALID_SORT_QUERY_EXCEPTION`, and `QUERY_BUILDER_DISABLE_INVALID_INCLUDE_QUERY_EXCEPTION` default to `false`.

- `QUERY_BUILDER_CONVERT_FIELD_NAMES_TO_SNAKE_CASE` defaults to `false`.

Invalid boolean values in application configuration fail startup through Laravel's normal environment validation. Set `parameters.filter = None` in code when filters should use top-level parameters.

- The Cargo package name is `spatie-laravel-query-builder`; Rust imports use `spatie_query_builder`.

- The package enables the framework's database API without selecting a driver. Enable `database-sqlite`, `database-mysql`, or `database-postgres` on the application's Laravel dependency.

---

## 

Source: https://spatie.be/docs/laravel-query-builder-rust/v1/support-us

We invest a lot of resources into creating [best in class open source packages](https://spatie.be/open-source). You can support us by [buying one of our paid products](https://spatie.be/open-source/support-us).

We highly appreciate you sending us a postcard from your hometown, mentioning which of our package(s) you are using. You'll find our address on [our contact page](https://spatie.be/about-us). We publish all received postcards on [our virtual postcard wall](https://spatie.be/open-source/postcards).

---

## 

Source: https://spatie.be/docs/laravel-query-builder-rust/v1/questions-issues

Find yourself stuck using the package? Found a bug? Do you have general questions or suggestions for improving the query builder? Feel free to [create an issue on GitHub](https://github.com/spatie/laravel-query-builder-rust/issues), we'll try to address it as soon as possible.

If you've found a bug regarding security please mail [freek@spatie.be](mailto:freek@spatie.be) instead of using the issue tracker.

---

## 

Source: https://spatie.be/docs/laravel-query-builder-rust/v1/changelog

All notable changes to laravel-query-builder-rust are documented [on GitHub](https://github.com/spatie/laravel-query-builder-rust/blob/main/CHANGELOG.md).

---

## 

Source: https://spatie.be/docs/laravel-query-builder-rust/v1/testing

Run from the package directory:

```
./scripts/check
rustup toolchain install 1.99.0 --profile minimal
cargo +1.99.0 test --locked --all-targets
cargo +1.99.0 test --locked --doc
```

- `check` validates guide links, formatting, strict Clippy, integration tests, executable guide examples and API docs. Compiler and rustdoc warnings are errors.

- Clippy checks unnecessary clones and collections, error documentation and Markdown identifiers in addition to its default lints. Public items require documentation and `Debug` implementations.

- `build.rs` discovers every Markdown guide recursively, so new guide examples join the doctest suite automatically. The README is also included in rustdoc.

- `tests/common/mod.rs` boots a Laravel application with `refresh_database`, native model creation through `create!` and migrations from `tests/migrations`.

- Each application uses an isolated in-memory SQLite database. HTTP tests use Laravel's request dispatcher, router and middleware without opening a socket. No database adapter or framework fake is used.

The fixture uses the package's current directory (`for_testing("./")`) as its application base. Keep the trailing forward slash: Laravel 0.1.0 rebases SQLx's generated in-memory filename against this base, and Windows drive prefixes or backslash separators make SQLx 0.9.1 panic while serializing its connection URL. The relative forward-slash base avoids that upstream issue without replacing SQLite, skipping Windows tests or patching the framework.

- 

Query tests cover URL/body isolation, allowlists, literal wildcard and SQL-shaped input, bound filter values, aliases, custom callbacks and native subject constraints.

- 

Filter tests compare fixed and dynamic operators on both sides of a boundary, assert typed validation errors and exercise recursive ignored values and grouped conditions.

- 

Relationship tests load nested and per-parent constrained relations, belongs-to models and aggregates. Retrieval tests cover sparse table results and native pagination.

- 

Request property tests check URL encoding round trips. Boundary tests assert nesting and array limits, including the largest accepted values.

- 

Configuration tests register the package-tools provider, check environment-backed settings and application overrides, and reject malformed boolean environment values at startup.

- 

Other public API tests cover independent query clones, trusted default sorting, field conversion and a caller-defined model with a custom table and named connection.

- 

CI runs the checks on stable Rust for Linux, macOS and Windows, plus Rust 1.99 on Linux. No crates.io publish step runs.

- 

For a standalone docs build, select a native database driver explicitly:

```
RUSTDOCFLAGS='-D warnings' cargo doc --locked --no-deps --features laravel/database-sqlite
```

Dependency checks require `cargo-audit` and `cargo-machete`:

```
cargo install cargo-audit cargo-machete --locked
./scripts/check-dependencies
```

The audit reads the committed lockfile and RustSec advisory database. It does not patch or suppress upstream framework advisories.

---
