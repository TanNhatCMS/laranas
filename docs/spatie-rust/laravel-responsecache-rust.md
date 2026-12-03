# laravel-responsecache-rust

- Source URL: https://spatie.be/docs/laravel-responsecache-rust
- Retrieval date: 2026-12-03
- Version: 0.1.1
- Fetch tool: PowerShell Invoke-WebRequest (TinyFish unavailable); HTML content converted to Markdown

---

## 

Source: https://spatie.be/docs/laravel-responsecache-rust/v1/introduction

Cache HTTP responses using framework middleware and a named cache store. Profiles choose
eligible requests and responses; the default profile separates authenticated users and
replaces CSRF tokens so session-enabled forms can use cached markup. Clear related pages
together after content changes without touching cache entries used for jobs or rate limits.

Install from crates.io. Start with [installation](installation-and-setup),
then [register routes and invalidation](usage). The README's example runs as a doctest.

---

## 

Source: https://spatie.be/docs/laravel-responsecache-rust/v1/support-us

You can support our open source work by [buying one of our paid products](https://spatie.be/open-source/support-us).

We appreciate postcards too. You'll find our address on [our contact page](https://spatie.be/about-us).

---

## 

Source: https://spatie.be/docs/laravel-responsecache-rust/v1/installation-and-setup

Requires Rust 1.99 or newer. Install Rust using [rustup](https://rustup.rs/).
Install version 0.1.1 from crates.io:

```
[dependencies]
spatie-laravel-responsecache = "0.1.1"
laravel = { package = "laravel-rust", version = "=0.1.0", default-features = false, features = ["database-sqlite"] }
```

Enable the database or Redis features your application actually uses on `laravel`.
The middleware uses `laravel::cache::store(name)`; it does not create an independent cache.
`memory` is useful for tests but is process-local. Use a shared database or Redis in production.

Configure the named store, its connection, and its application prefix normally. For the database
driver, create the framework cache tables in an application migration using `laravel::cache::tables!()`.
Migration execution is the application's responsibility. All app processes and invalidation jobs
must use the same store, prefix, and response namespace. Do not use failover or read-replica stores.

For shared configuration, container overrides, and the clear command, install `service_provider()`
and attach `CacheResponse::new()` to selected routes. Use the native web group for sessions
and CSRF protection; put authorization and other hit-time policies outside the cache.
See [configuration and hooks](configuration-and-hooks).
The provider uses `spatie-laravel-package-tools` 0.1.0 from crates.io.
No GitHub token is required to install the dependencies.
Never put credentials in Cargo.toml or Cargo.lock.

---

## 

Source: https://spatie.be/docs/laravel-responsecache-rust/v1/usage

### Register routes

Create one cache handle for related responses. Clones use the same named framework cache
store and namespace. Use `routing.routes` for stateless routes or `routing.web` for native
sessions and CSRF protection. Authentication and authorization must run before the cache;
middleware inside a cache hit will not run.

```
use std::time::Duration;
use spatie_responsecache::ResponseCache;

let cache = ResponseCache::new("database", "blog")
    .lifetime(Duration::from_secs(604_800))
    .max_body_bytes(2 * 1024 * 1024)
    .exclude_path("login")
    .exclude_path("register")
    .exclude_path("password/*")
    .exclude_path("search")
    .exclude_path("community*")
    .exclude_path("newsletter/testimonial")
    .exclude_query_parameter("draft");
```

Attach `cache.clone()` to a route or `route.middleware(cache.clone()).group(...)`.
The README has an executable application example. Path exclusions use the framework's
`Request::resembles` matching. Query exclusions decode names and detect bracketed parameters.
An excluded request neither reads nor writes the cache. A zero lifetime disables both operations.

The default profile caches non-AJAX GETs with status 200–399 and text or JSON content types.
It partitions authenticated users using the native user type and ID; all guests share a
partition. Session cookies do not create separate entries. Customize the profile's suffix
when guest output depends on other state, such as a shopping cart. Put private/session-specific
values other than CSRF tokens behind a suitable suffix, replacer or uncached route.

The default `CsrfTokenReplacer` replaces every native session token occurrence before storage
and restores the current session's token on hits, including stale hits. The initial response
retains its body, cookies and extensions. Stored responses strip `Set-Cookie`; outer native
session middleware still issues current cookies on hits. Changed bodies lose ETag and
Content-Length. This does not replace the framework's CSRF validation middleware.

Use `DoNotCacheResponse` before the cache to bypass reads and writes. It can also run inside
the cache to veto storage of a miss, but it cannot affect an existing hit. `Cache-Control: no-store` is not a veto: profiles decide whether those responses are eligible.

Views can use the same middleware. To render explicitly:

```
use laravel::http::Response;

async fn index() -> laravel::Result {
    Ok(Response::new(laravel::view("posts.index", ()).render()?))
}
```

Only the rendered HTTP representation is stored, not arbitrary view metadata in extensions.

### Invalidate after writes

Call `clear` after the database transaction commits, from save/publish actions and scheduled
ad changes. A cache handle constructed separately with the same store and namespace works too.

```
use spatie_responsecache::ResponseCache;

ResponseCache::new("memory", "public-pages").clear().await?;
```

In requests and framework jobs the application context is already active. For external
tools, use `Application::scope`, as the example's test setup does. Failures are returned as
`laravel::Error`; handle or propagate them rather than claim an invalidation succeeded.

Invalidation rotates a random generation in the cache. It never calls `flush` and needs no
tag support. A handler already in flight can finish writing its old generation, but future
requests cannot reach it. Obsolete entries expire using their original TTL. The generation
expires after 30 days; a missing generation gets a new random value, so expired or evicted
generation metadata cannot resurrect old responses. Requests already reading a hit when
`clear` runs may finish returning that hit; this is not a global request barrier.

Use a single authoritative cache backend. A failover store can expose previously invalidated
entries when its primary returns. Read replicas and request memoization can also hide a clear.
Never configure those for this middleware. Use separate namespaces for independent sites,
and the same namespace for all representations that a content change must invalidate.

### Response and key boundaries

The default limit is 2 MiB. Unknown-length streams, bodies with trailers and oversized bodies
bypass storage. Eligible responses retain status, header values other than cookies, and body
bytes. Serialization is binary-safe through the framework repository. Arbitrary response
extensions are not serializable and are not restored on hits.

The default profile accepts `text/*`, `/json` and `+json` content types, including charset
parameters. Use a custom profile for XML feeds served as `application/atom+xml` or
`application/rss+xml`, binary responses or non-GET methods. Headers such as Cache-Control,
Age and Expires do not override the profile. Put downstream freshness policy outside the
cache so it runs again on hits.

The default length-framed SHA-256 key includes URL, HTTP method and profile suffix. Scheme,
host, port, raw query order and duplicates remain distinct after removing configured ignored
query keys. Headers and cookies are not included. Supply a custom hasher for language or
other header-dependent output. The cache cannot infer dependencies on IP, time, randomness,
service bindings or custom extensions. Clear the namespace when deploying changed representations.

Stored response and generation-metadata keys are SHA-256 digests with a short prefix, always
78 ASCII bytes regardless of tag count, namespace length or custom hasher output. Admission
counters use 87 bytes; native flexible-cache metadata uses up to 103 bytes. For a database
store with `VARCHAR(255)` keys, keep the application's cache prefix at most 152 bytes so all
of these keys fit. The v4 key namespace starts cold automatically when upgrading; existing
entries expire normally without a schema change or whole-store flush.

There is no terminable middleware hook in framework 0.1.0: the cache captures the final inner
pipeline response, not changes made by outer middleware after it returns. Keep representation
changes inside the cache and hit-time policies outside it. Ordinary entry read/decode failures
are reported through the framework and treated as misses. Metadata, write, serialization,
replacer, body-read and synchronous flexible-cache failures propagate as framework errors.

Cloud edge cache control and purge calls are separate application concerns. This package
does not call Cloudflare, enqueue jobs, or register production schedules. Its optional
`responsecache:clear` command invalidates only its own configured namespace, never a whole store.

### Tags and specific URLs

Use `.tags(["posts", "homepage"])` on a route cache handle. `clear_tags(&["posts"]).await?`
invalidates any response carrying that tag, preserving unrelated tags and untagged responses.
Global tags in `Config` are included alongside route tags. `clear()` invalidates every tag
partition in the namespace. Native repositories do not expose tags, so this package rotates
tag generations through the existing repository instead of introducing another cache backend.

`forget("/posts/42").await?` invalidates all methods, suffixes and tag partitions of that URL.
Relative URLs resolve against the native application's configured URL. Absolute URLs must
use the same origin and raw query as incoming requests. Ignored query keys are removed too.
`forget_urls(&["/posts/42", "/"]).await?` handles several URLs. Use `clear_tags` for groups
instead of wildcard URL scans.

`forget_request(&request).await?` invalidates only the given request's method, hasher inputs
and suffix, across tags. `hash_for(&request).await?` exposes the same identity. A synthetic
native request can carry `extensions::CacheNameSuffix(String)` to override the profile suffix,
for example when invalidating a specific user's entry without an authenticated request.

Both `clear_tags` and `forget_urls` borrow slices of `String` or `&str`. Pass a `Vec<String>`
by reference without mapping it to another collection. Empty collections need an explicit
element type, such as `Vec::<String>::new()`. For example, after publishing posts:

```
let tags = vec![String::from("posts")];
cache.clear_tags(&tags).await?;
let urls = vec![String::from("/posts/42")];
cache.forget_urls(&urls).await?;
```

### Flexible caching

```
use std::time::Duration;
use spatie_responsecache::ResponseCache;

let cache = ResponseCache::new("memory", "public-pages")
    .lifetime(Duration::from_secs(60))
    .flexible(Duration::from_secs(300));
```

The response is fresh for 60 seconds, then stale for another 300. During grace, the native
repository returns the old response and refreshes it under its own lock in a framework
background task. Beyond grace, the request waits for a new response. Clear operations also
isolate in-flight refreshes in their old generation. This is process-local background work,
not a durable job. Profiles, hooks, body limits and admission rules still apply.
An ineligible synchronous result is returned unchanged and not stored. A rejected background
refresh leaves the old response until expiry and the framework reports the rejected refresh.
Do not rely on background refresh to persist session mutations: the outer session middleware
may already have saved the session before background work finishes.

---

## 

Source: https://spatie.be/docs/laravel-responsecache-rust/v1/configuration-and-hooks

### Provider and typed configuration

The provider registers defaults and a lazy service, not global middleware. Application config
and container bindings override package defaults through the normal framework lifecycle.

```
use laravel::{Application, http::Response};
use spatie_responsecache::{CacheResponse, Config, service_provider};

let app = Application::configure()
    .with_providers(|providers| {
        providers.add(service_provider());
    })
    .with_config(|config, _| {
        config.set(Config {
            store: "memory".into(),
            namespace: "public-pages".into(),
            ..Config::default()
        });
    })
    .with_routing(|routing, _| {
        routing.routes(|route| {
            route.get("/", || async {
                Response::new("

## Blog

").with_header("content-type", "text/html")
            }).middleware(CacheResponse::new());
        });
    })
    .create();
```

`Config` includes:

- `enabled`, `store`, `namespace`, and `lifetime`.

- `grace` for optional flexible caching and `max_body_bytes` for bounded collection.

- `excluded_paths`, `excluded_query_parameters`, and `excluded_request_headers`.

- `bypass` for an exact typed header/value pair. Its value is omitted from debug output.

- `ignored_query_parameters`, defaulting to `utm_source`, `utm_medium`, `utm_campaign`,
`utm_term`, `utm_content`, `gclid` and `fbclid`. Set an empty vector to include every key.

- `tags` for global invalidation groups.

- `minimum_requests` with `count`, fixed-window `lifetime`, and optional separate `store`.

- Optional `DebugHeaders` with configurable status, age, time and key names. Keys are exposed
only when the application's own debug mode is also enabled. Times are Unix seconds.

The provider reads these environment variables during configuration:

- `RESPONSE_CACHE_ENABLED`, default `true`.

- `RESPONSE_CACHE_DRIVER`, default `memory`. Select a shared store in production.

- `RESPONSE_CACHE_NAMESPACE`, default `public-pages`.

- `RESPONSE_CACHE_LIFETIME`, default 604800 seconds.

- `RESPONSE_CACHE_TAG`, optional global tag.

- `RESPONSE_CACHE_MINIMUM_REQUESTS`, default 1.

- `RESPONSE_CACHE_MINIMUM_REQUESTS_LIFETIME`, default 86400 seconds.

- `RESPONSE_CACHE_MINIMUM_REQUESTS_STORE`, optional counter store.

- `CACHE_BYPASS_HEADER_NAME` and `CACHE_BYPASS_HEADER_VALUE`, used together.

- `APP_DEBUG`, which enables default diagnostics.

The native environment validator rejects malformed typed values at startup. No package
operation reads process environment variables at request time.

### Custom policies and representation hooks

Use the traits in `spatie_responsecache::extensions`:

- `CacheProfile` selects requests and responses, enablement, lifetime, and an asynchronous
suffix. The default suffix resolves the native authenticated user identity, or empty for guests.

- `RequestHasher` controls request identity. `DefaultHasher` includes the supplied URL, suffix,
and HTTP method, with length framing to prevent ambiguous concatenations. It ignores headers.

- `Replacer` transforms a stored `CachedResponse` copy with `prepare` and restores it on hits
with `replace`. Both receive the current `Option<&laravel::session::Session>` and can modify
status, headers and binary body. Replacers run in registration order. Changed bodies lose
ETag and Content-Length. The initial response keeps its original body and headers.

- `replacers::CsrfTokenReplacer` is installed by default. `.replacer(...)` appends a hook;
`.replacers(Vec<Arc<dyn Replacer>>)` replaces the complete chain, including that default.

- `Serializer` encodes and decodes a typed `CachedResponse` snapshot stored in the framework
repository. `JsonSerializer` is binary-safe. Preserve all snapshot fields, including the
representation ID and storage time.

For example, use a short-lived policy on news routes:

```
use std::time::Duration;
use laravel::http::Request;
use spatie_responsecache::{ResponseCache, extensions::CacheProfile};

#[derive(Debug)]
struct NewsProfile;

impl CacheProfile for NewsProfile {
    fn should_cache_request(&self, request: &Request) -> bool {
        spatie_responsecache::extensions::CacheAllSuccessfulGetRequests
            .should_cache_request(request) && !request.resembles("news/drafts/*")
    }

    fn should_cache_response(&self, response: &laravel::http::Response) -> bool {
        spatie_responsecache::extensions::CacheAllSuccessfulGetRequests
            .should_cache_response(response)
    }

    fn lifetime(&self, _: &Request, _: Duration) -> Duration {
        Duration::from_secs(30)
    }
}

let cache = ResponseCache::new("memory", "news").profile(NewsProfile);
```

Chain `.hasher(...)`, `.replacer(...)`, and `.serializer(...)` on the same handle. To use
custom hooks with `CacheResponse` and the clear command, bind your configured handle:

```
use laravel::Application;
use spatie_responsecache::{ResponseCache, service_provider};

let cache = ResponseCache::new("memory", "news");
let app = Application::configure()
    .with_providers(|providers| { providers.add(service_provider()); })
    .with_services(move |services| { services.instance(cache); })
    .create();
```

The middleware and command resolve the same overridden `ResponseCache`. Explicit per-route
handles remain independent of that binding. `CacheResponse::new().lifetime(duration).tags(["news"])`
adds route tags and overrides even the profile's lifetime. `.flexible(grace)` enables stale refresh.

Profiles own request/response policy; the base trait's eligibility methods accept everything.
Delegate to `CacheAllSuccessfulGetRequests` when extending its GET/text/JSON policy, as above.
Config exclusions still apply: Livewire and Inertia headers are excluded by default, but replaceable
through `excluded_request_headers`. Zero lifetime disables caching. Bounded-body and trailer
constraints remain in effect for every profile.

`DoNotCacheResponse` before the cache vetoes reads and writes. Inside the cache it vetoes storing
a miss. Keep response-changing middleware inside the cache; authorization, session middleware
and policies that must run on hits belong outside it.

### Events and invalidation commands

Register listeners with native `with_events` or the framework's listener attribute. Events
are `CacheMissed`, `ResponseCacheHit`, `ClearingResponseCache`, `ClearedResponseCache`, and
`ClearingResponseCacheFailed`. Hit payloads include URL, age in seconds, and route/global tags.
Listener failures propagate. Use `laravel::event::fake()` in a `#[laravel::test]` application
to assert dispatches without building another event bus.

With the provider installed, the native command supports:

- `responsecache:clear` to invalidate the configured namespace.

- `responsecache:clear --url /posts/42` for a URL relative to the application's configured URL.

- `responsecache:clear --url https://example.test/posts/42` for all representations of a URL.

- `responsecache:clear --tag posts --tag homepage` for any matching tags.

URL and tag options are mutually exclusive. Backend failures fail the command; it prints
success only after invalidation completes. It never flushes the application's whole store.

---

## 

Source: https://spatie.be/docs/laravel-responsecache-rust/v1/testing

Create integration applications with `Application::configure().for_testing(env!("CARGO_MANIFEST_DIR"))`. It supplies isolated test defaults, including an application key and in-memory sessions and cache. Add scenario settings with `with_env` or `with_envs`, not `replace_env`, which discards those defaults.

Run these checks from the package directory:

```
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-targets --all-features
cargo test --locked --doc --all-features
cargo doc --locked --no-deps --all-features
cargo check --locked --no-default-features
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

Database jobs also run key-length regressions against MySQL 8.4 and MariaDB 11.8 using the
native database cache store and `VARCHAR(255)` primary keys. SQLite runs the same cases with
an explicit length constraint because SQLite does not enforce `VARCHAR` lengths. Cases
include unprefixed and 152-byte-prefixed stores, tags, long custom hashes, admission counters
and stale-refresh metadata and locks.

To run the external database test locally, set `RESPONSE_CACHE_MYSQL_URL` to a disposable
database, using `mysql://` for MySQL or `mariadb://` for MariaDB, then run:

```
cargo test --locked --test database_keys -- --include-ignored
```

The test creates and drops uniquely named tables. It is ignored in ordinary local test runs;
the database CI jobs explicitly include it. Never point it at a production database.

Integration tests create real framework applications and disposable SQLite databases. They send
requests through the actual middleware/router, not a simulated request wrapper. They cover guest
caching, expiry, invalidation isolation, native per-user partitions, request key distinctions,
custom response policies and binary replay. Session form tests rotate CSRF tokens, check fresh
and stale hits, and submit through the native CSRF middleware with both valid and old tokens.
They verify guest sessions share markup without sharing tokens and targeted invalidation preserves
other users' entries. They need no production credentials or services.
The hook suite adapts upstream profile, hasher, tagging, command, replacer, minimum-request,
and debug-header cases. It also tests native event fakes and actual container overrides through
HTTP requests. Flexible-cache tests coordinate background refreshes and check fresh, stale,
expired, and ineligible responses. No model or job is owned by this package.
The package and package-tools dependencies are available from crates.io.
Run `cargo package --locked` to verify a registry archive. Publishing and deployments are not part of these checks.

---

## 

Source: https://spatie.be/docs/laravel-responsecache-rust/v1/changelog

See the [changelog on GitHub](https://github.com/spatie/laravel-responsecache-rust/blob/main/CHANGELOG.md).

---
