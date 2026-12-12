use laravel::Application;
use laravel::foundation::ApplicationBuilder;

/// Create a fresh application for tests, reading `.env.testing` or `.env` with the overrides below.
pub fn create() -> Application {
    configure().create()
}

pub fn configure() -> ApplicationBuilder {
    crate::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "testing"),
            ("APP_DEBUG", "true"),
            ("BCRYPT_ROUNDS", "4"),
            ("BROADCAST_CONNECTION", "discard"),
            ("CACHE_STORE", "memory"),
            ("FEATURE_STORE", "memory"),
            ("INERTIA_SSR", "false"),
            ("MAIL_MAILER", "log"),
            ("OTEL_SDK_DISABLED", "true"),
            ("PERMISSION_CACHE_KEY", "laranas.permission.names"),
            ("PERMISSION_GUARD", "api"),
            ("QUEUE_CONNECTION", "sync"),
            ("RESPONSE_CACHE_DRIVER", "memory"),
            ("APP_URL", "http://localhost"),
            ("URL_SIGNER_KEY", "test-url-signer-key-0123456789abcdefghij"),
            ("SUSPICIOUS_LOGIN_GEOLOCATION", "null"),
            ("SUSPICIOUS_LOGIN_BLOCK_ON_HIGH", "true"),
            ("HEALTH_DEBUG_MODE_EXPECTED", "true"),
            ("HEALTH_SECRET_TOKEN", "test-health-secret-token"),
            ("CSP_ENABLED", "false"),
            ("SEARCH_ENGINE", "database"),
            ("SESSION_DRIVER", "memory"),
            ("SMS_SENDER", "log"),
            ("WORKFLOW_STORE", "memory"),
        ])
        .refresh_database()
        .seed_once(crate::seeders::roles)
}
