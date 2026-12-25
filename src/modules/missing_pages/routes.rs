pub mod admin {
    use laravel::prelude::*;

    use super::super::handlers;

    /// Mount inside the `/api/v1/admin` group (already behind `JwtAuth` + `require_admin`).
    pub fn api(route: &mut Router) {
        route.get("/redirect-rules", handlers::admin_rules);
        route.post("/redirect-rules/create", handlers::store);
        route.post("/redirect-rules/update", handlers::update);
        route.post("/redirect-rules/delete", handlers::destroy);
    }
}
