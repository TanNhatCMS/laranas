use laravel::inertia::{self, props};
use laravel::prelude::*;
use spatie_health::Context;
use spatie_health::integration::{Cache, HealthFactory, SystemClock, blocking};
use spatie_health::web::{self, Endpoint, EndpointOptions};

use super::config::HealthSettings;
use super::service::latest_snapshot;
use crate::models::User;
use crate::modules::image_optimizer::{OptimizerSettings, tools_status};
use crate::services::access_denials;
use crate::services::system_permissions::{AUDIT_VIEW, HEALTH_VIEW, allows};

const SECRET_HEADER: &str = "X-Secret-Token";
const FORBIDDEN: &str = r#"{"error":"Forbidden"}"#;

/// GET /health: no token, `?fresh` ignored, status only (F14, F18).
pub async fn simple() -> laravel::Result<Response> {
    run(Endpoint::Simple, web::Request::default(), None).await
}

/// GET /health/json: 403 unless the token is non-blank and matches; `?fresh`
/// is honoured only after that check, inside the library (F14).
pub async fn json(request: Request) -> laravel::Result<Response> {
    let token = laravel::config()
        .section::<HealthSettings>()
        .secret_token
        .clone()
        .filter(|token| !token.trim().is_empty());
    let Some(token) = token else {
        return Ok(forbidden());
    };
    let input = web::Request {
        headers: request
            .header(SECRET_HEADER)
            .map(|value| (SECRET_HEADER.to_owned(), value.to_owned()))
            .into_iter()
            .collect(),
        fresh: request
            .uri()
            .query()
            .is_some_and(|query| query.split('&').any(|part| part.split('=').next() == Some("fresh"))),
    };
    run(Endpoint::Json, input, Some(token)).await
}

async fn run(endpoint: Endpoint, input: web::Request, secret_token: Option<String>) -> laravel::Result<Response> {
    if !super::provider_registered() {
        crate::modules::warn_missing_provider("health");
        return Ok(unavailable());
    }
    // Resolved here, not as an Inject parameter, so a missing provider answers 503 instead of 500.
    let factory = laravel::resolve::<HealthFactory>().await?;
    let response = blocking(move || {
        let config = laravel::config();
        let mut options: EndpointOptions = config.section::<EndpointOptions>().clone();
        options.secret_token = secret_token;
        let cache = Cache::new(laravel::cache::manager().default_store()?)?;
        let context = Context {
            config: &config,
            cache: &cache,
            clock: &SystemClock,
        };
        web::handle(endpoint, &input, &options, &mut (factory.0)()?, &context)
    })
    .await?;
    let mut output = Response::new(response.body).with_status(response.status);
    for (key, value) in response.headers {
        output = output.with_header(key, value);
    }
    Ok(output)
}

/// 503 for `/health` and `/health/json` when the health provider is not registered.
fn unavailable() -> Response {
    Response::new(r#"{"status":"unavailable"}"#)
        .with_status(503)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "no-store")
}

fn forbidden() -> Response {
    Response::new(FORBIDDEN)
        .with_status(403)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "no-store")
}

/// GET /admin/health: Inertia page for holders of `health.view`, everyone else goes to `/` (F15, F23).
pub async fn admin_page(request: Request) -> laravel::Result<Response> {
    let user: Option<User> = request.user().await?;
    match user {
        Some(user) if allows(user.id, HEALTH_VIEW).await? => {
            let snapshot = latest_snapshot().await?.map(serde_json::to_value).transpose()?;
            let optimizer_tools = tools_status(laravel::config().section::<OptimizerSettings>());
            // Tên người và địa chỉ mạng thuộc về nhật ký, không phải về giám sát.
            let denials = if allows(user.id, AUDIT_VIEW).await? {
                Some(access_denials::recent().await?)
            } else {
                None
            };
            Ok(inertia::render("admin/Health", props! { snapshot, optimizer_tools, denials }).into_response())
        }
        _ => Ok(laravel::http::Redirect::to("/").into_response()),
    }
}
