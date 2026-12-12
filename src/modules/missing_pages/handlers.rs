use serde_json::json;

use super::service::LEGACY_REDIRECTS;
use crate::http::respond;
use crate::models::User;
use crate::services::messages;
use laravel::auth::Authenticated;

/// Read-only: rules live in code, there is no write endpoint. The `/admin` group already
/// has `require_admin`; the handler re-checks so it does not depend on how the route is mounted.
pub async fn admin_rules(Authenticated(user): Authenticated<User>) -> respond::ApiResult {
    if !user.has_role("admin").await? {
        return Ok(respond::forbidden(messages::permission_denied()));
    }
    let rules: Vec<_> = LEGACY_REDIRECTS
        .iter()
        .map(|rule| json!({ "from": rule.from, "to": rule.to, "status": rule.status }))
        .collect();
    Ok(respond::ok(json!({ "rules": rules })))
}
