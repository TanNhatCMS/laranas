use laravel::inertia::{self, Props, props};
use laravel::prelude::*;
use serde_json::json;

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        // User hien tai cho FE (thay `localStorage['jwt']` cua Angular):
        // `null` khi chua dang nhap.
        let user: Option<crate::models::User> = request.user().await?;
        let role = match &user {
            Some(u) => crate::services::role_policy::RolePolicy::role_of(u.id).await?.as_str(),
            None => "member",
        };
        Ok(props! {
            name => laravel::config().app.name.clone(),
            auth => json!({ "user": user.map(|u| crate::http::serialize::user_json(&u)), "role": role }),
            status => request.session().ok().and_then(|session| session.get::<String>("status")),
            // The SSR bundle stamps antd's server-rendered <style> tags with it (resources/js/ssr.tsx).
            csp_nonce => laravel::view::csp_nonce(),
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}
