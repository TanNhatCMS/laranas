//! Area_Route_Map: which route belongs to which area and guard.

use laravel::auth::Authenticate;
use laravel::prelude::*;

use crate::http::handlers::{
    dashboard, team_account_locks, team_accounts, team_drives, team_members, team_share_links,
};
use crate::http::middleware::require_manager_or_admin;
use crate::modules::{csp, health, missing_pages, query_listing, suspicious_login};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Area {
    Public,
    Member,
    Manager,
    Admin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Page,
    Api,
    Probe,
    Report,
}

#[derive(Debug, Clone, Copy)]
pub struct AreaRoute {
    pub method: &'static str,
    pub path: &'static str,
    pub kind: Kind,
    pub area: Area,
    pub module: &'static str,
}

const fn row(path: &'static str, kind: Kind, area: Area, module: &'static str) -> AreaRoute {
    AreaRoute {
        method: "GET",
        path,
        kind,
        area,
        module,
    }
}

/// The rows of the Area_Route_Map (the design's 18 plus the three role dashboards and the team page). `/login` is the existing page, mounted in `web.rs`.
/// Every row is a GET except the CSP report receiver.
pub const AREA_ROUTES: &[AreaRoute] = &[
    row("/login", Kind::Page, Area::Public, "response_cache"),
    row("/health", Kind::Probe, Area::Public, "health"),
    row("/health/json", Kind::Probe, Area::Public, "health"),
    row("/member/dashboard", Kind::Page, Area::Member, "dashboard"),
    row("/manager/dashboard", Kind::Page, Area::Manager, "dashboard"),
    row("/admin/dashboard", Kind::Page, Area::Admin, "dashboard"),
    row("/share-links", Kind::Page, Area::Member, "query_listing"),
    row("/security/logins", Kind::Page, Area::Member, "suspicious_login"),
    row("/manager/team", Kind::Page, Area::Manager, "team"),
    row("/manager/share-links", Kind::Page, Area::Manager, "query_listing"),
    row("/manager/login-attempts", Kind::Page, Area::Manager, "suspicious_login"),
    row("/admin/users", Kind::Page, Area::Admin, "query_listing"),
    row("/admin/login-attempts", Kind::Page, Area::Admin, "suspicious_login"),
    row("/admin/health", Kind::Page, Area::Admin, "health"),
    row("/api/v1/share-links", Kind::Api, Area::Member, "query_listing"),
    row("/api/v1/security/logins", Kind::Api, Area::Member, "suspicious_login"),
    row("/api/v1/manager/share-links", Kind::Api, Area::Manager, "query_listing"),
    row(
        "/api/v1/manager/login-attempts",
        Kind::Api,
        Area::Manager,
        "suspicious_login",
    ),
    row("/api/v1/admin/users", Kind::Api, Area::Admin, "query_listing"),
    row(
        "/api/v1/admin/login-attempts",
        Kind::Api,
        Area::Admin,
        "suspicious_login",
    ),
    row("/api/v1/admin/redirect-rules", Kind::Api, Area::Admin, "missing_pages"),
    AreaRoute {
        method: "POST",
        path: "/csp-report",
        kind: Kind::Report,
        area: Area::Public,
        module: "csp",
    },
];

/// Mount inside `/api/v1`, behind `JwtAuth`.
pub fn mount_api_member(route: &mut Router) {
    query_listing::routes::member::api(route);
    suspicious_login::routes::member::api(route);
}

/// Mount inside `/api/v1`, behind `JwtAuth`; adds the `/manager` prefix and `require_manager_or_admin`.
pub fn mount_api_manager(route: &mut Router) {
    route
        .prefix("/manager")
        .middleware(require_manager_or_admin)
        .group(|route| {
            query_listing::routes::manager::api(route);
            suspicious_login::routes::manager::api(route);
            route.post("/drives", team_drives::index);
            route.post("/drives/create", team_drives::store);
            route.post("/drives/members", team_members::index);
            route.post("/drives/members/update", team_members::update);
            route.post("/drives/members/delete", team_members::destroy);
            route.post("/accounts/create", team_accounts::store);
            route.post("/accounts/update", team_accounts::update);
            route.post("/accounts/lock", team_account_locks::update);
            route.post("/share-links/revoke", team_share_links::revoke);
        });
}

/// Mount inside the existing `/api/v1/admin` group (`require_admin` already applied).
pub fn mount_api_admin(route: &mut Router) {
    query_listing::routes::admin::api(route);
    suspicious_login::routes::admin::api(route);
    missing_pages::routes::admin::api(route);
}

/// Unguarded probes: `/health`, and `/health/json` (token checked in its handler).
pub fn mount_public(route: &mut Router) {
    health::routes::public(route);
    csp::routes::public(route);
}

/// Page routes: `Authenticate`, with the role check inside each handler (F23).
pub fn mount_pages(route: &mut Router) {
    route.middleware(Authenticate).group(|route| {
        route.get("/member/dashboard", dashboard::member_page);
        route.get("/manager/dashboard", dashboard::manager_page);
        route.get("/admin/dashboard", dashboard::admin_page);
        route.get("/manager/team", team_drives::page);
        query_listing::routes::member::pages(route);
        suspicious_login::routes::member::pages(route);
        query_listing::routes::manager::pages(route);
        suspicious_login::routes::manager::pages(route);
        query_listing::routes::admin::pages(route);
        suspicious_login::routes::admin::pages(route);
    });
    // Carries `Authenticate` itself.
    health::routes::admin::pages(route);
}
