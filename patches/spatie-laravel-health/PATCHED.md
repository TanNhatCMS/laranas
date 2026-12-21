# Local patch of spatie-laravel-health 0.1.7

Copied from crates.io and wired in through `[patch.crates-io]` in the root `Cargo.toml`.
The only change: `integration::service_provider` returns `Package<HealthFactory>`, because
`spatie-laravel-package-tools` 0.1.10 made `Package` generic over a type the package owns
(0.1.7 still names the bare `Package` and fails to compile).

Delete this folder and the `[patch.crates-io]` entry once Health publishes a release
built for package-tools 0.1.10.
