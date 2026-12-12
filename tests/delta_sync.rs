//! Delta upload API (docs/ke-hoach-delta-sync.md, P4): negotiation, chunk
//! upload, commit, manifest and chunk download, including the hash-probing
//! guard between users.

mod support;

use app::models::{File, Folder, User};
use app::services::file_versions::{FileVersionService, hash_content};
use app::services::permissions;
use laravel::db;
use laravel::storage;
use laravel::testing::prelude::*;
use serde_json::Value;

async fn folder_with_roles() -> laravel::Result<Folder> {
    let folder = support::root_folder().await?;
    folder.init_authored_folder().await?;
    Ok(folder)
}

fn manifest(parts: &[&str]) -> Value {
    let content: String = parts.concat();
    json!({
        "size": content.len(),
        "checksum_sha256": hash_content(content.as_bytes()),
        "chunks": parts
            .iter()
            .map(|part| json!({ "hash": hash_content(part.as_bytes()), "size": part.len() }))
            .collect::<Vec<_>>(),
    })
}

fn with(mut body: Value, extra: Value) -> Value {
    for (key, value) in extra.as_object().expect("object") {
        body[key] = value.clone();
    }
    body
}

async fn negotiate(app: &Application, user: &User, body: Value) -> Value {
    let response = app.post("/api/v1/chunk-negotiations").acting_as(user).json(body).await;
    response.assert_ok();
    response.json()["data"].clone()
}

async fn put_chunk(app: &Application, user: &User, part: &str) -> laravel::testing::TestResponse {
    app.put(format!("/api/v1/chunks?hash={}", hash_content(part.as_bytes())))
        .acting_as(user)
        .header("content-type", "application/octet-stream")
        .body(part.to_string())
        .await
}

async fn commit(app: &Application, user: &User, negotiation: &Value, extra: Value) -> laravel::testing::TestResponse {
    let body = with(json!({ "negotiation_id": negotiation["negotiation_id"] }), extra);
    app.post("/api/v1/file-commits").acting_as(user).json(body).await
}

fn missing(negotiation: &Value) -> Vec<String> {
    negotiation["missing"]
        .as_array()
        .expect("missing")
        .iter()
        .map(|hash| hash.as_str().unwrap().to_string())
        .collect()
}

fn hashes(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| hash_content(part.as_bytes())).collect()
}

/// Uploads `parts` as a new file `name` in `folder` and returns it.
async fn upload_new(app: &Application, user: &User, folder: &Folder, name: &str, parts: &[&str]) -> File {
    let negotiation = negotiate(
        app,
        user,
        with(manifest(parts), json!({ "folder_id": folder.id, "name": name })),
    )
    .await;
    for part in parts {
        put_chunk(app, user, part).await.assert_ok();
    }
    let response = commit(app, user, &negotiation, json!({})).await;
    response.assert_ok();
    let id = response.json()["data"]["file"]["id"].as_u64().expect("file id");
    File::find_alive(id).await.expect("find").expect("file")
}

async fn live_content(file: &File) -> String {
    let disk = storage::default_disk().expect("disk");
    String::from_utf8(disk.get(file.path.as_deref().unwrap()).await.expect("content").to_vec()).expect("utf8")
}

#[laravel::test]
async fn a_second_upload_only_sends_the_changed_chunks(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = support::user_with_role("admin").await?;
    let folder = folder_with_roles().await?;

    let first = negotiate(
        &app,
        &admin,
        with(
            manifest(&["aaa", "bbb", "ccc"]),
            json!({ "folder_id": folder.id, "name": "notes.txt" }),
        ),
    )
    .await;
    assert_eq!(missing(&first), hashes(&["aaa", "bbb", "ccc"]));
    for part in ["aaa", "bbb", "ccc"] {
        put_chunk(&app, &admin, part).await.assert_ok();
    }
    let created = commit(&app, &admin, &first, json!({})).await;
    created.assert_ok();
    assert_eq!(created.json()["data"]["outcome"], json!("created"));
    let file = File::find_alive(created.json()["data"]["file"]["id"].as_u64().unwrap())
        .await?
        .expect("file");
    assert_eq!(live_content(&file).await, "aaabbbccc");

    let second = negotiate(
        &app,
        &admin,
        with(
            manifest(&["aaa", "BBB", "ccc"]),
            json!({ "folder_id": folder.id, "file_id": file.id, "name": "notes.txt", "base_version": file.version }),
        ),
    )
    .await;
    assert_eq!(missing(&second), hashes(&["BBB"]));
    put_chunk(&app, &admin, "BBB").await.assert_ok();
    let updated = commit(&app, &admin, &second, json!({})).await;
    updated.assert_ok();
    assert_eq!(updated.json()["data"]["outcome"], json!("updated"));
    assert_eq!(updated.json()["data"]["file"]["version"], json!(file.version + 1));

    let file = File::find_alive(file.id).await?.expect("file");
    assert_eq!(live_content(&file).await, "aaaBBBccc");
    let old = FileVersionService::find(file.id, 1)
        .await?
        .expect("old content became a version");
    let old_content = FileVersionService::content(file.disk_id, &old).await.expect("content");
    assert_eq!(old_content.as_ref(), b"aaabbbccc");

    let manifest = app
        .post("/api/v1/files/manifest")
        .acting_as(&admin)
        .json(json!({ "id": file.id }))
        .await
        .json();
    let chunk_hashes: Vec<String> = manifest["data"]["manifest"]["chunks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|chunk| chunk["hash"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(chunk_hashes, hashes(&["aaa", "BBB", "ccc"]));
    assert_eq!(
        manifest["data"]["manifest"]["checksum_sha256"],
        json!(hash_content(b"aaaBBBccc"))
    );
    Ok(())
}

#[laravel::test]
async fn another_user_cannot_learn_that_a_chunk_exists(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let alice = support::user_with_role("member").await?;
    let bob = support::user_with_role("member").await?;
    let alices = folder_with_roles().await?;
    let bobs = folder_with_roles().await?;
    permissions::assign_role(alice.id, &format!("Folder.{}.admin", alices.id)).await?;
    permissions::assign_role(bob.id, &format!("Folder.{}.admin", bobs.id)).await?;
    upload_new(&app, &alice, &alices, "secret.txt", &["top-secret"]).await;
    let hash = hash_content(b"top-secret");

    // Bob is told to send the bytes and cannot download them.
    let negotiation = negotiate(
        &app,
        &bob,
        with(
            manifest(&["top-secret"]),
            json!({ "folder_id": bobs.id, "name": "guess.txt" }),
        ),
    )
    .await;
    assert_eq!(missing(&negotiation), vec![hash.clone()]);
    app.post("/api/v1/chunks/show")
        .acting_as(&bob)
        .json(json!({ "hash": hash }))
        .await
        .assert_not_found();
    app.post("/api/v1/chunks/show")
        .acting_as(&alice)
        .json(json!({ "hash": hash }))
        .await
        .assert_ok();

    // Proving ownership by sending the bytes works, without storing them twice.
    put_chunk(&app, &bob, "top-secret").await.assert_ok();
    commit(&app, &bob, &negotiation, json!({})).await.assert_ok();
    app.assert_database_count("blobs", 1).await;
    let shown = app
        .post("/api/v1/chunks/show")
        .acting_as(&bob)
        .json(json!({ "hash": hash }))
        .await;
    shown.assert_ok();
    assert_eq!(shown.text(), "top-secret");
    Ok(())
}

#[laravel::test]
async fn committing_before_every_chunk_arrived_lists_the_missing_ones(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = support::user_with_role("admin").await?;
    let folder = folder_with_roles().await?;
    let negotiation = negotiate(
        &app,
        &admin,
        with(
            manifest(&["one", "two"]),
            json!({ "folder_id": folder.id, "name": "half.txt" }),
        ),
    )
    .await;
    put_chunk(&app, &admin, "one").await.assert_ok();

    let response = commit(&app, &admin, &negotiation, json!({})).await;

    response.assert_status(400);
    assert_eq!(response.json()["data"]["missing"], json!(hashes(&["two"])));
    app.assert_database_count("files", 0).await;
    Ok(())
}

#[laravel::test]
async fn chunks_are_checked_against_their_hash_and_a_negotiation(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = support::user_with_role("admin").await?;
    let folder = folder_with_roles().await?;
    negotiate(
        &app,
        &admin,
        with(
            manifest(&["expected"]),
            json!({ "folder_id": folder.id, "name": "a.txt" }),
        ),
    )
    .await;

    app.put(format!("/api/v1/chunks?hash={}", hash_content(b"expected")))
        .acting_as(&admin)
        .header("content-type", "application/octet-stream")
        .body("something else")
        .await
        .assert_status(400);
    put_chunk(&app, &admin, "not negotiated").await.assert_not_found();
    app.assert_database_count("blobs", 0).await;
    Ok(())
}

#[laravel::test]
async fn a_negotiation_must_add_up(app: Application) -> laravel::Result<()> {
    let admin = support::user_with_role("admin").await?;
    let folder = folder_with_roles().await?;
    let mut body = with(manifest(&["abc"]), json!({ "folder_id": folder.id, "name": "a.txt" }));
    body["size"] = json!(4);

    app.post("/api/v1/chunk-negotiations")
        .acting_as(&admin)
        .json(body)
        .await
        .assert_status(400);
    Ok(())
}

#[laravel::test]
async fn a_stale_base_version_is_rejected_or_saved_as_a_conflict_copy(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = support::user_with_role("admin").await?;
    let folder = folder_with_roles().await?;
    let file = upload_new(&app, &admin, &folder, "report.txt", &["v1"]).await;
    let stale = file.version;
    // Someone else changes the file first.
    app.post("/api/v1/file/update")
        .acting_as(&admin)
        .json(json!({ "id": file.id, "name": "report.txt" }))
        .await
        .assert_ok();

    let body = with(
        manifest(&["mine"]),
        json!({ "folder_id": folder.id, "file_id": file.id, "name": "report.txt", "base_version": stale }),
    );
    let rejected = negotiate(&app, &admin, body.clone()).await;
    put_chunk(&app, &admin, "mine").await.assert_ok();
    let response = commit(&app, &admin, &rejected, json!({})).await;
    response.assert_status(409);
    assert_eq!(response.json()["data"]["current_version"], json!(stale + 1));

    // The conflict copy has a Vietnamese name; a WIN1252 dev database cannot store it.
    let encoding = db::query!("SHOW server_encoding").scalar::<String>().await?;
    if encoding.as_deref() != Some("UTF8") {
        eprintln!("skipping the conflict copy check: server_encoding is {encoding:?}, not UTF8");
        return Ok(());
    }
    let copied = negotiate(&app, &admin, body).await;
    let response = commit(&app, &admin, &copied, json!({ "on_conflict": "copy" })).await;
    response.assert_ok();
    assert_eq!(response.json()["data"]["outcome"], json!("conflict_copy"));
    let name = response.json()["data"]["file"]["name"].as_str().unwrap().to_string();
    assert!(name.starts_with("report (bản xung đột "), "{name}");
    assert!(name.ends_with(").txt"), "{name}");
    let original = File::find_alive(file.id).await?.expect("original");
    assert_eq!(live_content(&original).await, "v1");
    Ok(())
}

#[laravel::test]
async fn manifests_are_built_for_files_uploaded_the_old_way(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = support::user_with_role("admin").await?;
    let folder = folder_with_roles().await?;
    let path = format!("files/{}.txt", uuid::Uuid::new_v4());
    let file = File::factory()
        .for_(File::folder, &folder)
        .for_(File::user, &admin)
        .image()
        .with_path(path)
        .create()
        .await?;
    support::put_content(&file, b"classic upload").await?;

    let response = app
        .post("/api/v1/files/manifest")
        .acting_as(&admin)
        .json(json!({ "id": file.id }))
        .await;

    response.assert_ok();
    let manifest = &response.json()["data"]["manifest"];
    assert_eq!(
        manifest["chunks"],
        json!([{ "hash": hash_content(b"classic upload"), "size": 14 }])
    );
    assert_eq!(manifest["checksum_sha256"], json!(hash_content(b"classic upload")));
    // Replacing the content the old way drops the stale manifest.
    support::file_version(&file, b"replaced").await?;
    let again = app
        .post("/api/v1/files/manifest")
        .acting_as(&admin)
        .json(json!({ "id": file.id }))
        .await
        .json();
    assert_eq!(
        again["data"]["manifest"]["chunks"][0]["hash"],
        json!(hash_content(b"replaced"))
    );
    Ok(())
}

#[test]
fn conflict_copies_keep_the_extension() {
    use app::services::sync_commits::conflict_name;
    let at: laravel::time::Timestamp = "2026-12-12T10:30:00Z".parse().expect("timestamp");
    assert_eq!(
        conflict_name("report.txt", at),
        "report (bản xung đột 2026-12-12 10-30-00).txt"
    );
    assert_eq!(conflict_name("README", at), "README (bản xung đột 2026-12-12 10-30-00)");
    assert_eq!(conflict_name(".env", at), ".env (bản xung đột 2026-12-12 10-30-00)");
}

#[laravel::test]
async fn uploading_a_taken_name_replaces_that_file(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = support::user_with_role("admin").await?;
    let folder = folder_with_roles().await?;
    let file = upload_new(&app, &admin, &folder, "plan.txt", &["draft"]).await;

    // No file_id and no checksum, as the web client sends it.
    let negotiation = negotiate(
        &app,
        &admin,
        json!({
            "folder_id": folder.id,
            "name": "plan.txt",
            "size": 5,
            "chunks": [{ "hash": hash_content(b"final"), "size": 5 }],
        }),
    )
    .await;
    put_chunk(&app, &admin, "final").await.assert_ok();
    let response = commit(&app, &admin, &negotiation, json!({})).await;

    response.assert_ok();
    assert_eq!(response.json()["data"]["outcome"], json!("updated"));
    assert_eq!(response.json()["data"]["file"]["id"], json!(file.id));
    let file = File::find_alive(file.id).await?.expect("file");
    assert_eq!(live_content(&file).await, "final");
    Ok(())
}

#[laravel::test]
async fn replacing_by_name_needs_update_permission(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = support::user_with_role("admin").await?;
    let creator = support::user_with_role("member").await?;
    let folder = folder_with_roles().await?;
    // A role that may create in the folder but not update.
    let role = permissions::ensure_role(&format!("creator-only-{}", folder.id)).await?;
    let create = permissions::ensure_permission(&format!("Folder.{}.create", folder.id)).await?;
    permissions::give_permission_to_role(role, create).await?;
    permissions::assign_role(creator.id, &format!("creator-only-{}", folder.id)).await?;
    upload_new(&app, &admin, &folder, "locked.txt", &["original"]).await;

    app.post("/api/v1/chunk-negotiations")
        .acting_as(&creator)
        .json(with(
            manifest(&["mine"]),
            json!({ "folder_id": folder.id, "name": "locked.txt" }),
        ))
        .await
        .assert_forbidden();
    app.post("/api/v1/chunk-negotiations")
        .acting_as(&creator)
        .json(with(
            manifest(&["mine"]),
            json!({ "folder_id": folder.id, "name": "fresh.txt" }),
        ))
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test]
async fn only_replacing_an_existing_file_is_capped_at_64_mib(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = support::user_with_role("admin").await?;
    let folder = folder_with_roles().await?;
    upload_new(&app, &admin, &folder, "big.bin", &["small"]).await;
    let chunk = json!({ "hash": hash_content(b"x"), "size": 8 * 1024 * 1024 });
    let chunks: Vec<Value> = (0..9).map(|_| chunk.clone()).collect();
    let body =
        |name: &str| json!({ "folder_id": folder.id, "name": name, "size": 9 * 8 * 1024 * 1024, "chunks": chunks });

    app.post("/api/v1/chunk-negotiations")
        .acting_as(&admin)
        .json(body("big.bin"))
        .await
        .assert_status(413);
    app.post("/api/v1/chunk-negotiations")
        .acting_as(&admin)
        .json(body("new.bin"))
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test]
async fn a_relative_path_creates_the_missing_folders(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = support::user_with_role("admin").await?;
    let folder = folder_with_roles().await?;

    let negotiation = negotiate(
        &app,
        &admin,
        with(
            manifest(&["photo"]),
            json!({ "folder_id": folder.id, "relative_path": "trip/day 1/a.jpg" }),
        ),
    )
    .await;
    put_chunk(&app, &admin, "photo").await.assert_ok();
    let response = commit(&app, &admin, &negotiation, json!({})).await;

    response.assert_ok();
    let id = response.json()["data"]["file"]["id"].as_u64().expect("file id");
    let file = File::find_alive(id).await?.expect("file");
    assert_eq!(file.name.as_deref(), Some("a.jpg"));
    let leaf = Folder::find_alive(file.folder_id).await?.expect("leaf");
    assert_eq!(leaf.name, "day 1");
    let trip = Folder::find_alive(leaf.folder_id.expect("parent"))
        .await?
        .expect("trip");
    assert_eq!((trip.name.as_str(), trip.folder_id), ("trip", Some(folder.id)));
    assert_eq!(live_content(&file).await, "photo");
    Ok(())
}

#[laravel::test]
async fn a_bad_manifest_or_path_creates_no_folder(app: Application) -> laravel::Result<()> {
    let admin = support::user_with_role("admin").await?;
    let folder = folder_with_roles().await?;
    let mut body = with(
        manifest(&["abc"]),
        json!({ "folder_id": folder.id, "relative_path": "made/a.txt" }),
    );
    body["size"] = json!(4);

    app.post("/api/v1/chunk-negotiations")
        .acting_as(&admin)
        .json(body)
        .await
        .assert_status(400);
    app.post("/api/v1/chunk-negotiations")
        .acting_as(&admin)
        .json(with(
            manifest(&["abc"]),
            json!({ "folder_id": folder.id, "relative_path": "../a.txt" }),
        ))
        .await
        .assert_status(422);
    let made = Folder::query()
        .filter(Folder::name.eq("made") & Folder::folder_id.eq(folder.id))
        .count()
        .await?;
    assert_eq!(made, 0);
    Ok(())
}

#[laravel::test]
async fn an_empty_file_uploads_without_chunks(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = support::user_with_role("admin").await?;
    let folder = folder_with_roles().await?;

    let file = upload_new(&app, &admin, &folder, "empty.txt", &[]).await;

    assert_eq!(file.size, "0");
    assert_eq!(live_content(&file).await, "");
    assert_eq!(file.checksum_sha256, Some(hash_content(b"")));
    Ok(())
}

#[laravel::test]
async fn a_new_file_with_a_wrong_checksum_leaves_nothing_behind(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let admin = support::user_with_role("admin").await?;
    let folder = folder_with_roles().await?;
    let mut body = with(
        manifest(&["one", "two"]),
        json!({ "folder_id": folder.id, "name": "x.txt" }),
    );
    body["checksum_sha256"] = json!(hash_content(b"something else"));
    let negotiation = negotiate(&app, &admin, body).await;
    put_chunk(&app, &admin, "one").await.assert_ok();
    put_chunk(&app, &admin, "two").await.assert_ok();

    commit(&app, &admin, &negotiation, json!({})).await.assert_status(400);

    let count = File::query()
        .filter(File::name.eq("x.txt") & File::folder_id.eq(folder.id))
        .count()
        .await?;
    assert_eq!(count, 0);
    let mut stray = disk.all_files("files");
    use laravel::stream::TryStreamExt;
    assert!(stray.try_next().await?.is_none(), "assembled object was not removed");
    Ok(())
}
