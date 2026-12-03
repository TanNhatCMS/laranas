# laravel-medialibrary-rust

- Source URL: https://spatie.be/docs/laravel-medialibrary-rust
- Retrieval date: 2026-12-03
- Version: 0.1.2
- Fetch tool: PowerShell Invoke-WebRequest (TinyFish unavailable); HTML content converted to Markdown

---

## 

Source: https://spatie.be/docs/laravel-medialibrary-rust/v1/introduction

- Complete [application setup](installation-setup), derive a persisted model's owner with `HasMedia::media_owner`, then add a file:

```
let owner = article.media_owner()?;
let media = library.add_media(&owner, &path_to_file)?
    .preserving_original()
    .to_media_collection("images", None).await?;
let url = library.get_url(&media, "").await?;
```

- Define collections and conversions on [ORM models](basic-usage/preparing-your-model), or register definitions directly on a library.

- Run the native queue worker for conversions and file cleanup. Files use the application's named disks.

- Add [temporary uploads and form components](temporary-uploads) for session-bound upload, validation and collection editing.

- Read [requirements](requirements) and [delivery guarantees](storage-and-delivery) before deploying.

---

## 

Source: https://spatie.be/docs/laravel-medialibrary-rust/v1/support-us

- Support our [open source work](https://spatie.be/open-source) by [buying one of our paid products](https://spatie.be/open-source/support-us).

- Send a postcard mentioning the packages you use. Find our address on the [contact page](https://spatie.be/about-us), and received postcards on our [postcard wall](https://spatie.be/open-source/postcards).

---

## 

Source: https://spatie.be/docs/laravel-medialibrary-rust/v1/installation-setup

- Install Rust 1.99+ and use `laravel-rust = 0.1.0`.

- Add the crates.io dependency to your application:

```
[dependencies]
laravel = { package = "laravel-rust", version = "=0.1.0", features = ["database-sqlite"] }
spatie-laravel-medialibrary = "0.1.2"
```

- 

The package enables Laravel's backend-neutral `database` feature. Select `database-sqlite`, `database-postgres` or `database-mysql` on your application's Laravel dependency; SQLite above is an example, not a package requirement.

- 

Image and Media Library use the same crates.io Image Optimizer dependency. No workspace-root patch is needed.

- 

Register `service_provider()` through `with_providers`. Package Tools registers media migrations, the library singleton, defaults, embedded browser assets and maintenance commands.

- 

Configure the application's database and named disks:

```
use laravel::{Application, config::{database::ConnectionConfig, filesystems::LocalDisk}};
use spatie_medialibrary::service_provider;

let app = Application::configure()
    .with_providers(|providers| { providers.add(service_provider()); })
    .with_config(|config, _| {
        config.database.default = "primary".into();
        config.database.add_connection("primary", ConnectionConfig::new("sqlite://storage/app.sqlite?mode=rwc"));
        config.filesystems.add_disk("public", LocalDisk::new("storage/media").mount("/media").public());
    })
    .create();
```

- Run the application's `migrate --force` command before ingestion. The package creates `media` and `temporary_uploads`.

- Migrations ship in the crate and run alongside application migrations. The package build script watches the migration directory, including file additions, edits and renames; consuming applications do not copy package migrations.

- Install the framework's `jobs` and `failed_jobs` migrations when using its database queue. See the [tested application migrations](https://github.com/spatie/laravel-medialibrary-rust/tree/main/tests/support/migrations).

- Call async I/O methods within an HTTP handler, console command, job or `app.scope(async || { ... }).await`:

```
let media = library.add_media_from_string(&your_model, "hello")
    .to_media_collection("documents", None).await?;
assert_eq!(library.download(&media, "").await?.bytes, b"hello");
```

- Resolve `MediaLibrary` from the application container for shared configuration. Set its `Config` section in `with_config`, or register a configured instance for custom strategies and definitions. HTTP handlers, workers and maintenance commands must use the same configuration.

- Defaults are the `public` disk, a 10 MiB input limit, queued conversions on `media`, and tiny responsive placeholders. Set `Config::conversions_disk` for a separate derivative disk.

### Environment

- 

The provider reads environment variables through the native `Env` parser. Invalid typed values fail application startup.

- 

`MEDIA_DISK` and optional `MEDIA_CONVERSIONS_DISK` select configured native disks.

- 

`MEDIA_MAX_FILE_SIZE` sets the input limit in bytes.

- 

`MEDIA_QUEUE_CONNECTION` selects a native queue connection, or uses the application's default when absent.

- 

`MEDIA_QUEUE` sets the queue name, defaulting to `media`.

- 

`QUEUE_CONVERSIONS_BY_DEFAULT` defaults to `true`. Explicit `queued()` and `non_queued()` definitions take precedence.

- 

`MEDIA_VERSION_URLS` defaults to `false`; `MEDIA_TINY_PLACEHOLDERS` defaults to `true`.

- 

Override environment defaults in application configuration:

```
use laravel::Application;

let app = Application::configure()
    .with_providers(|providers| { providers.add(service_provider()); })
    .with_config(|config, _| {
        let mut media = config.section::().clone();
        media.queue_name = "images".into();
        media.queue_connection = Some("database".into());
        config.set(media);
    })
    .create();
```

- Configure strategies and definitions on a mutable library, then register it through `with_services`. Registration methods return `&mut Self`; fallible registrations return `Result<&mut Self>`:

```
library.path_generator(DefaultPathGenerator { prefix: "media".into() })
    .file_namer(DefaultFileNamer)
    .register_model(&article)?
    .register_collection(&your_model.kind, Collection::new("documents"));
```

- See [custom models](advanced-usage/using-your-own-model) and [custom jobs](advanced-usage/maintenance#custom-jobs) for replacement types.

### Setting up a queue

- Run `queue:work --queue=media` for serialized conversion and cleanup jobs.

- Immediate definitions run after the current transaction commits. Deferred scheduling is rejected. See [maintenance](advanced-usage/maintenance) and [delivery guarantees](storage-and-delivery).

### Optimization tools

- Install native optimizers separately, or use `non_optimized()` on a conversion.

- Install ImageMagick 7 for advanced filters and animated images, Poppler for PDFs, and FFmpeg for video. See [requirements](requirements).

---

## 

Source: https://spatie.be/docs/laravel-medialibrary-rust/v1/questions-issues

- Report bugs with your Rust version, a minimal reproduction, and the collection, conversion and disk configuration. Do not include private media or credentials.

- Send security reports to [freek@spatie.be](mailto:freek@spatie.be), not a public issue tracker.

---

## 

Source: https://spatie.be/docs/laravel-medialibrary-rust/v1/requirements

- Use Rust 1.99+ and `laravel-rust = 0.1.0`. The crate uses edition 2024; building SQLite also requires a C compiler.

- Basic still-image operations use `spatie-image = 0.1.0` in process, with AVIF encoding enabled. The decoder applies EXIF orientation and limits each axis to 32,768 pixels, the image to 64 million pixels, and allocation to 256 MiB.

- Install ImageMagick 7's `magick` for advanced filters, animated images, TIFF/WebP/AVIF inputs and SVG generation.

- Install Poppler's `pdftoppm` for PDF thumbnails and FFmpeg for video frames.

- Install native optimizers separately for `spatie-image-optimizer = 0.1.0`. Sandbox external programs when handling untrusted input.

- Raster formats are JPEG, PNG, GIF, WebP, BMP, TIFF and AVIF. Animated output retains frames from GIF/WebP animations and multi-page TIFF; still output selects the first frame. Codec support depends on the installed native build.

- Load the optional progressive renderer's embedded browser module and stylesheet from `/vendor/media-library/` using Laravel's `vendor_asset` helper. Image delivery still works without JavaScript.

### Older versions

- There is no release for Rust versions below 1.99. Use a supported toolchain to build the package.

---

## 

Source: https://spatie.be/docs/laravel-medialibrary-rust/v1/upgrading

### From 0.1.0 to 0.1.1

- Version 0.1.1 includes API changes under this project's patch-only release policy. Review the following changes before updating.

- Set `spatie-laravel-medialibrary = "0.1.1"` and select a database driver on your application's Laravel dependency. The package no longer enables SQLite for every consumer. Existing applications already enabling a driver need no database configuration changes.

- Replace the unit value `HttpDownloader` with `HttpDownloader::default()`. It now owns a reusable Laravel HTTP client for async downloads.

- Existing custom `Downloader::download` and `stream` implementations still work. The trait now requires owned (`'static`) implementations and has a default async `fetch` method. Use `fetch` to implement async network policies without blocking a worker thread.

- `add_media_from_url` now honors `laravel::http::client::fake()`. Direct synchronous downloader calls still use their synchronous transport. See [custom downloaders](advanced-usage/using-a-custom-media-downloader).

- No database, stored-file or serialized-job migration is required. Model, naming and job replacement hooks are unchanged.

### Earlier development versions

- Back up records and files before upgrading. Schema and serialized-job changes need an explicit migration; verify representative rows and files before importing production data.

- Replace path or Git dependencies with `spatie-laravel-medialibrary = "0.1.0"`, remove the Image Optimizer workspace-root patch, then regenerate `Cargo.lock`. Direct dependencies on `spatie-image` and `spatie-image-optimizer` should also use `0.1.0`.

- Library configuration and registration methods return `&mut Self`. `use_media_model` and `register_model` return `Result<&mut Self>`. Existing calls ending in `;` or `?;` still work. Update wrappers or function-pointer types that require `()`; wrappers can call the method and then return `Ok(())`.

- Use returned `Collection`, `Conversion`, `GeneratingProcessor` and `FileAdder` values. Ignoring a consuming builder now warns; adding a file still requires awaiting `to_media_collection`.

- Match domain error variants directly across native transaction boundaries. Missing-media deletion returns `Error::NotFound`; invalid metadata saves return `Error::Invalid`. Framework failures expose their cause through `std::error::Error::source()`.

- No database, stored-file or serialized-job changes are needed for these API updates. See [application integration](storage-and-delivery#application-integration) for runtime responsibilities.

---

## 

Source: https://spatie.be/docs/laravel-medialibrary-rust/v1/changelog

- Version 0.1.2 registers embedded browser assets with Laravel's native asset routing and application overrides. Upload and discard handlers are public for application-owned routes and URL generation.

- Version 0.1.1 adds native fakeable streaming URL ingestion and async downloader overrides, leaves database driver selection to the application, and watches embedded migrations for rebuilds. It includes API changes under the patch-only release policy. See [upgrading](upgrading) for the changed downloader constructor and database features.

- Version 0.1 includes media collections, storage, conversions, responsive images, downloads, temporary uploads and maintenance commands.

- See the [changelog on GitHub](https://github.com/spatie/laravel-medialibrary-rust/blob/main/CHANGELOG.md).

---

## 

Source: https://spatie.be/docs/laravel-medialibrary-rust/v1/storage-and-delivery

### Resource limits

- File, stream, URL and base64 ingestion spool to private temporary files and use native disk streaming writes.

- Byte/string inputs, disk-to-disk ingestion, copy/move and `download` buffer at most the configured per-file limit.

- ZIP sources spool to temporary files before output. ZIP responses use bounded producer queues; metadata and central directories scale with entry count.

- Raster transforms require decoded image memory. Limits are 32,768 pixels per axis, 64 million pixels and 256 MiB decoding allocation. Native output reads stop at 256 MiB plus one byte. These are not OS sandbox or process-wide memory limits.

### Paths, URLs and HTML

- Keys reject traversal, absolute paths, backslashes, colons and control characters. Filename strategies cannot return directories.

- Persisted paths continue to work after changing strategies. Originals include a UUID below the generated directory; derivative attempts have unique keys so rollback ID reuse and stale workers cannot overwrite another file.

- URLs and temporary URLs come from the configured disk. Local/private disks may not support signed URLs. Enable the framework's S3 feature and configure its backend for S3; cloud service behavior is not qualified by these tests.

- The HTTP downloader verifies TLS, uses a 30-second timeout, accepts only HTTP(S) without credentials, and caps bytes. It does not enforce an SSRF allowlist. Supply an application downloader for untrusted URLs.

- HTML output escapes values and rejects event handlers, reserved attributes and inline styles. Placeholder URIs must be base64 raster images. ZIP paths reject traversal.

### Transactions and retries

- Media operations use native transactions and nested savepoints. Updates compare revisions; concurrent changes fail with `Error::Conflict` rather than overwriting another result. The worker retries failed jobs; applications must retry their own concurrent operations explicitly.

- Queue dispatch and ordinary event listeners wait for commit and are discarded on rollback. This is not an atomic SQL outbox. A process crash between commit and queue push can lose work. Reconcile or regenerate durable media after a dispatch failure.

- Deleting a media row queues retryable file cleanup. Run `queue:work --queue=media`; files remain until the worker removes them. Owner deletion hooks must run inside the owner's transaction. Native soft deletes are unavailable.

- SQL and disks are not atomic. Rollback and interrupted transforms can leave unreferenced files. Successful replacements clean up previous derivatives after commit; interrupted attempts may still need a sweep. Rename preserves the old original until commit.

- Cleanup deletes exact keys, not shared directories. Stop writers and workers, back up storage, and sweep only a prefix owned exclusively by the package.

- Immediate conversions run after commit. Their failure does not roll back the original; reload its ID before retrying. Deferred scheduling is unsupported and returns an error.

### Handling errors

- Match `Error::NotFound`, `Conflict`, `Invalid`, `Rejected`, `TooBig`, `Conversion` and `Download` for domain failures. These variants survive native transaction boundaries.

- Inspect `std::error::Error::source()` for framework and external-library causes. A native failure that cannot be extracted by value remains inside `Error::Framework`.

- Propagate failures with `?` from native handlers and jobs. Do not retry validation failures or treat after-commit failures as proof of rollback:

```
match library.delete_media(i64::MAX).await {
    Err(Error::NotFound(id)) => assert_eq!(id, i64::MAX),
    Err(error) => return Err(error.into()),
    Ok(()) => panic!("the example ID must not exist"),
}
```

### Application integration

- Register `service_provider()` and use native configuration, disks, ORM, events and workers. Authentication, routing, tenant selection, supervision and mail transport belong to the app.

- Mail attachments refer to native storage descriptors. Framework 0.1.0 has no SMTP, Blade or translation services; the package does not emulate them.

- There is no automatic production-data importer. Back up and migrate rows/files explicitly when changing database or serialized-job schemas.

---

## 

Source: https://spatie.be/docs/laravel-medialibrary-rust/v1/troubleshooting

- Queued conversions and cleanup wait for `queue:work --queue=media`. Run it with the same application configuration and install queue migrations first.

- For native format/filter errors, check installed binaries and codecs. Install ImageMagick 7, Poppler and FFmpeg as needed.

- Unsupported source types are stored without derivatives. Register an appropriate `ImageGenerator` through `GeneratingProcessor` before adding them.

- Private disks may reject public URLs. Supply an authorized URL/signing adapter rather than making the disk public.

- An after-commit error can leave durable media. Look it up and retry the conversion by ID instead of repeating ingestion. See [transactions and retries](storage-and-delivery#transactions-and-retries).

---

## 

Source: https://spatie.be/docs/laravel-medialibrary-rust/v1/temporary-uploads

- Register `service_provider()` and run native migrations to create `temporary_uploads` alongside `media`.

- Construct `uploads::TemporaryUploads::<uploads::TemporaryUpload>::new(library.clone())?` and register it with `services.instance(uploads)`. Use the same configured `MediaLibrary` in application services and workers.

- Call `uploads::routes::<uploads::TemporaryUpload>(router)` inside the application's native web routing group. Protect these routes with the application's authentication, authorization and rate limiter. The web group provides sessions, encrypted cookies and CSRF checks; do not register these routes as public API routes.

- The multipart endpoint is `POST /media-library/uploads`, with `file` and optional `name`. UUIDs are generated by the server. The JSON response contains `uuid`, `name`, `size`, `mime_type`, `extension`, `custom_properties` and `preview_url`.

- Set `uploads.disk` to select temporary storage. Set `uploads.preview` to customize the immediate preview conversion, or `None` to disable it. The default preview is a 300×300 center crop. Conversion and responsive job replacements configured on the library remain in effect.

- Preview jobs run inline before accepting the upload. A preview failure removes the uploaded files, rolls back its temporary and media rows, and returns HTTP 422. Cleanup uses the configured file remover without waiting for a queue worker.

- Temporary uploads belong to their server-side session and expire after 24 hours. An upload cannot be claimed by another session or reused after attachment. Missing, expired and foreign-session tokens fail without deleting other uploads.

- Schedule `uploads.prune().await?` daily in the application's scheduler. Pruning and discard use ordinary after-commit file cleanup. Run the configured queue worker to remove files; SQL rollback does not undo filesystem writes.

### Form components

- The provider embeds the browser custom elements. Load them in a Laravel view with hash-versioned asset URLs; no JavaScript build tool or package source tree is required:

```

- 

```

- Override either file in `public/vendor/media-library/` in your application. `uploads::COMPONENT_STYLES` and `uploads::COMPONENT_SCRIPT` remain available for applications that bundle or inline the files themselves.

- Supply the native CSRF token in a `meta` element named `csrf-token`.

- Use the attachment component for a single file, or add `multiple`. Use the collection component for multiple files with editable properties and keyboard-accessible ordering.

```

```

- Put the components inside the application's form. Their named hidden inputs contain a JSON array of `MediaRequestItem` values. Parse the hidden value as `Vec<uploads::MediaRequestItem>` in the application's native form controller. JSON clients may send that array directly.

- Set the element's `value` property to an array of authorized existing items to edit a saved collection. Include `uuid`, `name`, `size`, `custom_properties` and optionally `preview_url`. Serialize safely; never interpolate unescaped user text into scripts.

- Listen for the bubbling `media-change` event for client-side integrations. `event.detail` and `element.value` are independent copies, not mutable internal state.

- Override `upload-url` and `discard-url` when using application-owned controllers. Removing an existing item only changes the form until the collection is saved. Removing a temporary item calls the session-protected discard endpoint.

- The public `uploads::upload::<YourUpload>` and `uploads::discard::<YourUpload>` handlers can also be mounted at application-owned paths. Keep them in an authenticated web group with authorization and rate limiting. Generate URLs with `laravel::url::route(handler, ())` so links follow the registered paths.

- Uploading disables conflicting controls and blocks form submission until it finishes. Errors appear beside the component. A failed upload retains already completed items so the user can retry.

- The local-only example at [examples/uploads.rs](https://github.com/spatie/laravel-medialibrary-rust/blob/main/examples/uploads.rs) runs real sessions, CSRF, SQLite, storage, upload, discard and collection saving. Do not deploy its demonstration encryption key or unauthenticated session-owned drafts.

### Attaching and validation

- Authorize the destination model in the application's controller first. Obtain the session ID from `request.session()?.id()`, never a client field. Register the destination's collections and conversions on the library before attaching.

- Call `uploads.attach(&session_id, &owner, "photos", &items, true, &rules).await?`. `true` synchronizes the collection and removes omitted media; `false` adds items while preserving existing media.

- Existing items must already belong to that exact owner and collection. New items must be unexpired temporary uploads from the current session. Attach preserves UUIDs, names, ordering and custom properties, removes temporary rows and reruns destination conversions with the submitted metadata.

- `UploadRules` validates item count, per-item bytes, total bytes, detected MIME types, filename extensions and optional inclusive image width/height ranges. Sizes are bytes, not kilobytes. Metadata is resolved server-side; client size and MIME claims are ignored.

- Configure `uploads.rules` for ingestion and pass collection-specific rules when attaching. Core file-size, filename and collection acceptance rules still apply. Empty MIME/extension lists allow any value permitted by core policy; the defaults allow common image, PDF and text files, not HTML or SVG uploads.

- Validate application-specific names and custom properties using the application's native request validation before attachment. Do not pass arbitrary custom properties into model mass assignment. Filesystem object headers are not accepted.

- All request items are resolved and validated before mutation. SQL changes and upload claims share a transaction. Wrap the owner save and attachment call in the same native `db::transaction` when both must roll back together.

- Replace the temporary model by implementing `TemporaryUploadModel` for a real native model and constructing `TemporaryUploads::<YourUpload>::new(library)?`. Map the session, UUID, media ID and epoch-second upload time columns; retain a unique UUID index. Extra columns use database defaults or native creating hooks. Use `routes::<YourUpload>` and bind that same generic service. Custom models must use the default connection and an `i64` key.

- Soft-delete handling is not available in the pinned framework. Keep the explicit owner deletion hooks documented in [preparing your model](basic-usage/preparing-your-model); an archival timestamp column alone is not a native soft-delete lifecycle.

---

## 

Source: https://spatie.be/docs/laravel-medialibrary-rust/v1/testing

- 

Run `./scripts/check` for formatting, strict Clippy, all-target/all-feature tests, executable guides, doctests and warning-free API docs. Rust 1.99+ is required.

- 

Integration tests boot applications with `service_provider()`, migrate SQLite, write local files, and execute native database workers and maintenance commands.

- 

Regression tests use the framework's testing tools:

- 

`#[laravel::test]` boots application-scoped tests; `for_testing(...).refresh_database()` runs real SQLite migrations.

- 

`storage::fake(name)` checks file contents and existence on separate originals/derivatives disks.

- 

`queue::fake()` checks native job types, queues and connections; separate worker tests execute the serialized jobs for real.

- 

`event::fake()` checks typed conversion and collection event payloads, including rollback suppression.

- 

`laravel::http::client::fake()` intercepts default URL ingestion. Download regressions cover multi-chunk size boundaries, misleading response lengths, HTTP failures, URL restrictions and synchronous custom stream overrides.

- 

Native database assertions check persisted rows and jobs. Custom model/job regressions use a real custom table, native creating hooks, a database worker and maintenance commands.

- 

HTTP regressions check the provider's embedded browser assets, MIME types, hash-versioned URLs and application files in `public/vendor/media-library/`. Public upload handlers also support application-owned paths and handler-based URL generation.

- 

Refreshed in-memory fixtures use `for_testing("./")` to avoid framework 0.1.0's Windows absolute-path URL round-trip bug. File-backed tests use absolute temporary paths and real workers.

- 

Coverage includes owners and deletion hooks, restart persistence, conversion output, cleanup, rollback, typed errors, events, revision conflicts, rename rollback, collections, ordering, ZIP contents, responsive variants and scoped cleanup.

- 

Raster tests check fit geometry, transparent canvases, operation order, JPEG transparency and quality boundaries. Native tests check animation frames, timing and loop counts.

- 

The README workflow creates media and checks the generated thumbnail. Guide examples run inside isolated native applications; they are not compile-only checks.

- 

Install ImageMagick 7, Poppler and FFmpeg to run native conversion tests:

```
cargo test --locked --all-features --test image_operations --test native_generators -- --ignored
```

- CI runs stable on Linux/macOS/Windows, minimum Rust 1.99 on Linux, native conversions on macOS, and a RustSec audit. It does not publish crates or documentation.

- CI also compiles PostgreSQL-only and MySQL-only consuming applications and checks their feature graphs exclude SQLite. Qualify live cloud storage and non-SQLite database execution separately.

- Laravel 0.1.0 requires at least one concrete database driver to compile its database module. For package verification, use `cargo package --locked --features laravel/database-sqlite`. For API docs, use `cargo doc --locked --all-features --features laravel/database-sqlite --no-deps`; docs.rs selects this feature too. These build settings do not enable SQLite for consuming applications.

---

## 

Source: https://spatie.be/docs/laravel-medialibrary-rust/v1/about-us

- [Spatie](https://spatie.be) is a software company in Antwerp, Belgium.

- We use open source in our projects and [share our packages](https://spatie.be/open-source) when they can help other developers.

---
