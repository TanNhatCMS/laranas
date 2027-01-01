use laravel::auth::Authenticated;
use laravel::db::Builder;
use laravel::inertia::{self, props};
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Map, Value, json};
use spatie_query_builder::{AllowedFilter, AllowedSort, Config, FilterOperator, QueryBuilder, QueryBuilderRequest};

use super::service::LoginAttemptRow;
use crate::http::respond;
use crate::models::User;
use crate::modules::query_listing::{into_response, listing_request, page_params, run};
use crate::modules::url_signing::{UrlSigning, UrlSigningConfig};
use crate::services::activity_log::{ActivityLogService, SUBJECT_TYPE_USER};
use crate::services::messages;
use crate::services::role_policy::{GlobalRole, RolePolicy};
use crate::services::system_permissions::{self, LOGINS_VIEW};
use crate::services::team_scope::TeamScope;

pub const ACTION_LOGIN_ATTEMPTS_VIEWED: &str = "login_attempts_viewed";
const ROUTE_MANAGER: &str = "/api/v1/manager/login-attempts";
const ROUTE_ADMIN: &str = "/api/v1/admin/login-attempts";

/// Never includes `data` (the serialized attempt with IP details, user agent and fingerprint).
pub fn login_attempt_json(row: &LoginAttemptRow) -> Value {
    json!({
        "id": row.id,
        "user_id": row.user_id.as_deref().and_then(|raw| raw.parse::<u64>().ok()),
        "ip_address": row.ip_address,
        "score": row.risk_score,
        "blocked": row.blocked,
        "created_at": Timestamp::from_second(row.observed_at).ok(),
    })
}

/// Without the IP address: a manager can add anyone to a drive, which must not reveal where they sign in from.
fn team_attempt_json(row: &LoginAttemptRow) -> Value {
    let mut value = login_attempt_json(row);
    if let Some(fields) = value.as_object_mut() {
        fields.remove("ip_address");
    }
    value
}

fn listing_config() -> Config {
    crate::modules::query_listing::runtime_config()
}

fn created_at_sort() -> AllowedSort<LoginAttemptRow> {
    AllowedSort::field("created_at").internal_name("observed_at")
}

fn base_listing(
    base: Builder<LoginAttemptRow>,
    query: QueryBuilderRequest,
    filters: Vec<AllowedFilter<LoginAttemptRow>>,
) -> QueryBuilder<LoginAttemptRow> {
    QueryBuilder::new(base, query)
        .config(listing_config())
        .allowed_filters(filters)
        .allowed_sorts([created_at_sort()])
        .default_sort("-created_at")
}

fn admin_filters() -> Vec<AllowedFilter<LoginAttemptRow>> {
    vec![
        AllowedFilter::exact("user_id"),
        AllowedFilter::exact("blocked"),
        AllowedFilter::operator("score", FilterOperator::Dynamic)
            .parse_strings_as::<i64>()
            .internal_name("risk_score"),
    ]
}

/// The request without `filter[user_id]`: the member scope is fixed by the caller (Requirement 13.5).
fn without_user_filter(request: &Request) -> Result<QueryBuilderRequest, spatie_query_builder::Error> {
    let mut data: Map<String, Value> = listing_request(request)?.data().clone();
    let name = listing_config().parameters.filter;
    match name {
        Some(name) => {
            if let Some(Value::Object(filters)) = data.get_mut(&name) {
                filters.remove("user_id");
            }
        }
        None => {
            data.remove("user_id");
        }
    }
    QueryBuilderRequest::new(Value::Object(data))
}

fn envelope(page: &Paginator<LoginAttemptRow>, item: fn(&LoginAttemptRow) -> Value) -> Response {
    let items: Vec<Value> = page.items().iter().map(item).collect();
    let paginator = Paginator::new(items, page.total(), page.per_page(), page.current_page());
    respond::ok(json!({ "attempts": paginator }))
}

/// Route and filter values only: no rows, no IP addresses (Requirement 13.9).
async fn record_read(user: &User, route: &str, request: &Request) {
    let filters = listing_request(request)
        .map(|query| Value::Object(query.filters(&listing_config())))
        .unwrap_or_else(|_| json!({}));
    ActivityLogService::record_subject(
        Some(user.id),
        ACTION_LOGIN_ATTEMPTS_VIEWED,
        SUBJECT_TYPE_USER,
        user.id,
        Some(json!({ "route": route, "filters": filters })),
    )
    .await;
}

/// GET /api/v1/security/logins — only the caller's own attempts.
pub async fn member_history(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let params = page_params(&request);
    let query = match without_user_filter(&request) {
        Ok(query) => query,
        Err(error) => return into_response(error),
    };
    let scoped = LoginAttemptRow::query()
        .filter(LoginAttemptRow::user_type.eq(std::any::type_name::<User>()))
        .filter(LoginAttemptRow::user_id.eq(user.id.to_string()));
    match run(base_listing(scoped, query, vec![]), params).await {
        Ok(page) => Ok(envelope(&page, login_attempt_json)),
        Err(error) => into_response(error),
    }
}

/// GET /api/v1/manager/login-attempts — attempts of the manager's drive members, without IP addresses;
/// every attempt, with its IP address, for an admin.
pub async fn manager_attempts(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let role = RolePolicy::role_of(user.id).await?;
    if role == GlobalRole::Member {
        return Ok(respond::forbidden(messages::permission_denied()));
    }
    let params = page_params(&request);
    let query = match listing_request(&request) {
        Ok(query) => query,
        Err(error) => return into_response(error),
    };
    let scope = TeamScope::for_role(user.id, role).await?;
    let base = match scope.member_ids().await? {
        Some(ids) => LoginAttemptRow::query()
            .filter(LoginAttemptRow::user_type.eq(std::any::type_name::<User>()))
            .filter(LoginAttemptRow::user_id.is_in(ids.iter().map(u64::to_string).collect::<Vec<_>>())),
        None => LoginAttemptRow::query(),
    };
    let item = if scope.is_all() {
        login_attempt_json
    } else {
        team_attempt_json
    };
    match run(base_listing(base, query, vec![]), params).await {
        Ok(page) => {
            record_read(&user, ROUTE_MANAGER, &request).await;
            Ok(envelope(&page, item))
        }
        Err(error) => into_response(error),
    }
}

/// GET /api/v1/admin/login-attempts — every attempt, filtered by `user_id`, `blocked`, `score`.
pub async fn admin_attempts(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    if !system_permissions::allows(user.id, LOGINS_VIEW).await? {
        return Ok(respond::forbidden(messages::permission_denied()));
    }
    let params = page_params(&request);
    let query = match listing_request(&request) {
        Ok(query) => query,
        Err(error) => return into_response(error),
    };
    match run(base_listing(LoginAttemptRow::query(), query, admin_filters()), params).await {
        Ok(page) => {
            record_read(&user, ROUTE_ADMIN, &request).await;
            Ok(envelope(&page, login_attempt_json))
        }
        Err(error) => into_response(error),
    }
}

/// GET /security/logins — page for any signed-in user (`Authenticate` at the mount).
/// Passes `highlight_attempt` only when the request URL carries a valid signature (F25).
pub async fn member_history_page(
    Authenticated(_user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Response> {
    match signed_attempt(&request) {
        Some(highlight_attempt) => {
            Ok(inertia::render("member/LoginHistory", props! { highlight_attempt }).into_response())
        }
        None => Ok(inertia::render("member/LoginHistory", props! {}).into_response()),
    }
}

/// The `attempt` value when `{APP_URL}{path}?{query}` passes `UrlSigning::validate`; the `Host` header is never used.
/// The signer is built from `UrlSigningConfig` like `mail.rs` (the container singleton is wired in task 11.2).
fn signed_attempt(request: &Request) -> Option<String> {
    let config = laravel::config();
    let config = config.section::<UrlSigningConfig>();
    let signing = UrlSigning::new(&config.key, &config.app_url).ok()?;
    let uri = request.uri();
    let query = uri.query()?;
    let url = format!("{}{}?{query}", config.app_url.trim_end_matches('/'), uri.path());
    if !signing.validate(&url) {
        return None;
    }
    let attempt = query.split('&').find_map(|pair| pair.strip_prefix("attempt="))?;
    let plain = !attempt.is_empty()
        && attempt
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    plain.then(|| attempt.to_string())
}

/// GET /manager/login-attempts — manager or admin; others go to `/`.
pub async fn manager_attempts_page(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    let role = RolePolicy::role_of(user.id).await?;
    if role == GlobalRole::Member {
        return Ok(laravel::http::Redirect::to("/").into_response());
    }
    let no_team = TeamScope::for_role(user.id, role).await?.is_empty();
    Ok(inertia::render("manager/LoginAttempts", props! { no_team }).into_response())
}

/// GET /admin/login-attempts — needs `logins.view`; others go to `/`.
pub async fn admin_attempts_page(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    if system_permissions::allows(user.id, LOGINS_VIEW).await? {
        Ok(inertia::render("admin/LoginAttempts", props! {}).into_response())
    } else {
        Ok(laravel::http::Redirect::to("/").into_response())
    }
}
