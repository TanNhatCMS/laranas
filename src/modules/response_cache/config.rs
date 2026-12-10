use std::time::Duration;

use laravel::config::{Config, Env};
use spatie_responsecache::Config as CacheConfig;

const DEFAULT_STORE: &str = "database";
const DEFAULT_NAMESPACE: &str = "laranas-public";
const DEFAULT_LIFETIME_SECONDS: u64 = 3600;
const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;

/// Runs after the provider defaults; the library reads `RESPONSE_CACHE_LIFETIME`,
/// LaraNAS documents `RESPONSE_CACHE_LIFETIME_SECONDS` instead.
pub fn configure(config: &mut Config, env: &Env) {
    let Some(mut cache) = config.get::<CacheConfig>().cloned() else {
        crate::modules::warn_missing_provider("response_cache");
        return;
    };
    cache.store = env
        .get::<String>("RESPONSE_CACHE_DRIVER")
        .or_else(|| env.get::<String>("CACHE_STORE"))
        .unwrap_or_else(|| DEFAULT_STORE.into());
    if env.get::<String>("RESPONSE_CACHE_NAMESPACE").is_none() {
        cache.namespace = DEFAULT_NAMESPACE.into();
    }
    cache.lifetime = Duration::from_secs(
        env.get::<u64>("RESPONSE_CACHE_LIFETIME_SECONDS")
            .unwrap_or(DEFAULT_LIFETIME_SECONDS),
    );
    cache.max_body_bytes = MAX_BODY_BYTES;
    config.set(cache);
}
