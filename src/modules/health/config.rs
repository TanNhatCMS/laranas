use laravel::config::{Config, Env, Section};
use spatie_health::config::HealthConfig;
use spatie_health::web::EndpointOptions;

/// LaraNAS-owned health settings. Notification channels keep the library
/// variables (`HEALTH_TO_ADDRESS`, `HEALTH_SLACK_WEBHOOK_URL`,
/// `HEALTH_NOTIFICATION_THROTTLE_MINUTES`, default 60).
#[derive(Debug, Clone, Section)]
pub struct HealthSettings {
    /// Blank means `/health/json` answers 403 to everyone.
    #[env("HEALTH_SECRET_TOKEN")]
    pub secret_token: Option<String>,
    #[env("HEALTH_DEBUG_MODE_EXPECTED", default = false)]
    pub debug_mode_expected: bool,
    /// One user or one network refused (403) this many times within an hour raises a warning; 0 turns it off.
    #[env("ACCESS_DENIALS_WARN_PER_HOUR", default = 50)]
    pub access_denials_warn_per_hour: u32,
}

/// Runs after the provider defaults. The library endpoints would protect every
/// route with the token, so the token is cleared there and each LaraNAS handler
/// applies it per endpoint.
pub fn configure(config: &mut Config, _env: &Env) {
    let (Some(mut options), Some(mut health)) = (
        config.get::<EndpointOptions>().cloned(),
        config.get::<HealthConfig>().cloned(),
    ) else {
        crate::modules::warn_missing_provider("health");
        return;
    };
    options.secret_token = None;
    config.set(options);

    // Requirement 5.14: warnings never notify, whatever `HEALTH_NOTIFICATIONS_ONLY_ON_FAILURE` says.
    health.only_on_failure = true;
    config.set(health);
}
