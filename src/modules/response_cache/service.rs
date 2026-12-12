use laravel::http::{Middleware, Next, Request, Response};
use spatie_responsecache::{CacheResponse, ResponseCache};

use crate::models::User;

pub const CACHEABLE_PATHS: &[&str] = &["/login"];
const NEVER_CACHE_PREFIXES: &[&str] = &["/api/v1", "/view/", "/file-request/"];

pub fn is_cacheable(path: &str) -> bool {
    CACHEABLE_PATHS.contains(&path) && !NEVER_CACHE_PREFIXES.iter().any(|prefix| path.starts_with(prefix))
}

/// Web-group middleware that caches the guest page of every `CACHEABLE_PATHS` entry.
///
/// It must be registered before `inertia::middleware(..)`: that middleware renders
/// the Inertia HTML, so only a cache layer outside it sees the final body. Route
/// middleware such as `RedirectIfAuthenticated` runs inside it and is therefore
/// skipped on a cache hit, so a signed-in user is never served from the cache.
/// Inertia visits (`X-Inertia`) return JSON and bypass it too.
///
/// F29: while a CSP nonce is active the response is never cached. The nonce is
/// embedded in the HTML and in the `Content-Security-Policy` header, so a cached
/// body would be replayed with a stale nonce that no longer matches its headers.
/// Nonce-bearing HTML must never be cached separately from its headers.
#[derive(Clone, Debug, Default)]
pub struct CachePublic;

impl CachePublic {
    pub fn new() -> Self {
        Self
    }
}

impl Middleware for CachePublic {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        if !is_cacheable(request.path()) || request.headers().contains_key("x-inertia") {
            return Ok(next.run(request).await);
        }
        if request.user::<User>().await?.is_some() {
            return Ok(next.run(request).await);
        }
        if crate::modules::csp::nonce_active() {
            return Ok(next.run(request).await);
        }
        // Without the provider there is no cache to use.
        if laravel::resolve::<ResponseCache>().await.is_err() {
            crate::modules::warn_missing_provider("response_cache");
            return Ok(next.run(request).await);
        }
        CacheResponse::new().handle(request, next).await
    }
}

pub async fn clear() -> laravel::Result<()> {
    let result = async { laravel::resolve::<ResponseCache>().await?.clear().await }.await;
    if let Err(error) = &result {
        tracing::error!(%error, "response cache clear failed");
    }
    result
}
