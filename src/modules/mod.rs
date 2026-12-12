pub mod csp;
pub mod health;
pub mod image_optimizer;
pub mod missing_pages;
pub mod query_listing;
pub mod response_cache;
pub mod suspicious_login;
pub mod temp_dir;
pub mod url_signing;

use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

/// Logs one `warn` per module for the life of the process. Used by the hooks of the
/// provider-backed modules when their provider is not registered.
pub(crate) fn warn_missing_provider(module: &'static str) {
    static WARNED: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let first = WARNED
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(module);
    if first {
        tracing::warn!(module, "service provider is not registered; module hook does nothing");
    }
}
