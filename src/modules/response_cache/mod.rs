mod config;
mod service;

pub use config::configure;
pub use service::{CACHEABLE_PATHS, CachePublic, clear, is_cacheable};

pub fn provider() -> impl laravel::foundation::ServiceProvider {
    spatie_responsecache::service_provider()
}
