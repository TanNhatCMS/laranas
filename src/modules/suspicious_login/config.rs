use laravel::config::{Config, Env, Section};
use spatie_suspicious_login::drivers::Geolocation;
use spatie_suspicious_login::policy::{Action, Policy};
use spatie_suspicious_login::{Config as LibraryConfig, LoginAttempt};

use super::service::LoginBlocked;

pub const DEFAULT_MAX_FAILED_ATTEMPTS_PER_MINUTE: u32 = 5;
pub const DEFAULT_REVIEW_LINK_SECONDS: i64 = 86_400;

/// LaraNAS-owned settings; the library keeps its own `SUSPICIOUS_LOGIN_*` variables.
#[derive(Debug, Clone, Section)]
pub struct SuspiciousLoginSettings {
    #[env("LOGIN_MAX_FAILED_ATTEMPTS_PER_MINUTE", default = "5")]
    pub max_failed_attempts_per_minute: String,
    #[env("SUSPICIOUS_LOGIN_REVIEW_LINK_SECONDS", default = "86400")]
    pub review_link_seconds: String,
}

impl SuspiciousLoginSettings {
    pub fn max_failed(&self) -> u32 {
        self.max_failed_attempts_per_minute
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|limit| *limit > 0)
            .unwrap_or(DEFAULT_MAX_FAILED_ATTEMPTS_PER_MINUTE)
    }

    /// Lifetime of the signed review link in the warning mail; invalid or non-positive values fall back to 24 h.
    pub fn review_link_lifetime(&self) -> i64 {
        self.review_link_seconds
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|seconds| *seconds > 0)
            .unwrap_or(DEFAULT_REVIEW_LINK_SECONDS)
    }
}

fn blocked_response(_: &LoginAttempt) -> laravel::Error {
    laravel::Error::new(403, LoginBlocked)
}

/// Runs after the provider defaults.
pub fn configure(config: &mut Config, env: &Env) {
    let Some(mut library) = config.get::<LibraryConfig>().cloned() else {
        crate::modules::warn_missing_provider("suspicious_login");
        return;
    };
    // F9: the library default (ipinfo) sends IPs to an external service.
    if env.get::<String>("SUSPICIOUS_LOGIN_GEOLOCATION").is_none() {
        library.geolocation = Geolocation::disabled();
    }
    // F7: the default policy never blocks.
    let mut policy: Policy = library.policy.clone();
    if env.get::<bool>("SUSPICIOUS_LOGIN_BLOCK_ON_HIGH").unwrap_or(false) {
        policy.on_high = vec![Action::Notify, Action::Block];
    }
    // F6: answer with LaraNAS' own error instead of a validation error on `email`.
    policy.blocked_response = blocked_response;
    library.policy = policy;
    config.set(library);
    config.set(SuspiciousLoginSettings::from_env(env));
}
