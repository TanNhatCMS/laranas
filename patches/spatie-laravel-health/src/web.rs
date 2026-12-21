//! Transport-independent HTTP handlers. Mount behind application authorization.
use crate::{Context, Health, Result, RunOptions, Snapshot};
use std::collections::BTreeMap;
use subtle::ConstantTimeEq;

#[derive(Debug, Clone, Default)]
pub struct Request {
    pub headers: BTreeMap<String, String>,
    pub fresh: bool,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

#[derive(Debug, Clone)]
pub struct Response {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    pub body: String,
}

impl Response {
    fn new(status: u16, content_type: &str, body: String) -> Self {
        Self { status,body,headers:BTreeMap::from([
            ("Content-Type".into(),content_type.into()),
            ("Cache-Control".into(),"no-store, no-cache, must-revalidate".into()),
            ("X-Content-Type-Options".into(),"nosniff".into()),
            ("Content-Security-Policy".into(),"default-src 'none'; style-src 'self' 'unsafe-inline'; base-uri 'none'; frame-ancestors 'none'".into()),
        ]) }
    }
}

#[derive(Clone, Copy)]
pub enum Endpoint {
    Dashboard,
    Json,
    Simple,
    OhDear,
}

#[derive(Clone)]
pub struct EndpointOptions {
    pub secret_token: Option<String>,
    pub oh_dear_secret: Option<String>,
    pub always_send_fresh_results: bool,
    pub failure_status: u16,
    pub treat_skipped_as_failure: bool,
    pub theme: Theme,
    pub application: String,
}

#[derive(Clone, Copy, Default)]
pub enum Theme {
    #[default]
    Light,
    Dark,
}

impl Default for EndpointOptions {
    fn default() -> Self {
        Self {
            secret_token: None,
            oh_dear_secret: None,
            always_send_fresh_results: false,
            failure_status: 200,
            treat_skipped_as_failure: true,
            theme: Theme::Light,
            application: "Application".into(),
        }
    }
}

impl EndpointOptions {
    pub fn from_env(env: &laravel::config::Env) -> Self {
        Self {
            secret_token: env.get("HEALTH_SECRET_TOKEN"),
            oh_dear_secret: env.get("OH_DEAR_HEALTH_CHECK_SECRET"),
            always_send_fresh_results: env.get("HEALTH_ALWAYS_SEND_FRESH_RESULTS").unwrap_or(false),
            application: env.get("APP_NAME").unwrap_or_else(|| "Application".into()),
            failure_status: env.get("HEALTH_JSON_RESULTS_FAILURE_STATUS").unwrap_or(200),
            treat_skipped_as_failure: env.get("HEALTH_TREAT_SKIPPED_AS_FAILURE").unwrap_or(true),
            ..Self::default()
        }
    }
}

pub fn handle(
    endpoint: Endpoint,
    request: &Request,
    options: &EndpointOptions,
    health: &mut Health,
    context: &Context<'_>,
) -> Result<Response> {
    handle_with_dashboard(
        endpoint,
        request,
        options,
        health,
        context,
        |snapshot, options| Ok(dashboard(snapshot, options)),
    )
}

fn handle_with_dashboard(
    endpoint: Endpoint,
    request: &Request,
    options: &EndpointOptions,
    health: &mut Health,
    context: &Context<'_>,
    render: impl FnOnce(Option<&Snapshot>, &EndpointOptions) -> Result<String>,
) -> Result<Response> {
    if options
        .secret_token
        .as_ref()
        .is_some_and(|secret| !authorized(secret, request.header("X-Secret-Token")))
    {
        return Ok(Response::new(
            403,
            "application/json",
            r#"{"error":"Forbidden"}"#.into(),
        ));
    }
    if matches!(endpoint, Endpoint::OhDear)
        && !options
            .oh_dear_secret
            .as_ref()
            .is_some_and(|secret| authorized(secret, request.header("oh-dear-health-check-secret")))
    {
        return Ok(Response::new(
            403,
            "application/json",
            r#"{"error":"Forbidden"}"#.into(),
        ));
    }
    let fresh = if request.fresh
        || (options.always_send_fresh_results && !matches!(endpoint, Endpoint::Dashboard))
    {
        health.run(context, RunOptions::default())?
    } else {
        None
    };
    let snapshot = match fresh {
        Some(snapshot) => Some(snapshot),
        None => health.latest()?,
    };
    let healthy = snapshot
        .as_ref()
        .is_some_and(|s| s.all_checks_ok(options.treat_skipped_as_failure));
    Ok(match endpoint {
        Endpoint::Simple => Response::new(
            if healthy { 200 } else { 503 },
            "application/json",
            format!("{{\"healthy\":{healthy}}}"),
        ),
        Endpoint::Json | Endpoint::OhDear => {
            let failed = snapshot
                .as_ref()
                .is_some_and(|s| !s.all_checks_ok(options.treat_skipped_as_failure));
            let status = if failed { options.failure_status } else { 200 };
            Response::new(
                status,
                "application/json",
                snapshot
                    .map(|s| serde_json::to_string(&s))
                    .transpose()?
                    .unwrap_or_default(),
            )
        }
        Endpoint::Dashboard => Response::new(
            200,
            "text/html; charset=utf-8",
            render(snapshot.as_ref(), options)?,
        ),
    })
}

fn authorized(secret: &str, supplied: Option<&str>) -> bool {
    !secret.is_empty()
        && supplied.is_some_and(|provided| bool::from(secret.as_bytes().ct_eq(provided.as_bytes())))
}

/// Mount these handlers on Laravel routes. Options live in the application's typed config.
pub async fn simple(
    factory: laravel::container::Inject<crate::integration::HealthFactory>,
    request: laravel::http::Request,
) -> laravel::Result<laravel::http::Response> {
    respond(Endpoint::Simple, request, factory).await
}

pub async fn json(
    factory: laravel::container::Inject<crate::integration::HealthFactory>,
    request: laravel::http::Request,
) -> laravel::Result<laravel::http::Response> {
    respond(Endpoint::Json, request, factory).await
}

pub async fn page(
    factory: laravel::container::Inject<crate::integration::HealthFactory>,
    request: laravel::http::Request,
) -> laravel::Result<laravel::http::Response> {
    respond(Endpoint::Dashboard, request, factory).await
}

pub async fn oh_dear(
    factory: laravel::container::Inject<crate::integration::HealthFactory>,
    request: laravel::http::Request,
) -> laravel::Result<laravel::http::Response> {
    respond(Endpoint::OhDear, request, factory).await
}

async fn respond(
    endpoint: Endpoint,
    request: laravel::http::Request,
    factory: laravel::container::Inject<crate::integration::HealthFactory>,
) -> laravel::Result<laravel::http::Response> {
    let input = Request {
        headers: ["X-Secret-Token", "oh-dear-health-check-secret"]
            .into_iter()
            .filter_map(|key| {
                request
                    .header(key)
                    .map(|value| (key.to_owned(), value.to_owned()))
            })
            .collect(),
        fresh: request.uri().query().is_some_and(|query| {
            query
                .split('&')
                .any(|part| part.split('=').next() == Some("fresh"))
        }),
    };
    let response = crate::integration::blocking(move || {
        let config = laravel::config();
        let options = config.section::<EndpointOptions>();
        let cache = crate::integration::Cache::new(laravel::cache::manager().default_store()?)?;
        handle_with_dashboard(
            endpoint,
            &input,
            options,
            &mut (factory.0)()?,
            &crate::integration::context(&config, &cache),
            |snapshot, options| {
                Ok(
                    laravel::view::view("health::dashboard", Dashboard::new(snapshot, options))
                        .render()?
                        .into(),
                )
            },
        )
    })
    .await?;
    let mut output = laravel::http::Response::new(response.body).with_status(response.status);
    for (key, value) in response.headers {
        output = output.with_header(key, value);
    }
    Ok(output)
}

pub fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

pub fn dashboard(snapshot: Option<&Snapshot>, options: &EndpointOptions) -> String {
    let data = Dashboard::new(snapshot, options);
    let mut rows = String::new();
    for result in &data.results {
        rows.push_str(&format!("<tr><th scope=\"row\">{}</th><td><span class=\"status {}\">{}</span></td><td><strong>{}</strong><p>{}</p></td></tr>",escape(&result.label),result.status.as_str(),result.status.as_str(),escape(result.summary()),escape(&result.notification_message)));
    }
    format!(
        r#"<!doctype html><html lang="en" data-theme="{}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>{} health</title><style>{}</style></head><body><main><header><span class="wordmark">spatie<span class="brand-dot">.</span></span><span>Application health</span></header><section aria-labelledby="health-heading"><p class="application">{}</p><h1 id="health-heading">{}</h1><p class="checked">{}</p></section><div class="results"><table><caption>Health check results</caption><thead><tr><th scope="col">Check</th><th scope="col">Status</th><th scope="col">Result</th></tr></thead><tbody>{}</tbody></table></div><footer>Spatie Health &middot; Results reflect the last completed run, not live availability.</footer></main></body></html>"#,
        data.theme,
        escape(data.application),
        include_str!("../resources/assets/dashboard.css"),
        escape(data.application),
        data.heading,
        escape(&data.description),
        rows
    )
}

#[derive(serde::Serialize)]
struct Dashboard<'a> {
    application: &'a str,
    theme: &'static str,
    heading: String,
    description: String,
    results: Vec<&'a crate::CheckResult>,
}

impl<'a> Dashboard<'a> {
    fn new(snapshot: Option<&'a Snapshot>, options: &'a EndpointOptions) -> Self {
        let (heading, description) = match snapshot {
            None => (
                "No results yet".to_owned(),
                "Run health:check to collect the first results.".to_owned(),
            ),
            Some(s) => {
                let issues = s
                    .check_results
                    .iter()
                    .filter(|r| {
                        r.status != crate::Status::Ok
                            && (options.treat_skipped_as_failure
                                || r.status != crate::Status::Skipped)
                    })
                    .count();
                let heading = if issues == 0 {
                    "All checks are healthy".into()
                } else if issues == 1 {
                    "1 check needs attention".into()
                } else {
                    format!("{issues} checks need attention")
                };
                let date = i64::try_from(s.finished_at)
                    .ok()
                    .and_then(|t| jiff::Timestamp::from_second(t).ok())
                    .map(|t| {
                        t.to_zoned_datetime(jiff::tz::TimeZone::UTC)
                            .strftime("%d %b %Y at %H:%M:%S UTC")
                            .to_string()
                    })
                    .unwrap_or_else(|| s.finished_at.to_string());
                (heading, format!("Last checked {date}"))
            }
        };
        let mut results: Vec<_> = snapshot
            .into_iter()
            .flat_map(|snapshot| &snapshot.check_results)
            .collect();
        results.sort_by_key(|r| r.label.to_lowercase());
        Self {
            application: &options.application,
            theme: if matches!(options.theme, Theme::Dark) {
                "dark"
            } else {
                "light"
            },
            heading,
            description,
            results,
        }
    }
}
