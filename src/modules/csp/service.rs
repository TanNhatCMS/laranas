use laravel::config::{Config, Env};
use laravel::http::{Middleware, MiddlewareConfig, Next, Request, Response};
use spatie_csp::presets::Basic;
use spatie_csp::{AddCspHeaders, Config as CspConfig, Directive, Policy};

use super::config::LaranasCspConfig;

pub const REPORT_PATH: &str = "/csp-report";
/// Reporting API group and `Reporting-Endpoints` name used when no `CSP_REPORT_*` variable is set.
pub const REPORT_ENDPOINT_NAME: &str = "laranas";

/// Origins the app uses beyond `Basic` (all `'self'`):
/// - `fonts.bunny.net`: stylesheet link and font files in `resources/views/app.html`.
/// - `blob:` / `data:` images: thumbnails are fetched and shown through
///   `URL.createObjectURL` (`resources/js/lib/thumbnails.ts`).
///
/// Preview `video`/`iframe` use signed same-origin `/view/...` URLs, covered by `'self'`.
pub const EXTRA_SOURCES: &[(Directive, &str)] = &[
    (Directive::Style, "https://fonts.bunny.net"),
    (Directive::Font, "https://fonts.bunny.net"),
    (Directive::Img, "blob:"),
    (Directive::Img, "data:"),
];

/// Runs after the provider defaults and sets the LaraNAS policy on the library config.
pub fn configure(config: &mut Config, env: &Env) {
    let Some(mut csp) = config.get::<CspConfig>().cloned() else {
        crate::modules::warn_missing_provider("csp");
        return;
    };
    let settings = LaranasCspConfig::from_env(env);

    let target = if settings.report_only {
        csp.policy.presets.clear();
        csp.report_only.preset(Basic);
        &mut csp.report_only.directives
    } else {
        &mut csp.policy.directives
    };
    if let Err(error) = add_extra_sources(target) {
        tracing::error!(%error, "csp extra sources not applied");
    }

    default_reporting(&mut csp, env);
    config.set(csp);
    config.set(settings);
}

fn add_extra_sources(policy: &mut Policy) -> Result<(), spatie_csp::Error> {
    for (directive, source) in EXTRA_SOURCES {
        policy.add(*directive, *source)?;
    }
    Ok(())
}

/// Each target defaults to `{APP_URL}/csp-report` unless its own variable is set.
fn default_reporting(csp: &mut CspConfig, env: &Env) {
    let app_url = env
        .get::<String>("APP_URL")
        .unwrap_or_else(|| "http://localhost:8000".into());
    let Some(url) = report_url(&app_url) else {
        tracing::error!("APP_URL is not a valid http(s) URL; CSP reporting is left empty");
        return;
    };
    let unset = |name: &str| env.get::<String>(name).is_none();
    if unset("CSP_REPORT_URI") {
        csp.report_uri = url.clone();
    }
    if unset("CSP_REPORT_ONLY_URI") {
        csp.report_only_uri = url.clone();
    }
    if unset("CSP_REPORT_TO") {
        csp.report_to = REPORT_ENDPOINT_NAME.into();
    }
    if unset("CSP_REPORT_ONLY_TO") {
        csp.report_only_to = REPORT_ENDPOINT_NAME.into();
    }
    if csp.report_to == REPORT_ENDPOINT_NAME || csp.report_only_to == REPORT_ENDPOINT_NAME {
        csp.reporting_endpoints = vec![(REPORT_ENDPOINT_NAME.into(), url)];
    }
}

/// `{APP_URL}/csp-report`, or `None` when `APP_URL` is not a plain http(s) URL.
fn report_url(app_url: &str) -> Option<String> {
    let trimmed = app_url.trim().trim_end_matches('/');
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))?;
    let host = rest.split('/').next().unwrap_or_default();
    let invalid = |c: char| !c.is_ascii() || c.is_ascii_control() || c.is_whitespace() || "?#\"\\;,'<>".contains(c);
    if host.is_empty() || trimmed.chars().any(invalid) {
        return None;
    }
    Some(format!("{trimmed}{REPORT_PATH}"))
}

/// Global `AddCspHeaders` that does nothing when the provider is not registered
/// (the library middleware reads its section with `section`, which panics without it).
#[derive(Debug, Clone, Default)]
struct GuardedCsp(AddCspHeaders);

impl Middleware for GuardedCsp {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        if laravel::config().get::<CspConfig>().is_none() {
            crate::modules::warn_missing_provider("csp");
            return Ok(next.run(request).await);
        }
        self.0.handle(request, next).await
    }
}

/// Appends the global CSP middleware. Call it first in `with_middleware` so the nonce
/// exists before any later middleware or view renders.
pub fn install(middleware: &mut MiddlewareConfig, _config: &Config) {
    middleware.append(GuardedCsp(AddCspHeaders::new()));
}

/// `true` while the current request carries a CSP nonce.
///
/// `AddCspHeaders` stores the nonce with `laravel::view::use_csp_nonce` before calling
/// the rest of the stack, so `CachePublic` (web group, inside the global layer) sees it
/// per request. It is false when CSP is disabled, nonces are off, `public/hot` is active
/// or the provider is missing, which are exactly the cases where caching is safe.
/// Must be called inside a request.
pub fn nonce_active() -> bool {
    laravel::view::csp_nonce().is_some()
}
