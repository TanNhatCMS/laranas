use laravel::auth::Authenticated;
use laravel::inertia::{self, props};
use laravel::pagination::Paginator;
use laravel::prelude::*;
use serde_json::{Value, json};
use spatie_query_builder::{AllowedFilter, AllowedInclude, AllowedSort, Config, QueryBuilder, Value as QueryValue};

use super::service::{into_response, listing_request, page_params, run};
use crate::http::respond;
use crate::http::serialize::{share_link_json, user_json};
use crate::models::{ShareLink, User};
use crate::services::role_policy::{GlobalRole, RolePolicy};
use crate::services::share_links::ShareLinkService;
use crate::services::system_permissions::{self, USERS_VIEW};
use crate::services::team_scope::TeamScope;
use crate::services::{messages, permissions};

fn listing_config() -> Config {
    crate::modules::query_listing::runtime_config()
}

/// `fields` allowlist is deliberately empty (F3): model queries select every column, so any
/// `fields[...]` parameter is rejected and sensitive columns are dropped by the serializers.
fn user_listing(
    base: laravel::db::Builder<User>,
    request: &Request,
) -> Result<QueryBuilder<User>, spatie_query_builder::Error> {
    let query = listing_request(request)?;
    Ok(QueryBuilder::new(base, query)
        .config(listing_config())
        .allowed_filters([
            AllowedFilter::partial("name", User::name),
            AllowedFilter::partial("username", User::username),
            AllowedFilter::exact("id").parse_strings_as::<i64>(),
        ])
        .allowed_sorts([
            AllowedSort::field("id"),
            AllowedSort::field("name"),
            AllowedSort::field("username"),
            AllowedSort::field("created_at"),
        ])
        .default_sort("-created_at")
        .default_sort("id"))
}

fn role_id_param(request: &Request) -> Option<u64> {
    listing_request(request)
        .ok()?
        .data()
        .get("role_id")?
        .as_str()?
        .parse()
        .ok()
}

fn is_true(value: &QueryValue) -> bool {
    match value {
        QueryValue::Bool(flag) => *flag,
        QueryValue::String(text) => matches!(text.as_str(), "1" | "true"),
        _ => false,
    }
}

fn revoked_filter() -> AllowedFilter<ShareLink> {
    AllowedFilter::callback("revoked", |query, value: &QueryValue| {
        Ok(if is_true(value) {
            query.filter(ShareLink::revoked_at.is_not_null())
        } else {
            query.filter(ShareLink::revoked_at.is_null())
        })
    })
}

fn no_expiry_filter() -> AllowedFilter<ShareLink> {
    AllowedFilter::callback("no_expiry", |query, value: &QueryValue| {
        Ok(if is_true(value) {
            query.filter(ShareLink::expires_at.is_null())
        } else {
            query.filter(ShareLink::expires_at.is_not_null())
        })
    })
}

fn share_link_sorts() -> [AllowedSort<ShareLink>; 3] {
    [
        AllowedSort::field("id"),
        AllowedSort::field("created_at"),
        AllowedSort::field("expires_at"),
    ]
}

/// The scope is applied to `base` before the request, so a filter can only narrow it.
/// `manager` adds the filters and the include that the member endpoint must not offer.
fn share_link_listing(
    base: laravel::db::Builder<ShareLink>,
    request: &Request,
    manager: bool,
) -> Result<QueryBuilder<ShareLink>, spatie_query_builder::Error> {
    let query = listing_request(request)?;
    let mut filters = vec![
        AllowedFilter::exact("shareable_type"),
        AllowedFilter::exact("role"),
        AllowedFilter::exact("block_download"),
        revoked_filter(),
    ];
    let mut builder = QueryBuilder::new(base, query)
        .config(listing_config())
        .allowed_sorts(share_link_sorts())
        .default_sort("-created_at")
        .default_sort("id");
    if manager {
        filters.push(no_expiry_filter());
        filters.push(AllowedFilter::exact("created_by").parse_strings_as::<i64>());
        builder = builder.allowed_includes([AllowedInclude::callback("creator", |query| {
            Ok(query.with(ShareLink::creator))
        })]);
    }
    Ok(builder.allowed_filters(filters))
}

fn share_link_item(link: &ShareLink) -> Value {
    let mut value = share_link_json(link);
    if let Some(creator) = link.creator.try_loaded() {
        value["creator"] = user_json(creator);
    }
    value
}

fn envelope<M>(key: &str, page: &Paginator<M>, map: impl Fn(&M) -> Value) -> Response {
    let items: Vec<Value> = page.items().iter().map(map).collect();
    let paginator = Paginator::new(items, page.total(), page.per_page(), page.current_page());
    respond::ok(json!({ key: paginator }))
}

/// GET /api/v1/admin/users — needs `users.view`; `role_id` keeps the holders of one role.
/// The `/admin` group already has `require_admin`; the handler re-checks so it does not depend on how the route is mounted.
pub async fn admin_users(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    if !system_permissions::allows(user.id, USERS_VIEW).await? {
        return Ok(respond::forbidden(messages::permission_denied()));
    }
    let params = page_params(&request);
    let base = match role_id_param(&request) {
        Some(role_id) => {
            let names: Vec<String> = permissions::find_role_name(role_id).await?.into_iter().collect();
            let holders: Vec<u64> = permissions::user_ids_with_any_role(&names).await?.into_iter().collect();
            User::query().filter(User::id.is_in(holders))
        }
        None => User::query(),
    };
    let builder = match user_listing(base, &request) {
        Ok(builder) => builder,
        Err(error) => return into_response(error),
    };
    let (admins, managers) = crate::http::handlers::auth::role_sets().await?;
    match run(builder, params).await {
        Ok(page) => {
            let ids: Vec<u64> = page.items().iter().map(|u| u.id).collect();
            let extra_roles = permissions::custom_roles_of(&ids).await?;
            Ok(envelope("users", &page, |u| {
                let mut value = crate::http::handlers::auth::user_with_role(u, &admins, &managers);
                value["extra_roles"] = json!(extra_roles.get(&u.id).map_or(&[][..], Vec::as_slice));
                value
            }))
        }
        Err(error) => into_response(error),
    }
}

/// GET /api/v1/manager/share-links — links to items in the manager's drives, whoever made them;
/// every link for an admin.
pub async fn manager_share_links(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let scoped = match TeamScope::for_user(user.id).await?.share_link_ids().await? {
        Some(ids) => ShareLink::query().filter(ShareLink::id.is_in(ids)),
        None => ShareLink::query(),
    };
    list_share_links(scoped, &request, true).await
}

/// GET /api/v1/share-links — only the caller's own links.
pub async fn member_share_links(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let scoped = ShareLink::query().filter(ShareLink::created_by.eq(user.id));
    list_share_links(scoped, &request, false).await
}

async fn list_share_links(
    base: laravel::db::Builder<ShareLink>,
    request: &Request,
    manager: bool,
) -> respond::ApiResult {
    let params = page_params(request);
    let builder = match share_link_listing(base, request, manager) {
        Ok(builder) => builder,
        Err(error) => return into_response(error),
    };
    match run(builder, params).await {
        Ok(page) if manager => {
            let ids: Vec<u64> = page.items().iter().map(|link| link.id).collect();
            let places = ShareLinkService::places(&ids).await?;
            Ok(envelope("share_links", &page, |link| {
                let mut value = share_link_item(link);
                let place = places.get(&link.id);
                value["item_name"] = json!(place.and_then(|p| p.item_name.as_deref()));
                value["drive_name"] = json!(place.and_then(|p| p.drive_name.as_deref()));
                value["item_trashed"] = json!(place.is_some_and(|p| p.item_trashed));
                value
            }))
        }
        Ok(page) => Ok(envelope("share_links", &page, share_link_item)),
        Err(error) => into_response(error),
    }
}

/// GET /share-links — page for any signed-in user (`Authenticate` at the mount).
pub async fn member_share_links_page(Authenticated(_user): Authenticated<User>) -> laravel::Result<Response> {
    Ok(inertia::render("member/ShareLinks", props! {}).into_response())
}

/// GET /manager/share-links — manager or admin; others go to `/`.
pub async fn manager_share_links_page(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    let role = RolePolicy::role_of(user.id).await?;
    if role == GlobalRole::Member {
        return Ok(laravel::http::Redirect::to("/").into_response());
    }
    let no_team = TeamScope::for_role(user.id, role).await?.is_empty();
    Ok(inertia::render("manager/ShareLinks", props! { no_team }).into_response())
}

/// GET /admin/users — needs `users.view`; others go to `/`.
pub async fn admin_users_page(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    if system_permissions::allows(user.id, USERS_VIEW).await? {
        Ok(inertia::render("admin/Users", props! {}).into_response())
    } else {
        Ok(laravel::http::Redirect::to("/").into_response())
    }
}
