# Check the health of your Rust app

Monitor your application's health with database, Redis, filesystem, HTTP, queue and custom checks. Store results, display a dashboard, and send notifications when checks fail.

```rust
use spatie_health::{Check, Health, checks::UsedDiskSpaceCheck};

let mut health = Health::new();
health.checks([
    UsedDiskSpaceCheck::new()
        .warn_when_used_space_is_above_percentage(70)
        .fail_when_used_space_is_above_percentage(90)
        .registered(),
])?;
```

This check warns when disk usage exceeds 70% and fails above 90%.

## Support us

[<img src="https://spatie.be/github-ad-image/laravel-health-rust.jpg" width="419px" />](https://spatie.be/github-ad-click/laravel-health-rust)

We invest a lot of resources into creating [best in class open source packages](https://spatie.be/open-source). You can support us by [buying one of our paid products](https://spatie.be/open-source/support-us).

We highly appreciate you sending us a postcard from your hometown, mentioning which of our package(s) you are using. You'll find our address on [our contact page](https://spatie.be/about-us). We publish all received postcards on [our virtual postcard wall](https://spatie.be/open-source/postcards).

## Documentation

All documentation is available [on our documentation site](https://spatie.be/docs/laravel-health-rust/v1/introduction).

You can install the package with Cargo:

```sh
cargo add spatie-laravel-health
```

Register `integration::service_provider(factory)` in your application's `with_providers` callback. The optional dashboard route, `web::page`, renders the embedded `health::dashboard` view and serves its stylesheet under `/vendor/health/dashboard.css`. Enable Laravel's `minijinja` feature in the application to render `.html` views; this package does not enable an engine for other consumers.

Override the dashboard in `resources/views/vendor/health/dashboard.html` or its stylesheet in `public/vendor/health/dashboard.css`. See the [dashboard guide](docs/viewing-results/on-a-webpage.md) for the available view data. Checks, history models, jobs and their container overrides remain independent of the dashboard.

## Testing

```sh
cargo test --locked --all-targets --all-features
cargo test --locked --doc --all-features
```

## Changelog

Please see [CHANGELOG](CHANGELOG.md) for more information on what has changed recently.

## Contributing

Please see [CONTRIBUTING](CONTRIBUTING.md) for details.

## Security vulnerabilities

Please review [our security policy](SECURITY.md) on how to report security vulnerabilities.

## Credits

- [Freek Van der Herten](https://github.com/freekmurze)
- [All Contributors](https://github.com/spatie/laravel-health-rust/graphs/contributors)

## License

The MIT License (MIT). Please see [License File](LICENSE.md) for more information.
