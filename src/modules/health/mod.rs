mod config;
mod crash;
mod handlers;
pub mod routes;
mod service;

pub use config::{HealthSettings, configure};
pub use service::{AccessDenialsCheck, LaravelRedisProbe, StorageDisksCheck, factory, latest_snapshot, should_notify};

use laravel::config::Config;
use laravel::schedule::Schedule;
use spatie_health::config::HealthConfig;

pub fn provider() -> impl laravel::foundation::ServiceProvider {
    spatie_health::integration::service_provider(factory()).without_migrations()
}

/// Registers the library commands; without the provider they do not exist, so nothing is scheduled.
pub fn schedule(schedule: &mut Schedule, config: &Config) {
    if config.get::<HealthConfig>().is_none() {
        crate::modules::warn_missing_provider("health");
        return;
    }
    spatie_health::integration::register_schedule(schedule);
}

/// True when the health provider has installed its configuration.
pub(crate) fn provider_registered() -> bool {
    laravel::config().get::<HealthConfig>().is_some()
}
