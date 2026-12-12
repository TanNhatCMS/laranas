//! One function per area and kind (F26). Mounting and guards belong to the Area_Route_Map.

pub mod member {
    use laravel::prelude::*;

    use super::super::handlers;

    /// Mount inside `/api/v1` behind `JwtAuth`.
    pub fn api(route: &mut Router) {
        route.get("/share-links", handlers::member_share_links);
    }

    /// Mount behind `Authenticate`.
    pub fn pages(route: &mut Router) {
        route.get("/share-links", handlers::member_share_links_page);
    }
}

pub mod manager {
    use laravel::prelude::*;

    use super::super::handlers;

    /// Mount inside the `/api/v1/manager` group (`require_manager_or_admin`). Read-only.
    pub fn api(route: &mut Router) {
        route.get("/share-links", handlers::manager_share_links);
    }

    /// Mount behind `Authenticate`; the handler checks the role.
    pub fn pages(route: &mut Router) {
        route.get("/manager/share-links", handlers::manager_share_links_page);
    }
}

pub mod admin {
    use laravel::prelude::*;

    use super::super::handlers;

    /// Mount inside the `/api/v1/admin` group (`require_admin`).
    pub fn api(route: &mut Router) {
        route.get("/users", handlers::admin_users);
    }

    /// Mount behind `Authenticate`; the handler checks the role.
    pub fn pages(route: &mut Router) {
        route.get("/admin/users", handlers::admin_users_page);
    }
}
