//! Revoking the links of the team (docs/ke-hoach-nhom-quan-ly.md, part 3).

mod support;

use app::models::{File, Folder, ShareLink, User};
use app::services::shared_drives::{SharedDrive, SharedDriveService};
use laravel::db::{self, col, values};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};
use serde_json::{Value, json};

struct Team {
    admin: User,
    manager: User,
    editor: User,
    root: Folder,
    mine: SharedDrive,
    /// Link of `editor` to a file in a subfolder of `mine`.
    on_file: ShareLink,
    on_root: ShareLink,
    /// Link to the root of a drive the manager does not manage.
    foreign: ShareLink,
}

async fn team() -> laravel::Result<Team> {
    support::root_folder().await?;
    let admin = User::factory().admin().create().await?;
    let manager = User::factory().manager().create().await?;
    let editor = User::factory().member().create().await?;
    let mine = support::shared_drive(&admin, "Mine").await?;
    let other = support::shared_drive(&admin, "Other").await?;
    for (user, role) in [(&manager, "admin"), (&editor, "editor")] {
        SharedDriveService::add_member(mine.id, user.id, role)
            .await
            .map_err(|e| laravel::Error::msg(format!("add_member: {e:?}")))?;
    }
    let root = Folder::find_or_fail(mine.root_folder_id).await?;
    let sub = Folder::factory().child_of(&root).create().await?;
    let file = File::factory()
        .state(|file, _| file.name(Some("report.pdf".to_string())))
        .for_(File::folder, &sub)
        .for_(File::user, &editor)
        .create()
        .await?;
    let on_file = ShareLink::factory()
        .of_file(&file)
        .for_(ShareLink::creator, &editor)
        .create()
        .await?;
    let on_root = ShareLink::factory()
        .state(|link, _| link.expires_at(Some(laravel::now() + 24.hours())))
        .of_folder(&root)
        .create()
        .await?;
    let other_root = Folder::find_or_fail(other.root_folder_id).await?;
    let foreign = ShareLink::factory().of_folder(&other_root).create().await?;
    Ok(Team {
        admin,
        manager,
        editor,
        root,
        mine,
        on_file,
        on_root,
        foreign,
    })
}

async fn revoke(app: &Application, user: &User, ids: Value) -> TestResponse {
    app.post("/api/v1/manager/share-links/revoke")
        .acting_as(user)
        .json(json!({ "ids": ids }))
        .await
}

async fn revoked_at(link: &ShareLink) -> laravel::Result<Option<Timestamp>> {
    Ok(ShareLink::find_or_fail(link.id).await?.revoked_at)
}

async fn revocations_logged() -> laravel::Result<usize> {
    Ok(
        db::query!("SELECT id FROM activity_log WHERE description = 'share_revoked'")
            .select()
            .await?
            .len(),
    )
}

async fn listed(app: &Application, user: &User, query: &str) -> Vec<Value> {
    let json: Value = app
        .get(format!("/api/v1/manager/share-links?per_page=100{query}"))
        .acting_as(user)
        .await
        .assert_ok()
        .json();
    json["data"]["share_links"]["data"].as_array().expect("page").clone()
}

#[laravel::test]
async fn a_manager_revokes_only_links_of_their_drives(app: Application) -> laravel::Result<()> {
    let t = team().await?;
    let old = ShareLink::factory().of_folder(&t.root).revoked().create().await?;
    let old_time = revoked_at(&old).await?;
    let missing = 9_000_000_000u64;
    let ids = json!([t.on_file.id, t.on_file.id, t.on_root.id, t.foreign.id, old.id, missing]);
    let json: Value = revoke(&app, &t.manager, ids).await.assert_ok().json();
    let mut skipped = vec![t.foreign.id, old.id, missing];
    skipped.sort_unstable();
    assert_eq!(json["data"]["revoked"], json!([t.on_file.id, t.on_root.id]));
    assert_eq!(json["data"]["skipped"], json!(skipped));
    assert_eq!(json["message"], "Đã thu hồi 2 liên kết, bỏ qua 3.");
    assert!(revoked_at(&t.on_file).await?.is_some());
    assert!(revoked_at(&t.on_root).await?.is_some());
    assert!(revoked_at(&t.foreign).await?.is_none());
    assert_eq!(revoked_at(&old).await?, old_time);
    assert_eq!(revocations_logged().await?, 2);

    // Revoking again changes and logs nothing.
    let json: Value = revoke(&app, &t.manager, json!([t.on_file.id])).await.assert_ok().json();
    assert_eq!(json["data"], json!({ "revoked": [], "skipped": [t.on_file.id] }));
    assert_eq!(revocations_logged().await?, 2);
    Ok(())
}

/// Moving folders straight in the table keeps their roles, so only the tree can decide.
#[laravel::test]
async fn the_tree_decides_after_a_folder_moves(app: Application) -> laravel::Result<()> {
    let t = team().await?;
    let home = support::root_folder().await?;
    let moved_in = Folder::factory().child_of(&home).create().await?;
    let moved_out = Folder::factory().child_of(&t.root).create().await?;
    let link_in = ShareLink::factory().of_folder(&moved_in).create().await?;
    let link_out = ShareLink::factory().of_folder(&moved_out).create().await?;
    for (folder, parent) in [(&moved_in, &t.root), (&moved_out, &home)] {
        db::table("folders")
            .filter(col("id").eq(folder.id))
            .update(values! { folder_id: parent.id })
            .await?;
    }
    let json: Value = revoke(&app, &t.manager, json!([link_in.id, link_out.id]))
        .await
        .assert_ok()
        .json();
    assert_eq!(
        json["data"],
        json!({ "revoked": [link_in.id], "skipped": [link_out.id] })
    );
    Ok(())
}

#[laravel::test]
async fn an_admin_revokes_any_link(app: Application) -> laravel::Result<()> {
    let t = team().await?;
    revoke(&app, &t.admin, json!([t.foreign.id])).await.assert_ok();
    assert!(revoked_at(&t.foreign).await?.is_some());
    Ok(())
}

#[laravel::test]
async fn members_and_managers_without_a_drive_revoke_nothing(app: Application) -> laravel::Result<()> {
    let t = team().await?;
    revoke(&app, &t.editor, json!([t.on_file.id])).await.assert_forbidden();
    let idle = User::factory().manager().create().await?;
    let json: Value = revoke(&app, &idle, json!([t.on_file.id])).await.assert_ok().json();
    assert_eq!(json["data"], json!({ "revoked": [], "skipped": [t.on_file.id] }));
    assert!(revoked_at(&t.on_file).await?.is_none());
    Ok(())
}

#[laravel::test]
async fn bad_id_lists_are_rejected(app: Application) -> laravel::Result<()> {
    let t = team().await?;
    let too_many: Vec<u64> = (1..=101).collect();
    for ids in [
        json!(null),
        json!([]),
        json!(t.on_file.id),
        json!([t.on_file.id, "2"]),
        json!([-1]),
        json!([u64::MAX]),
        json!(too_many),
    ] {
        revoke(&app, &t.manager, ids).await.assert_bad_request();
    }
    assert!(revoked_at(&t.on_file).await?.is_none());
    let most: Vec<u64> = (1..=100).map(|n| 9_000_000_000 + n).collect();
    revoke(&app, &t.manager, json!(most)).await.assert_ok();
    Ok(())
}

#[laravel::test]
async fn the_list_names_items_and_filters_links_without_expiry(app: Application) -> laravel::Result<()> {
    let t = team().await?;
    let rows = listed(&app, &t.manager, "").await;
    let row = |link: &ShareLink| rows.iter().find(|r| r["id"] == json!(link.id)).expect("listed").clone();
    assert_eq!(row(&t.on_file)["item_name"], "report.pdf");
    assert_eq!(row(&t.on_file)["drive_name"], json!(t.mine.name));
    assert_eq!(row(&t.on_root)["item_name"], json!(t.root.name));
    assert_eq!(row(&t.on_root)["drive_name"], json!(t.mine.name));

    assert_eq!(row(&t.on_file)["item_trashed"], false);
    let mut file = File::find_or_fail(t.on_file.shareable_id).await?;
    file.soft_delete().await?;
    let rows = listed(&app, &t.manager, "").await;
    let trashed = rows.iter().find(|r| r["id"] == json!(t.on_file.id)).expect("listed");
    assert_eq!(trashed["item_trashed"], true);

    let ids = |rows: Vec<Value>| rows.iter().map(|r| r["id"].as_u64().expect("id")).collect::<Vec<_>>();
    let open = listed(&app, &t.manager, "&filter[no_expiry]=true").await;
    assert_eq!(ids(open), vec![t.on_file.id]);
    let limited = listed(&app, &t.manager, "&filter[no_expiry]=false").await;
    assert_eq!(ids(limited), vec![t.on_root.id]);

    // A link to an item outside every drive, or to a deleted one, is still listed for an admin.
    let home = support::root_folder().await?;
    let outside = ShareLink::factory().of_folder(&home).create().await?;
    let dangling = ShareLink::factory().create().await?;
    let rows = listed(&app, &t.admin, "").await;
    for link in [&outside, &dangling] {
        let row = rows.iter().find(|r| r["id"] == json!(link.id)).expect("listed");
        assert_eq!(row["drive_name"], Value::Null);
    }
    Ok(())
}
