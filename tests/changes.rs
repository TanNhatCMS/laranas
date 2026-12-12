//! Optimistic lock on `files.version` and the `changes` log
//! (docs/ke-hoach-delta-sync.md, P3).

mod support;

use app::models::{File, Folder, User};
use app::services::permissions;
use laravel::db;
use laravel::storage;
use laravel::testing::prelude::*;

async fn folder_with_roles() -> laravel::Result<Folder> {
    let folder = support::root_folder().await?;
    folder.init_authored_folder().await?;
    Ok(folder)
}

async fn file_in(folder: &Folder, owner: &User) -> laravel::Result<File> {
    let path = format!("files/{}.png", uuid::Uuid::new_v4());
    let file = File::factory()
        .for_(File::folder, folder)
        .for_(File::user, owner)
        .image()
        .with_path(path)
        .create()
        .await?;
    support::put_content(&file, b"png bytes").await?;
    Ok(file)
}

async fn actions_for(file: &File) -> Vec<String> {
    let id = file.id;
    db::query!("SELECT action FROM changes WHERE item_type = 'file' AND item_id = {id} ORDER BY id")
        .select()
        .await
        .expect("changes")
        .iter()
        .map(|row| row.try_get::<String>("action").expect("action"))
        .collect()
}

async fn rename(app: &Application, user: &User, file: &File, name: &str, base: i64) -> laravel::testing::TestResponse {
    app.post("/api/v1/file/update")
        .acting_as(user)
        .json(json!({ "id": file.id, "name": name, "base_version": base }))
        .await
}

#[laravel::test]
async fn the_second_update_from_the_same_base_version_gets_409(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = support::user_with_role("admin").await?;
    let folder = folder_with_roles().await?;
    let file = file_in(&folder, &admin).await?;
    assert_eq!(file.version, 1);

    let first = rename(&app, &admin, &file, "first.png", 1).await;
    first.assert_ok();
    assert_eq!(first.json()["data"]["file"]["version"], json!(2));

    let second = rename(&app, &admin, &file, "second.png", 1).await;
    second.assert_status(409);
    assert_eq!(second.json()["success"], json!(false));
    assert_eq!(second.json()["data"]["current_version"], json!(2));

    let stored = File::find_alive(file.id).await?.expect("file");
    assert_eq!(stored.name.as_deref(), Some("first.png"));
    assert_eq!(stored.version, 2);
    Ok(())
}

#[laravel::test]
async fn a_stale_base_version_does_not_trash_the_file(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = support::user_with_role("admin").await?;
    let folder = folder_with_roles().await?;
    let file = file_in(&folder, &admin).await?;
    rename(&app, &admin, &file, "renamed.png", 1).await.assert_ok();

    app.post("/api/v1/file/delete")
        .acting_as(&admin)
        .json(json!({ "id": file.id, "base_version": 1 }))
        .await
        .assert_status(409);

    assert!(File::find_alive(file.id).await?.is_some());
    Ok(())
}

#[laravel::test]
async fn updates_without_a_base_version_still_bump_the_version(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = support::user_with_role("admin").await?;
    let folder = folder_with_roles().await?;
    let file = file_in(&folder, &admin).await?;

    let response = app
        .post("/api/v1/file/update")
        .acting_as(&admin)
        .json(json!({ "id": file.id, "name": "plain.png" }))
        .await;

    response.assert_ok();
    assert_eq!(response.json()["data"]["file"]["version"], json!(2));
    Ok(())
}

#[laravel::test]
async fn each_file_action_writes_exactly_one_change(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = support::user_with_role("admin").await?;
    let folder = folder_with_roles().await?;
    let other = support::root_folder().await?;
    other.init_authored_folder().await?;
    let file = file_in(&folder, &admin).await?;
    let id = json!({ "id": file.id });

    rename(&app, &admin, &file, "renamed.png", 1).await.assert_ok();
    app.post("/api/v1/file/update")
        .acting_as(&admin)
        .json(json!({ "id": file.id, "name": "renamed.png", "folder_id": other.id }))
        .await
        .assert_ok();
    app.post("/api/v1/file/delete")
        .acting_as(&admin)
        .json(id.clone())
        .await
        .assert_ok();
    app.post("/api/v1/file/restore")
        .acting_as(&admin)
        .json(id.clone())
        .await
        .assert_ok();
    app.post("/api/v1/file/delete-permanently")
        .acting_as(&admin)
        .json(id)
        .await
        .assert_ok();

    assert_eq!(
        actions_for(&file).await,
        vec!["renamed", "moved", "trashed", "restored", "deleted"]
    );
    let file_id = file.id;
    let moved =
        db::query!("SELECT folder_id, previous_folder_id FROM changes WHERE item_id = {file_id} AND action = 'moved'")
            .select_one()
            .await?
            .expect("moved row");
    assert_eq!(moved.try_get::<u64>("folder_id")?, other.id);
    assert_eq!(moved.try_get::<Option<u64>>("previous_folder_id")?, Some(folder.id));
    Ok(())
}

#[laravel::test]
async fn folder_actions_write_changes(app: Application) -> laravel::Result<()> {
    let admin = support::user_with_role("admin").await?;
    let parent = folder_with_roles().await?;

    let created = app
        .post("/api/v1/folders/create")
        .acting_as(&admin)
        .json(json!({ "name": "Reports", "id": parent.id }))
        .await;
    created.assert_ok();
    let folder_id = created.json()["data"]["folder"]["id"].as_u64().expect("folder id");
    app.post("/api/v1/folders/update")
        .acting_as(&admin)
        .json(json!({ "id": folder_id, "name": "Reports 2026" }))
        .await
        .assert_ok();
    app.post("/api/v1/folders/delete")
        .acting_as(&admin)
        .json(json!({ "id": folder_id }))
        .await
        .assert_ok();

    let actions: Vec<String> =
        db::query!("SELECT action FROM changes WHERE item_type = 'folder' AND item_id = {folder_id} ORDER BY id")
            .select()
            .await?
            .iter()
            .map(|row| row.try_get::<String>("action").expect("action"))
            .collect();
    assert_eq!(actions, vec!["created", "renamed", "trashed"]);
    Ok(())
}

#[laravel::test]
async fn users_only_see_changes_in_folders_they_can_read(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = support::user_with_role("admin").await?;
    let member = support::user_with_role("member").await?;
    let readable = folder_with_roles().await?;
    let hidden = folder_with_roles().await?;
    permissions::assign_role(member.id, &format!("Folder.{}.viewer", readable.id)).await?;
    let start = app
        .post("/api/v1/changes/cursor")
        .acting_as(&member)
        .json(json!({}))
        .await
        .json()["data"]["cursor"]
        .as_u64()
        .expect("cursor");

    let seen = file_in(&readable, &admin).await?;
    let unseen = file_in(&hidden, &admin).await?;
    rename(&app, &admin, &seen, "seen.png", 1).await.assert_ok();
    rename(&app, &admin, &unseen, "unseen.png", 1).await.assert_ok();
    // Moving out of the readable folder is still visible to its readers.
    let leaving = file_in(&readable, &admin).await?;
    app.post("/api/v1/file/update")
        .acting_as(&admin)
        .json(json!({ "id": leaving.id, "name": "leaving.png", "folder_id": hidden.id }))
        .await
        .assert_ok();

    let response = app
        .post("/api/v1/changes")
        .acting_as(&member)
        .json(json!({ "cursor": start }))
        .await;
    response.assert_ok();
    let body = response.json();
    let items: Vec<(u64, String)> = body["data"]["changes"]
        .as_array()
        .expect("changes")
        .iter()
        .map(|c| {
            (
                c["item_id"].as_u64().unwrap(),
                c["action"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        items,
        vec![(seen.id, "renamed".to_string()), (leaving.id, "moved".to_string())]
    );

    let admin_view = app
        .post("/api/v1/changes")
        .acting_as(&admin)
        .json(json!({ "cursor": start }))
        .await
        .json();
    assert_eq!(admin_view["data"]["changes"].as_array().expect("changes").len(), 3);
    Ok(())
}

#[laravel::test]
async fn changes_are_paged_by_cursor(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = support::user_with_role("admin").await?;
    let folder = folder_with_roles().await?;
    let file = file_in(&folder, &admin).await?;
    let start = app
        .post("/api/v1/changes/cursor")
        .acting_as(&admin)
        .json(json!({}))
        .await
        .json()["data"]["cursor"]
        .as_u64()
        .expect("cursor");
    rename(&app, &admin, &file, "one.png", 1).await.assert_ok();
    rename(&app, &admin, &file, "two.png", 2).await.assert_ok();

    let first = app
        .post("/api/v1/changes")
        .acting_as(&admin)
        .json(json!({ "cursor": start, "limit": 1 }))
        .await
        .json();
    assert_eq!(first["data"]["changes"][0]["version"], json!(2));
    assert_eq!(first["data"]["has_more"], json!(true));
    let next = first["data"]["next_cursor"].as_u64().expect("next cursor");

    let second = app
        .post("/api/v1/changes")
        .acting_as(&admin)
        .json(json!({ "cursor": next, "limit": 1 }))
        .await
        .json();
    assert_eq!(second["data"]["changes"][0]["version"], json!(3));

    let rest = app
        .post("/api/v1/changes")
        .acting_as(&admin)
        .json(json!({ "cursor": second["data"]["next_cursor"] }))
        .await
        .json();
    assert_eq!(rest["data"]["changes"], json!([]));
    assert_eq!(rest["data"]["has_more"], json!(false));
    assert_eq!(rest["data"]["next_cursor"], second["data"]["next_cursor"]);
    Ok(())
}

#[laravel::test]
async fn folder_changes_name_the_parent_folder(app: Application) -> laravel::Result<()> {
    let admin = support::user_with_role("admin").await?;
    let parent = folder_with_roles().await?;
    let other = folder_with_roles().await?;

    let created = app
        .post("/api/v1/folders/create")
        .acting_as(&admin)
        .json(json!({ "name": "Child", "id": parent.id }))
        .await;
    created.assert_ok();
    let child = created.json()["data"]["folder"]["id"].as_u64().expect("folder id");
    app.post("/api/v1/folders/update")
        .acting_as(&admin)
        .json(json!({ "id": child, "name": "Child", "folder_id": other.id }))
        .await
        .assert_ok();

    let rows: Vec<(String, Option<u64>, Option<u64>)> = db::query!(
        "SELECT action, parent_folder_id, previous_folder_id FROM changes WHERE item_type = 'folder' AND item_id = {child} ORDER BY id"
    )
    .select()
    .await?
    .iter()
    .map(|row| {
        (
            row.try_get::<String>("action").unwrap(),
            row.try_get::<Option<u64>>("parent_folder_id").unwrap(),
            row.try_get::<Option<u64>>("previous_folder_id").unwrap(),
        )
    })
    .collect();
    assert_eq!(
        rows,
        vec![
            ("created".to_string(), Some(parent.id), None),
            ("moved".to_string(), Some(other.id), Some(parent.id)),
        ]
    );
    Ok(())
}

#[laravel::test]
async fn a_long_poll_waits_for_a_change_and_returns_at_once_when_there_is_one(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = support::user_with_role("admin").await?;
    let folder = folder_with_roles().await?;
    let file = file_in(&folder, &admin).await?;
    let cursor = app
        .post("/api/v1/changes/cursor")
        .acting_as(&admin)
        .json(json!({}))
        .await
        .json()["data"]["cursor"]
        .as_u64()
        .expect("cursor");

    let started = std::time::Instant::now();
    let empty = app
        .post("/api/v1/changes")
        .acting_as(&admin)
        .json(json!({ "cursor": cursor, "wait": 1 }))
        .await
        .json();
    assert_eq!(empty["data"]["changes"], json!([]));
    assert!(
        started.elapsed() >= std::time::Duration::from_millis(900),
        "the request waited"
    );

    rename(&app, &admin, &file, "waited.png", 1).await.assert_ok();
    let started = std::time::Instant::now();
    let found = app
        .post("/api/v1/changes")
        .acting_as(&admin)
        .json(json!({ "cursor": cursor, "wait": 25 }))
        .await
        .json();
    assert_eq!(found["data"]["changes"][0]["action"], json!("renamed"));
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "a change returns at once"
    );
    Ok(())
}
