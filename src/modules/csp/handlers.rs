use laravel::axum::body::{self, Body};
use laravel::axum::http;
use laravel::http::StatusCode;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use serde_json::Value;

use super::config::{DEFAULT_REPORT_RATE_LIMIT_PER_MINUTE, LaranasCspConfig};

const MAX_BODY_BYTES: usize = 16 * 1024;
const MAX_REPORTS_PER_BODY: usize = 10;
const MAX_FIELD_CHARS: usize = 200;
const ACCEPTED_TYPES: [&str; 2] = ["application/csp-report", "application/reports+json"];

/// The four logged fields of one violation, already sanitized.
struct Violation {
    blocked_uri: String,
    violated_directive: String,
    effective_directive: String,
    document_uri: String,
}

/// `POST /csp-report`: public, token-less, never touches the database. Every outcome has an empty body.
///
/// Takes the raw `http::Request` instead of `Request`: that extractor parses a JSON-like body before the
/// handler runs and answers `400` with a JSON body when it is invalid, which this endpoint must never do.
pub async fn report(raw: http::Request<Body>) -> laravel::Result<StatusCode> {
    let (parts, body) = raw.into_parts();
    let request = Request::from_http(http::Request::from_parts(parts, Body::empty()));
    let limit = laravel::config()
        .get::<LaranasCspConfig>()
        .map_or(DEFAULT_REPORT_RATE_LIMIT_PER_MINUTE, LaranasCspConfig::rate_limit);
    let key = format!("csp-report:{}", request.ip_network());
    if rate_limit::attempt(&key, Limit::per_minute(limit)).await?.is_err() {
        return Ok(StatusCode::TOO_MANY_REQUESTS);
    }

    if !has_accepted_content_type(&request) {
        return Ok(StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }

    let declared = request
        .header("content-length")
        .and_then(|value| value.trim().parse::<usize>().ok());
    if declared.is_some_and(|length| length > MAX_BODY_BYTES) {
        return Ok(StatusCode::PAYLOAD_TOO_LARGE);
    }
    // The cap also covers chunked bodies; a body that cannot be read in full is treated like an oversized one.
    let Ok(body) = body::to_bytes(body, MAX_BODY_BYTES).await else {
        return Ok(StatusCode::PAYLOAD_TOO_LARGE);
    };

    if let Ok(json) = serde_json::from_slice::<Value>(&body) {
        for violation in violations(&json) {
            tracing::warn!(
                target: "csp",
                blocked_uri = %violation.blocked_uri,
                violated_directive = %violation.violated_directive,
                effective_directive = %violation.effective_directive,
                document_uri = %violation.document_uri,
                "csp violation reported"
            );
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

fn has_accepted_content_type(request: &Request) -> bool {
    let value = request.header("content-type").unwrap_or_default();
    let media_type = value.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
    ACCEPTED_TYPES.contains(&media_type.as_str())
}

/// Legacy `{"csp-report": {...}}` (kebab-case keys) or Reporting API `[{type, body}]` (camelCase keys).
fn violations(json: &Value) -> Vec<Violation> {
    match json {
        Value::Array(items) => items
            .iter()
            .filter_map(reporting_api_violation)
            .take(MAX_REPORTS_PER_BODY)
            .collect(),
        Value::Object(map) => map
            .get("csp-report")
            .and_then(legacy_violation)
            .or_else(|| reporting_api_violation(json))
            .into_iter()
            .collect(),
        _ => Vec::new(),
    }
}

fn legacy_violation(report: &Value) -> Option<Violation> {
    build(
        report,
        [
            "blocked-uri",
            "violated-directive",
            "effective-directive",
            "document-uri",
        ],
    )
}

fn reporting_api_violation(item: &Value) -> Option<Violation> {
    if item.get("type").and_then(Value::as_str) != Some("csp-violation") {
        return None;
    }
    build(
        item.get("body")?,
        ["blockedURL", "violatedDirective", "effectiveDirective", "documentURL"],
    )
}

/// Keys in the order blocked, violated, effective, document. `None` when the object has none of them.
fn build(object: &Value, keys: [&str; 4]) -> Option<Violation> {
    let field = |key: &str| object.get(key).and_then(Value::as_str).map(sanitize);
    let [blocked, violated, effective, document] = keys.map(field);
    if [&blocked, &violated, &effective, &document]
        .iter()
        .all(|value| value.is_none())
    {
        return None;
    }
    Some(Violation {
        blocked_uri: blocked.unwrap_or_default(),
        violated_directive: violated.clone().or_else(|| effective.clone()).unwrap_or_default(),
        effective_directive: effective.or(violated).unwrap_or_default(),
        document_uri: document.unwrap_or_default(),
    })
}

fn sanitize(value: &str) -> String {
    value
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_FIELD_CHARS)
        .collect()
}
