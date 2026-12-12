//! One function per area and kind (F26). Mounting and guards belong to the Area_Route_Map.

pub mod member {
    use laravel::prelude::*;

    use super::super::handlers;

    /// Mount inside `/api/v1` behind `JwtAuth`.
    pub fn api(route: &mut Router) {
        route.get("/security/logins", handlers::member_history);
    }

    /// Mount behind `Authenticate`.
    pub fn pages(route: &mut Router) {
        route.get("/security/logins", handlers::member_history_page);
    }
}

pub mod manager {
    use laravel::prelude::*;

    use super::super::handlers;

    /// Mount inside the `/api/v1/manager` group (`require_manager_or_admin`). Read-only.
    pub fn api(route: &mut Router) {
        route.get("/login-attempts", handlers::manager_attempts);
    }

    /// Mount behind `Authenticate`; the handler checks the role.
    pub fn pages(route: &mut Router) {
        route.get("/manager/login-attempts", handlers::manager_attempts_page);
    }
}

pub mod admin {
    use laravel::prelude::*;

    use super::super::handlers;

    /// Mount inside the `/api/v1/admin` group (`require_admin`).
    pub fn api(route: &mut Router) {
        route.get("/login-attempts", handlers::admin_attempts);
    }

    /// Mount behind `Authenticate`; the handler checks the role.
    pub fn pages(route: &mut Router) {
        route.get("/admin/login-attempts", handlers::admin_attempts_page);
    }
}
