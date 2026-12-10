use laravel::http::StatusCode;
use spatie_missing_page_redirector::{Error, RedirectRequest, RedirectRule, RedirectRules, Redirector};

pub struct LegacyRedirect {
    pub from: &'static str,
    pub to: &'static str,
    pub status: u16,
}

/// Ships empty: rules are added in code when a legacy URL needs one.
pub const LEGACY_REDIRECTS: &[LegacyRedirect] = &[];

pub fn rules() -> Result<RedirectRules, Error> {
    let rules = LEGACY_REDIRECTS
        .iter()
        .map(|legacy| {
            let status = StatusCode::from_u16(legacy.status).map_err(|_| Error::InvalidRule(legacy.from.to_owned()))?;
            RedirectRule::new(legacy.from, legacy.to)?.status(status)
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(RedirectRules::new(rules))
}

#[derive(Debug, Clone)]
pub struct LaranasRedirector {
    rules: RedirectRules,
}

impl LaranasRedirector {
    pub fn new(rules: RedirectRules) -> Self {
        Self { rules }
    }
}

impl Redirector for LaranasRedirector {
    async fn redirects(&self, request: &RedirectRequest) -> laravel::Result<RedirectRules> {
        if request.path().starts_with("/api/") {
            return Ok(RedirectRules::default());
        }
        Ok(self.rules.clone())
    }
}
