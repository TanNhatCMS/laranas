//! Unit tests for the `query_listing` module (Req 2.7, 2.8, 2.12, 2.13, 2.14).
//!
//! The listing routes are not mounted globally yet (task 11.1), so the test app mounts the
//! handlers itself, with `require_manager_or_admin` on the manager route like the real mount.

use app::models::{ShareLink, User};
use laravel::prelude::*;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::Value;

fn listing_app() -> Application {
    app::testing::configure().create()
}

async fn user_named(name: &str, hours_ago: i64) -> laravel::Result<User> {
    let name = name.to_string();
    User::factory()
        .state(move |user, _| user.name(name.as_str()).created_at(laravel::now() - hours_ago.hours()))
        .create()
        .await
}

async fn link_made(owner: &User, hours_ago: i64) -> laravel::Result<ShareLink> {
    ShareLink::factory()
        .state(move |link, _| link.created_at(laravel::now() - hours_ago.hours()))
        .for_(ShareLink::creator, owner)
        .create()
        .await
}

/// Ids of the listed items, in response order.
fn ids(json: &Value, key: &str) -> Vec<u64> {
    json["data"][key]["data"]
        .as_array()
        .unwrap_or_else(|| panic!("no `{key}` page in {json}"))
        .iter()
        .map(|item| item["id"].as_u64().expect("id"))
        .collect()
}

#[laravel::test(app = listing_app)]
async fn sort_by_created_at_descending_lists_newest_first(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let oldest = user_named("Oldest", 30).await?;
    let newest = user_named("Newest", 10).await?;
    let middle = user_named("Middle", 20).await?;

    let json: Value = app
        .get("/api/v1/admin/users?sort=-created_at&per_page=100")
        .acting_as(&admin)
        .await
        .assert_ok()
        .json();

    let mine = [oldest.id, newest.id, middle.id];
    let listed: Vec<u64> = ids(&json, "users").into_iter().filter(|id| mine.contains(id)).collect();
    assert_eq!(listed, vec![newest.id, middle.id, oldest.id]);
    Ok(())
}

#[laravel::test(app = listing_app)]
async fn name_filter_ignores_case(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let hit = user_named("Zeppelin Quokka", 1).await?;
    let miss = user_named("Someone Else", 2).await?;

    for needle in ["quokka", "QUOKKA", "QuOkKa"] {
        let json: Value = app
            .get(format!("/api/v1/admin/users?filter[name]={needle}&per_page=100"))
            .acting_as(&admin)
            .await
            .assert_ok()
            .json();
        let listed = ids(&json, "users");
        assert!(listed.contains(&hit.id), "{needle} should match: {json}");
        assert!(!listed.contains(&miss.id), "{needle} should not match the other user");
    }
    Ok(())
}

#[laravel::test(app = listing_app)]
async fn non_admins_get_403_on_the_user_listing(app: Application) -> laravel::Result<()> {
    let manager = User::factory().manager().create().await?;
    let member = User::factory().member().create().await?;

    app.get("/api/v1/admin/users")
        .acting_as(&manager)
        .await
        .assert_status(403);
    app.get("/api/v1/admin/users")
        .acting_as(&member)
        .await
        .assert_status(403);
    Ok(())
}

#[laravel::test(app = listing_app)]
async fn members_get_403_on_the_manager_share_links(app: Application) -> laravel::Result<()> {
    let member = User::factory().member().create().await?;
    let manager = User::factory().manager().create().await?;
    let admin = User::factory().admin().create().await?;

    app.get("/api/v1/manager/share-links")
        .acting_as(&member)
        .await
        .assert_status(403);
    app.get("/api/v1/manager/share-links")
        .acting_as(&manager)
        .await
        .assert_ok();
    app.get("/api/v1/manager/share-links")
        .acting_as(&admin)
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test(app = listing_app)]
async fn admin_sees_links_of_every_owner_on_the_manager_listing(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let owner = User::factory().member().create().await?;
    let link = link_made(&owner, 1).await?;

    let json: Value = app
        .get("/api/v1/manager/share-links?per_page=100")
        .acting_as(&admin)
        .await
        .assert_ok()
        .json();
    assert!(ids(&json, "share_links").contains(&link.id));
    Ok(())
}

#[laravel::test(app = listing_app)]
async fn member_endpoint_never_returns_another_users_link(app: Application) -> laravel::Result<()> {
    let me = User::factory().member().create().await?;
    let other = User::factory().member().create().await?;
    let mine = link_made(&me, 1).await?;
    let theirs = link_made(&other, 2).await?;

    let json: Value = app
        .get("/api/v1/share-links?per_page=100")
        .acting_as(&me)
        .await
        .assert_ok()
        .json();
    assert_eq!(ids(&json, "share_links"), vec![mine.id]);

    // The caller cannot widen the scope by asking for the other owner's links.
    let widened = app
        .get(format!("/api/v1/share-links?filter[created_by]={}", other.id))
        .acting_as(&me)
        .await;
    if widened.status().as_u16() == 200 {
        let json: Value = widened.json();
        assert!(!ids(&json, "share_links").contains(&theirs.id));
    } else {
        widened.assert_status(400);
    }
    Ok(())
}
