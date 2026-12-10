//! Content-Security-Policy headers (spatie-laravel-csp) and the report receiver.
pub mod config;
pub mod handlers;
pub mod routes;
pub mod service;

pub use config::LaranasCspConfig;
pub use service::{EXTRA_SOURCES, REPORT_ENDPOINT_NAME, REPORT_PATH, configure, install, nonce_active};

pub fn provider() -> impl laravel::foundation::ServiceProvider {
    spatie_csp::service_provider()
}
