use laravel::inertia::{self, Props, props};
use laravel::prelude::*;
use serde_json::json;

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        // User hien tai cho FE (thay `localStorage['jwt']` cua Angular):
        // `null` khi chua dang nhap.
        let user: Option<crate::models::User> = request.user().await?;
        // `permissions`: quyen he thong, de giao dien an muc khong dung duoc; may chu van tu kiem tra.
        let (role, permissions) = match &user {
            Some(u) => {
                let access = crate::services::system_permissions::SystemAccess::of(u.id).await?;
                (access.role().as_str(), access.names())
            }
            None => ("member", Vec::new()),
        };
        Ok(props! {
            name => laravel::config().app.name.clone(),
            auth => json!({ "user": user.map(|u| crate::http::serialize::user_json(&u)), "role": role, "permissions": permissions }),
            status => request.session().ok().and_then(|session| session.get::<String>("status")),
            // The SSR bundle stamps antd's server-rendered <style> tags with it (resources/js/ssr.tsx).
            csp_nonce => laravel::view::csp_nonce(),
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}
