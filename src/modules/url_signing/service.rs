use laravel::container::Registrar;
use spatie_url_signer::Sha256UrlSigner;

use super::config::{SigningKey, UrlSigningConfig};

#[derive(Debug, thiserror::Error)]
pub enum UrlSigningError {
    #[error("URL must not contain a fragment")]
    Fragment,
    #[error("URL origin does not match APP_URL")]
    ForeignOrigin,
    #[error("signer error: {0}")]
    Signer(#[from] spatie_url_signer::Error),
}

/// Expiring absolute URLs bound to the `APP_URL` origin (HMAC-SHA256 only).
pub struct UrlSigning {
    signer: Sha256UrlSigner,
    origin: String,
}

impl UrlSigning {
    pub fn new(key: &SigningKey, app_url: &str) -> Result<Self, UrlSigningError> {
        let signer = Sha256UrlSigner::new(key.expose())?;
        Ok(Self {
            signer,
            origin: origin_of(app_url).to_string(),
        })
    }

    pub fn with_clock(mut self, clock: impl Fn() -> i64 + Send + Sync + 'static) -> Self {
        self.signer = self.signer.with_clock(clock);
        self
    }

    pub fn sign(&self, url: &str, lifetime_seconds: i64) -> Result<String, UrlSigningError> {
        if url.contains('#') {
            return Err(UrlSigningError::Fragment);
        }
        if !self.same_origin(url) {
            return Err(UrlSigningError::ForeignOrigin);
        }
        Ok(self.signer.sign(url, lifetime_seconds)?)
    }

    pub fn validate(&self, url: &str) -> bool {
        !url.contains('#') && self.same_origin(url) && self.signer.validate(url)
    }

    fn same_origin(&self, url: &str) -> bool {
        let origin = origin_of(url);
        origin.eq_ignore_ascii_case(&self.origin)
            && url.len() > origin.len()
            && matches!(url.as_bytes()[origin.len()], b'/' | b'?')
            || url.eq_ignore_ascii_case(&self.origin)
    }
}

/// `scheme://authority` part of a URL (everything before the first path, query or fragment).
fn origin_of(url: &str) -> &str {
    let start = url.find("://").map_or(0, |i| i + 3);
    let end = url[start..].find(['/', '?', '#']).map_or(url.len(), |i| start + i);
    url[..end].trim_end_matches('/')
}

/// Binds the container singleton; called from `app.rs` (task 11.2).
pub fn register(app: &mut Registrar) {
    app.singleton(|app| async move {
        let config = app.config().section::<UrlSigningConfig>();
        UrlSigning::new(&config.key, &config.app_url).map_err(|error| laravel::Error::new(500, error))
    });
}
