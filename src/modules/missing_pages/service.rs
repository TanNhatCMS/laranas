use laravel::db;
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
    database: bool,
}

impl LaranasRedirector {
    pub fn new(rules: RedirectRules) -> Self {
        Self { rules, database: false }
    }

    pub fn database(rules: RedirectRules) -> Self {
        Self { rules, database: true }
    }
}

impl Redirector for LaranasRedirector {
    async fn redirects(&self, request: &RedirectRequest) -> laravel::Result<RedirectRules> {
        if request.path().starts_with("/api/") {
            return Ok(RedirectRules::default());
        }
        if self.database {
            match database_rules().await {
                Ok(rules) => return Ok(rules),
                Err(error) => tracing::warn!(%error, "could not load redirect rules"),
            }
        }
        Ok(self.rules.clone())
    }
}

async fn database_rules() -> laravel::Result<RedirectRules> {
    let rows = db::query!("SELECT source, target, status FROM redirect_rules ORDER BY id")
        .select()
        .await?;
    let mut rules = Vec::with_capacity(rows.len());
    for row in rows {
        let source: String = row.try_get("source")?;
        let target: String = row.try_get("target")?;
        let status: i32 = row.try_get("status")?;
        let status = StatusCode::from_u16(status as u16).map_err(|error| laravel::Error::msg(error.to_string()))?;
        let rule = RedirectRule::new(&source, &target)
            .and_then(|rule| rule.status(status))
            .map_err(|error| laravel::Error::msg(error.to_string()))?;
        rules.push(rule);
    }
    Ok(RedirectRules::new(rules))
}
