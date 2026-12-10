//! Allowlisted filter, sort and include for `GET` list endpoints.

pub mod handlers;
pub mod routes;
pub mod service;

pub use service::{
    DEFAULT_PER_PAGE, ListingError, MAX_PER_PAGE, PageParams, into_response, listing_request, page_params, run,
};

use laravel::config::Config as AppConfig;
use laravel::config::Env;
use spatie_query_builder::Config;

/// Library provider (registers `Config::from_env` defaults).
pub fn provider() -> impl laravel::foundation::ServiceProvider {
    spatie_query_builder::service_provider()
}

/// Runs after provider defaults: env vars can never turn rejection of unknown names off.
pub fn configure(config: &mut AppConfig, _env: &Env) {
    let Some(mut cfg) = config.get::<Config>().cloned() else {
        crate::modules::warn_missing_provider("query_listing");
        return;
    };
    force_strict(&mut cfg);
    config.set(cfg);
}

pub fn force_strict(cfg: &mut Config) {
    cfg.disable_invalid_filter_query_exception = false;
    cfg.disable_invalid_sort_query_exception = false;
    cfg.disable_invalid_include_query_exception = false;
}

/// Library config for a request. Without the provider the library defaults apply (rejecting
/// unknown names), so a half-wired application answers instead of panicking.
pub fn runtime_config() -> Config {
    match laravel::config().get::<Config>() {
        Some(config) => config.clone(),
        None => {
            crate::modules::warn_missing_provider("query_listing");
            let mut config = Config::default();
            force_strict(&mut config);
            config
        }
    }
}
