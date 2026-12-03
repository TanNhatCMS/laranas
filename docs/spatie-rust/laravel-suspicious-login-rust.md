# laravel-suspicious-login-rust

- Source URL: https://spatie.be/docs/laravel-suspicious-login-rust
- Retrieval date: 2026-12-03
- Version: 0.1.1
- Fetch tool: PowerShell Invoke-WebRequest (TinyFish unavailable); HTML content converted to Markdown

---

## 

Source: https://spatie.be/docs/laravel-suspicious-login-rust/v1/introduction

- 

Record successful and rejected logins, score successful attempts and decide how to respond.

- 

Database models, the service provider, events, cached HTTP lookups and queued mail use framework services.

- 

The first successful login establishes device/IP context. Later successful, unblocked logins remain familiar even when they trigger warnings.

- 

Failed or blocked observations never establish familiarity. A low score does not prove that a login is safe.

- 

Framework 0.1.0 has no authentication lifecycle hook. Call the package's helper in every login handler; it delegates to the framework guard. Direct guard calls are not captured.

- 

Applications that own authentication can record separately, but must end any session whose returned attempt is blocked.

Continue with [installation](installation-and-setup), [usage](usage), [detection](detection) and [customization](customization).

---

## 

Source: https://spatie.be/docs/laravel-suspicious-login-rust/v1/support-us

You can support our open source work by [buying one of our paid products](https://spatie.be/open-source/support-us).

We appreciate postcards too. You'll find our address on [our contact page](https://spatie.be/about-us).

---

## 

Source: https://spatie.be/docs/laravel-suspicious-login-rust/v1/installation-and-setup

- Requires Rust 1.99 or newer and `laravel-rust =0.1.0`.

- Install version 0.1.1 from crates.io.

```
[dependencies]
spatie-laravel-suspicious-login = { version = "0.1.1", features = ["mysql"] }
```

- No database driver is enabled by default. Select `sqlite`, `mysql` or `postgres` to match the application, or select the matching `database-*` feature directly on its Laravel dependency.

- When upgrading from 0.1.0 to 0.1.1 with SQLite, add `features = ["sqlite"]`. This patch release changes default features. The existing feature names, authentication entry points, model, fingerprint and queued-mail overrides are unchanged.

- Native model connections determine storage; the default model uses the application's default database.

- History queries use the write connection to avoid replica lag changing assessments.

### Provider and migration

```
use spatie_suspicious_login::{DeviceCookie, service_provider};

let app = laravel::Application::configure()
    .with_providers(|providers| { providers.add(service_provider()); })
    .with_middleware(|middleware, _| {
        middleware.web(|web| { web.append(DeviceCookie); });
    });
```

- The provider sets typed environment defaults, registers a lazy singleton and validates configuration during boot.

- Application config overrides run after package defaults.

- The provider never creates tables or chooses account providers or routes.

Add an application-owned migration:

```
use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction) -> laravel::Result {
    spatie_suspicious_login::migrate(tx).await
}
```

- 

Register this with normal application migration discovery. It creates `suspicious_login_attempts` with account identifiers, success/blocked flags, indexed `observed_at` Unix seconds and the serialized observation in `data`.

- 

A custom model can use `migrate_table(tx, "custom_table")` on its selected connection. No migration executes on provider boot.

- 

`DeviceCookie` must run inside `EncryptCookies`. Never exempt `suspicious_login_device` from encryption. Configure an application key.

- 

The cookie is HttpOnly, SameSite=Lax, secure for HTTPS requests, and lasts 365 days. A stolen cookie is not proof of identity; a cleared cookie looks like a new device.

- 

The stateless `UserAgentFingerprinter` does not need this middleware.

- 

Restrict framework trusted proxies to known networks. The package uses `Request::ip()` and never parses forwarded addresses itself.

- 

Enable Cloudflare location headers only when your edge removes untrusted incoming headers and supplies its own.

### Updating an earlier checkout

- Replace matches on `Error::InvalidDriver(String)` with `UnknownLocationDriver`, `UnknownReputationSource`, `MissingAbuseIpDbKey` or `MaxMindDatabase { path, source }`.

- Change the Cargo dependency name from `spatie-suspicious-login` to `spatie-laravel-suspicious-login` and regenerate the lockfile. Imports remain `spatie_suspicious_login`.

- Replace provider instances such as `SuspiciousLogin::default()` with `service_provider()`. Put configuration in the application's `with_config` callback.

- Replace the old table before using the new schema, or write an application data migration. The old `created_at`/`trusted` layout and serialized reason enum are not read by the new model. Back up history before migrating; the package never drops or converts it automatically.

- The explicit `trust` API is removed. Successful, unblocked observations establish familiarity. Blocked and failed attempts never do.

- Warning actions now queue native mail. Configure a queue connection and worker for durable asynchronous delivery. A sync connection runs immediately.

- Defaults now include location lookups. Set `SUSPICIOUS_LOGIN_GEOLOCATION=null` if sending IPs to ipinfo is not appropriate for your application.

---

## 

Source: https://spatie.be/docs/laravel-suspicious-login-rust/v1/usage

### Monitor authentication

- Implement `LoginUser::suspicious_login_email` on your native `Authenticatable` account. Return an application-approved email address, or `None` to skip warnings.

- Inject the monitor in every login handler. Pass validated, bounded identifiers and keep application rate limiting enabled.

- Use the helper's last argument for remember-me. The framework guard still validates credentials, rotates sessions and manages remember cookies.

```
use laravel::{auth::Auth, container::Inject, hash::Password, http::Request};
use spatie_suspicious_login::{LoginUser, SuspiciousLogin};

async fn authenticate(
    monitor: Inject,
    auth: Auth,
    request: Request,
    identifier: &str,
    password: &Password,
) -> laravel::Result {
    monitor.attempt(&auth, &request, identifier, password, false).await
}
```

- For verified social/passwordless identities, call `monitor.login(&auth, &request, &user, remember).await?`. Never pass an unverified form identity.

- Rejected credentials retain the framework validation response. The guard does not expose the rejected account, so helper failures contain the identifier but no user ID.

- Passwords never enter observation or event payloads.

- Direct guard calls, API/request guards and session/remember restoration are not observed automatically.

### Record an observation

- `record_success(&user, &request, LoginOptions::default()).await?` assesses, persists and runs actions.

- `record_failed::<User>(known_user, &request, options).await?` records without checks, lookups, policy resolution or warnings. Supply a known account when your authentication provider exposes it.

- `LoginOptions` accepts guard labels, non-secret identifiers and JSON properties. Explicit properties override `Config::properties`.

- These methods remain available when `Config::enabled` is false; that flag bypasses only the login helpers.

- Manual recording does not own authentication. Check the returned `blocked` flag and terminate a blocked session yourself.

- `assess(&mut attempt).await?` fills scores and reasons without persistence, events, geolocation or actions. Reputation checks can still use their configured backend.

- `attempts_for::<User>(&user_id).await?` returns account history, oldest first. Timestamp ties use attempt ID ordering. Unknown-user failures cannot be returned by account ID.

### Handle events and actions

Native events run in this order:

- `LoginAttemptRecorded`, after persistence, for successes and failures.

- `SuspiciousLoginDetected`, for medium/high successes, before actions.

- `SuspiciousLoginBlocked`, after blocked status is saved, before helper logout.

- Register normal `Event<T>` listeners in `with_events`. Listeners can inject native services.

- Payloads own snapshots. Recorded/detected snapshots precede any later blocking.

- The helper logs out blocked sessions even if a blocked-event listener fails.

- `Action::Block` stops later actions. Put notifications first to send them before blocking, or put blocking first when logout must precede potentially failing work.

### Delivery and errors

- Warning actions queue the selected native mailable. Configure a framework queue connection and worker for asynchronous delivery; a sync connection runs immediately.

- The default plain-text message contains the application name, time, IP, location, browser and reasons. Escape untrusted values in custom HTML messages.

- Database, event and queue errors propagate. Persistence happens before events and delivery; earlier actions are not rolled back.

- A delivery failure does not undo a successful guard login unless a block action has completed. Do not retry the whole login after delivery failure. There is no outbox or exactly-once guarantee.

- Setup returns typed `spatie_suspicious_login::Error` variants. Framework operations retain their original error types.

### Daily cleanup

- Retention defaults to 365 days. The cutoff is inclusive.

- Schedule pruning in the application:

```
use laravel::container::Inject;
use spatie_suspicious_login::SuspiciousLogin;

laravel::Application::configure().with_schedule(|schedule, _| {
    schedule.call(|monitor: Inject| async move {
        monitor.prune().await?;
        Ok::(())
    }).name("suspicious-login:prune").daily();
});
```

- Run `schedule:run` through the application's scheduler process.

- Pruning deletes only selected-model history, not users or sessions. Deleted observations no longer inform assessments.

---

## 

Source: https://spatie.be/docs/laravel-suspicious-login-rust/v1/detection

### Default policy

`Policy::default()` evaluates these rules in order:

- 

New device, 25 points. Requires successful, unblocked history and an unfamiliar fingerprint.

- 

New IP, 10 points. Requires successful, unblocked history and an unfamiliar client IP.

- 

New country, 30 points. Requires earlier known countries.

- 

Impossible travel, 60 points. Compares the latest known coordinates; ignores distances below 300 km and flags speed above 900 km/h.

- 

Failed attempts, 30 points. At least five failures for the account or its login identifier within 15 minutes.

- 

Credential stuffing, 40 points. At least five distinct rejected identifiers from this IP within 60 minutes.

- 

Suspicious user agent, 20 points. Missing user agents and known automation clients are flagged.

- 

Scores are capped at 100. Medium is 40 through 69; high is 70 and above. Both levels queue warnings by default, without blocking.

- 

Every unblocked success becomes familiar context. Failed, blocked, future and other-account observations do not establish familiarity.

- 

Failure windows and count thresholds are inclusive.

### Policies and extra checks

```
use spatie_suspicious_login::{checks::Rule, policy::{Action, Policy}};

let mut policy = Policy::default();
policy.checks.push(Rule::Country {
    score: 80,
    allowed: vec![],
    blocked: vec!["KP".into()],
}.shared());
policy.on_high = vec![Action::Notify, Action::Block];
```

Additional rules support:

- 

`MultipleCountries`, with a configurable recent-history window.

- 

`UnusualTime`, with minimum history, circular hour tolerance across midnight and an IANA timezone. It examines at most 100 prior successful, unblocked observations. Pass the application's timezone explicitly.

- 

`IpReputation`, with a Tor toggle and an inclusive abuse-confidence threshold.

- 

`Country`, with case-insensitive allow/block lists; blocking takes precedence. Unknown location does not trigger country checks.

- 

`Policy::monitor_only()` retains checks without actions. `Policy::none()` records without assessment, geolocation or reputation.

- 

Customize scores, thresholds and rule options directly. Medium may be zero; it must remain below high.

- 

Implement `checks::Check` for custom async checks and `policy::LoginAction` for application actions. Checks return `Option<Reason>` with a name, score and explanation. Use native services inside extensions.

- 

`Config::policy_resolver` selects a policy after properties are attached; failed logins never call it. Each selected policy is validated before use.

### Location and reputation

- 

`Geolocation::default()` uses ipinfo without a token, caching public IP locations for seven days. A token is optional. HTTPS lookup timeout is two seconds.

- 

Cloudflare reads `CF-IPCountry`, city and coordinate headers. `XX` means unknown. Request-specific headers are not cached. Enable only behind a proxy that supplies trusted headers.

- 

MaxMind reads the selected local City database. Startup fails with its path when the database is missing or invalid.

- 

Null drivers skip lookups and cached evidence. Application implementations of `Locator` and `ReputationLookup` can supply custom backends.

- 

Tor downloads and caches an exit list for an hour. AbuseIPDB uses the configured API key. Per-IP reputation defaults to a one-day cache.

- 

Private/reserved addresses never reach external backends. Connection failures and non-success HTTP statuses yield unknown evidence; malformed successful JSON and configuration errors propagate.

- 

IP location is approximate. VPNs, shared networks and mobile address changes create false positives.

- 

Unknown evidence is not a clean reputation result; low scores are not authentication guarantees.

- 

Concurrent first logins are not serialized.

---

## 

Source: https://spatie.be/docs/laravel-suspicious-login-rust/v1/testing

### Fake geolocation

- Use the framework HTTP fake and prevent stray requests. Keep its guard alive until assertions finish.

- Run the lookup inside your application's test context. This example creates an isolated application:

```
use laravel::{Application, http::client};
use spatie_suspicious_login::drivers::Geolocation;

let app = Application::configure()
    .for_testing(env!("CARGO_MANIFEST_DIR"))
    .create();
app.scope(async || -> laravel::Result {
    let http = client::fake()
        .with("ipinfo.io/*", serde_json::json!({"country": "BE", "city": "Antwerp"}))
        .prevent_stray_requests();

    let location = Geolocation::default()
        .locate("81.82.83.84".parse()?, None).await?
        .expect("the fake provides a location");

    assert_eq!(location.country, "BE");
    http.assert_sent_count(1);
    Ok(())
}).await?;
```

### Package checks

Run these checks from the package directory:

```
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-targets --all-features
cargo test --locked --doc --all-features
cargo doc --locked --no-deps --all-features
bash scripts/check-package
```

Run `python3 scripts/check-features.py` to inspect a driver-neutral dependency graph and
compile isolated PostgreSQL-only and MySQL-only consumers. It rejects transitive SQLite and UI features without including
this package's test-only SQLite dependency. These checks do not execute a database server.
Laravel 0.1.0 requires at least one database driver to compile database support.
docs.rs explicitly selects SQLite for its documentation build, without enabling a
driver for consuming applications.

- 

Set `RUSTDOCFLAGS` to `-D warnings` for documentation checks. In POSIX shells, prefix commands with `RUSTDOCFLAGS='-D warnings'`. In PowerShell, first run `$env:RUSTDOCFLAGS = '-D warnings'`.

- 

Clippy enables `all` and `pedantic`. CI rejects warnings; the native async test-hook signature has one documented lint exception.

- 

README.md and every Markdown guide participate in rustdoc tests. Setup lines prefixed with `# ` execute but are hidden in rustdoc. Assertions check example results.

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

- 

CI runs stable checks on Linux, macOS and Windows, and MSRV and audit checks on Linux.

- 

The audit requires access to the RustSec advisory database.

- 

Integration tests use isolated SQLite databases, model-backed users, real session guards, event listeners and mail fakes.

- 

Geolocation and reputation use local fixtures or HTTP fakes with stray requests blocked. Tests do not query external IP/account APIs or send real mail.

- 

All-feature compilation does not prove MySQL/PostgreSQL runtime behavior. Check individual feature selections too:

```
cargo check --locked --lib --no-default-features --features sqlite
cargo check --locked --lib --no-default-features --features mysql
cargo check --locked --lib --no-default-features --features postgres
```

- `scripts/check-package` builds an archive from Cargo's selected source files and runs its tests and doctests. It publishes nothing.

- The current package line is 0.1.1 and uses the published package-tools 0.1 API; `cargo package --locked --features sqlite` can verify a registry archive too.

- Keep README rustdoc inclusion and recursive guide discovery in `build.rs` when adding guides.

---

## 

Source: https://spatie.be/docs/laravel-suspicious-login-rust/v1/changelog

See the [changelog on GitHub](https://github.com/spatie/laravel-suspicious-login-rust/blob/main/CHANGELOG.md).

---

## 

Source: https://spatie.be/docs/laravel-suspicious-login-rust/v1/customization

### Typed config and environment

- Override the typed section after provider defaults:

```
use spatie_suspicious_login::{Config, drivers::Geolocation, policy::Policy, service_provider};

let app = laravel::Application::configure()
    .with_providers(|providers| { providers.add(service_provider()); })
    .with_config(|config, _| {
        config.set(Config {
            policy: Policy::monitor_only(),
            geolocation: Geolocation::disabled(),
            queue: Some("security".into()),
            ..Config::default()
        });
    });
```

Environment defaults use the framework's validated `Env` reader:

- 

`SUSPICIOUS_LOGIN_ENABLED`, default `true`.

- 

`SUSPICIOUS_LOGIN_MEDIUM_THRESHOLD` / `SUSPICIOUS_LOGIN_HIGH_THRESHOLD`, defaults `40` / `70`.

- 

`SUSPICIOUS_LOGIN_RETENTION_DAYS`, default `365`, must be positive and fit the stored time range.

- 

`SUSPICIOUS_LOGIN_MAILER`, `SUSPICIOUS_LOGIN_QUEUE_CONNECTION`, `SUSPICIOUS_LOGIN_QUEUE`, unset for application defaults.

- 

`SUSPICIOUS_LOGIN_GEOLOCATION`, one of `ipinfo`, `cloudflare`, `maxmind`, `null`; default `ipinfo`.

- 

`IPINFO_TOKEN`, optional; `MAXMIND_DATABASE_PATH`, default `storage/app/geoip/GeoLite2-City.mmdb`.

- 

`SUSPICIOUS_LOGIN_LOCATION_CACHE_TTL`, default `604800` seconds.

- 

`SUSPICIOUS_LOGIN_IP_REPUTATION`, one of `null`, `tor`, `abuseipdb`; default `null`.

- 

`ABUSEIPDB_KEY`, required for AbuseIPDB; `SUSPICIOUS_LOGIN_TOR_URL`, default `https://check.torproject.org/torbulkexitlist`.

- 

`SUSPICIOUS_LOGIN_REPUTATION_CACHE_TTL`, default `86400` seconds.

- 

Invalid typed environment values fail framework validation rather than silently accepting defaults.

- 

Tokens are redacted from driver debug output. Keep secrets in environment configuration, not source control.

- 

Invalid setup returns `Error::UnknownLocationDriver`, `Error::UnknownReputationSource`, `Error::MissingAbuseIpDbKey` or `Error::MaxMindDatabase`. The database variant includes its path and original error source.

- 

`Config::properties` receives the request and optional encoded account ID. It returns JSON metadata before policy selection. Explicit `LoginOptions::properties` take precedence.

- 

Read nested keys with `attempt.property("tenant.region")`. Never include passwords or access tokens.

### Selected types

- 

`service_provider_with::<M, F, W>(fingerprinter)` binds `SuspiciousLogin<M, F, W>`. Inject that exact monitor type in your handlers.

- 

Default type parameters are `AttemptRecord`, `CookieFingerprinter` and `SuspiciousLoginMail`.

- 

`M` implements `AttemptModel` on a native `#[model]` with a string primary key. Implement `insert_attempt`, `mark_blocked`, `attempts_query` and `attempt`. Use native create/update/query APIs so normal model defaults, table/connection settings and hooks remain available. Pruning is a native bulk delete and does not run per-record delete hooks.

- 

The query must expose `id`, `user_type`, `user_id`, `successful`, `blocked` and `observed_at`; the supplied migration also stores `identifier` and JSON `data`. Decode persisted blocked status in `attempt`. All recording, history, failures, assessment updates and pruning use this selected model.

- 

`F` implements `Fingerprinter`. `UserAgentFingerprinter` strips dotted versions before hashing, so browser updates remain familiar without cookies. Equal user agents on different devices are indistinguishable. Cookie fingerprints are random identities protected by native encryption.

- 

`W` implements the native `Mailable` trait plus `WarningMail::for_attempt`. Build any native plain-text or view-backed message. Escape untrusted data when rendering HTML. Its optional `queue_connection()` and `queue()` overrides take precedence over package settings. `Config::mailer` chooses a native mailer.

- 

The integration suite contains a complete custom model on a separate connection, stateless fingerprinter and native mailable. It exercises them through real login requests, queued-mail assertions and pruning.

- 

For a custom block response, replace `Policy::blocked_response` with a function returning `laravel::Error`. Helpers still persist blocked status and log out before returning it.

- 

To avoid blocking, omit `Action::Block`.

---
