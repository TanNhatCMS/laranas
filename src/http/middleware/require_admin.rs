use laravel::http::{Next, middleware};
use laravel::prelude::*;

use crate::http::respond;
use crate::services::messages;

/// Middleware `role:admin` goc: chi user co role `admin` toan cuc moi qua.
/// Tra 403 envelope `{success:false, message: permission_denied}` (giong
/// handler goc tu check) thay vi 403 mac dinh cua framework.
#[middleware]
pub async fn require_admin(request: Request, next: Next) -> Response {
    let authorized = match request.user().await {
        Ok(Some(user)) => {
            let user: crate::models::User = user;
            user.has_role("admin").await.unwrap_or(false)
        }
        _ => false,
    };
    if !authorized {
        return respond::forbidden(messages::permission_denied()).into_response();
    }
    next.run(request).await
}
