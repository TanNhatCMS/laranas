//! Legacy URL redirects for missing pages.
mod config;
pub mod events;
pub mod handlers;
pub mod routes;
pub mod service;

use laravel::config::{Config, Env};
use laravel::http::{MiddlewareConfig, StatusCode};
use spatie_missing_page_redirector::{Config as RedirectorConfig, RedirectsMissingPages};

pub use config::MissingPagesConfig;
pub use service::{LEGACY_REDIRECTS, LaranasRedirector, LegacyRedirect, rules};

pub fn provider() -> impl laravel::foundation::ServiceProvider {
    spatie_missing_page_redirector::service_provider()
}

/// Runs after the provider defaults. The library defaults to 404 only; LaraNAS
/// also redirects 302 unless `MISSING_PAGE_REDIRECTOR_STATUS_CODES` is set.
pub fn configure(config: &mut Config, env: &Env) {
    let Some(mut redirector) = config.get::<RedirectorConfig>().cloned() else {
        crate::modules::warn_missing_provider("missing_pages");
        return;
    };
    if env.get::<String>("MISSING_PAGE_REDIRECTOR_STATUS_CODES").is_none() {
        redirector.redirect_status_codes = vec![StatusCode::NOT_FOUND, StatusCode::FOUND];
        config.set(redirector);
    }
    config.set(MissingPagesConfig::from_env(env));
}

/// On an invalid `APP_URL`, origin or rule it logs and installs nothing, so the
/// application still boots without legacy redirects.
pub fn install(middleware: &mut MiddlewareConfig, config: &Config) {
    // `configure` sets both sections only when the provider is registered.
    let (Some(settings), Some(_)) = (config.get::<MissingPagesConfig>(), config.get::<RedirectorConfig>()) else {
        crate::modules::warn_missing_provider("missing_pages");
        return;
    };
    match build(settings) {
        Ok(redirector) => {
            middleware.append(redirector);
        }
        Err(error) => tracing::error!(%error, "missing page redirector not installed"),
    }
}

fn build(
    settings: &MissingPagesConfig,
) -> Result<RedirectsMissingPages<LaranasRedirector>, spatie_missing_page_redirector::Error> {
    let redirector = LaranasRedirector::database(rules()?);
    let mut middleware = RedirectsMissingPages::new(redirector, &settings.app_url)?;
    for origin in settings.origins() {
        middleware = middleware.allow_external_origin(origin)?;
    }
    Ok(middleware)
}
