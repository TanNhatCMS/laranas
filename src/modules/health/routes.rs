use laravel::prelude::*;

use super::handlers;

/// Unguarded; `/health/json` checks its own secret token.
pub fn public(route: &mut Router) {
    route.get("/health", handlers::simple);
    route.get("/health/json", handlers::json);
}

pub mod admin {
    use laravel::auth::Authenticate;
    use laravel::prelude::*;

    use super::handlers;

    /// Page route: `Authenticate` plus the handler's role check (F23).
    pub fn pages(route: &mut Router) {
        route
            .get("/admin/health", handlers::admin_page)
            .middleware(Authenticate);
    }
}
