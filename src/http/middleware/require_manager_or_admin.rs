use laravel::http::{Next, middleware};
use laravel::prelude::*;

use crate::http::respond;
use crate::services::messages;
use crate::services::role_policy::{GlobalRole, RolePolicy};

/// Middleware cho route cho phep Manager va Admin toan cuc. Loi doc vai tro
/// (DB) coi nhu tu choi, khong dung `?` vi ham tra `Response`.
#[middleware]
pub async fn require_manager_or_admin(request: Request, next: Next) -> Response {
    let authorized = match request.user().await {
        Ok(Some(user)) => {
            let user: crate::models::User = user;
            RolePolicy::role_of(user.id)
                .await
                .map(|role| role != GlobalRole::Member)
                .unwrap_or(false)
        }
        _ => false,
    };
    if !authorized {
        return respond::forbidden(messages::permission_denied()).into_response();
    }
    next.run(request).await
}
