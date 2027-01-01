//! Thumbnails stored in the media collection `thumbnail` of `File`.
//!
//! Every scenario runs on its own temporary SQLite database with a faked
//! `local` disk and the sync queue from `app::testing`, so the medialibrary
//! cleanup job (`medialibrary.cleanup`) runs right after each delete commits.
mod regression_support;

use app::models::{File, THUMBNAIL_COLLECTION, User};
use app::services::access_grants;
use app::services::thumbnails::{ThumbnailService, thumbnail_path};
use laravel::db;
use laravel::http::client::Attachment;
use laravel::storage::{self, Bytes};
use laravel::testing::prelude::*;
use regression_support::*;
use serde_json::json;
use spatie_medialibrary::{Media, MediaLibrary};

async fn thumbnails(file_id: u64) -> Vec<Media> {
    let library = laravel::resolve::<MediaLibrary>().await.expect("media library");
    let owner = File::media_owner_for(file_id).expect("owner");
    library
        .get_media(&owner, THUMBNAIL_COLLECTION)
        .await
        .expect("thumbnail media")
}

async fn media_rows() -> i64 {
    db::query!("SELECT COUNT(*) FROM media")
        .scalar::<i64>()
        .await
        .expect("count media")
        .unwrap_or(0)
}

async fn upload_image(app: &Application, actor: &User, folder_id: u64, name: &str, size: u32) -> u64 {
    let res = app
        .post("/api/v1/file/upload")
        .acting_as(actor)
        .attach("files[]", Attachment::fake_image(name, size, size))
        .form([
            ("folder_id", folder_id.to_string()),
            ("type", "image".to_string()),
            ("path", "_".to_string()),
        ])
        .await;
    res.assert_ok();
    res.json()["data"]["files"][0]["id"].as_u64().expect("file id")
}

/// Uploads an image and returns its id plus the stored thumbnail object path.
async fn image_with_thumbnail(app: &Application, actor: &User, folder_id: u64, name: &str) -> (u64, String) {
    let id = upload_image(app, actor, folder_id, name, 4).await;
    let media = thumbnails(id).await;
    assert_eq!(media.len(), 1, "upload stores one thumbnail");
    (id, media[0].original_path.clone())
}

async fn assert_thumbnail_gone(file_id: u64, object: &str) {
    assert!(
        thumbnails(file_id).await.is_empty(),
        "media row of file {file_id} remains"
    );
    assert!(
        !storage::exists(object).await.unwrap(),
        "thumbnail object {object} remains"
    );
}

#[test]
fn uploading_an_image_stores_one_thumbnail_and_serves_it_as_png() {
    run("media-upload", async |app| {
        let admin = make_admin("admin").await;
        let root = make_root("Home").await;
        let id = upload_image(&app, &admin, root, "big.png", 800).await;

        let media = thumbnails(id).await;
        assert_eq!(media.len(), 1);
        assert_eq!(media_rows().await, 1);
        assert_eq!(media[0].mime_type, "image/png");
        assert!(storage::exists(&media[0].original_path).await.unwrap());
        assert!(
            !storage::exists(&thumbnail_path(id)).await.unwrap(),
            "no legacy object is written"
        );

        let res = app
            .post("/api/v1/file/thumbnail")
            .acting_as(&admin)
            .json(json!({ "id": id }))
            .await;
        res.assert_ok();
        res.assert_header("content-type", "image/png");
        res.assert_header("cache-control", "private, max-age=300");

        let file = File::find_alive(id).await.unwrap().expect("file");
        let image = ThumbnailService::load_or_placeholder(&file).await;
        assert!(!image.placeholder);
        let png = image::load_from_memory(&image.bytes).expect("png");
        assert_eq!((png.width(), png.height()), (320, 320));
    });
}

#[test]
fn replacing_an_image_keeps_a_single_thumbnail() {
    run("media-replace", async |app| {
        let admin = make_admin("admin").await;
        let root = make_root("Home").await;
        let (id, first) = image_with_thumbnail(&app, &admin, root, "same.png").await;

        let replaced = upload_image(&app, &admin, root, "same.png", 6).await;
        assert_eq!(replaced, id, "same name replaces the file");

        let media = thumbnails(id).await;
        assert_eq!(media.len(), 1);
        assert_eq!(media_rows().await, 1);
        assert_ne!(media[0].original_path, first);
        assert!(
            !storage::exists(&first).await.unwrap(),
            "previous thumbnail object is cleaned up"
        );
    });
}

#[test]
fn a_stale_legacy_thumbnail_is_ignored_and_a_new_one_is_generated() {
    run("media-legacy", async |app| {
        let admin = make_admin("admin").await;
        let root = make_root("Home").await;
        let id = upload_image(&app, &admin, root, "old.png", 4).await;
        let library = laravel::resolve::<MediaLibrary>().await.unwrap();
        library
            .delete_owner(&File::media_owner_for(id).unwrap(), false)
            .await
            .unwrap();
        // Keyed only by id: after a database reset it may belong to another file.
        let legacy = png_bytes(7);
        storage::put(&thumbnail_path(id), Bytes::from(legacy.clone()))
            .await
            .unwrap();

        let res = app
            .post("/api/v1/file/thumbnail")
            .acting_as(&admin)
            .json(json!({ "id": id }))
            .await;
        res.assert_ok();
        res.assert_header("content-type", "image/svg+xml");

        // The sync queue ran the job queued by that request.
        assert_eq!(thumbnails(id).await.len(), 1, "missing thumbnail is regenerated");
        let file = File::find_alive(id).await.unwrap().expect("file");
        let image = ThumbnailService::load_or_placeholder(&file).await;
        assert!(!image.placeholder);
        assert_ne!(image.bytes, legacy);
    });
}

#[test]
fn a_file_without_thumbnail_gets_the_svg_placeholder() {
    run("media-placeholder", async |app| {
        let admin = make_admin("admin").await;
        let root = make_root("Home").await;
        let id = upload_image(&app, &admin, root, "gone.png", 4).await;
        let library = laravel::resolve::<MediaLibrary>().await.unwrap();
        library
            .delete_owner(&File::media_owner_for(id).unwrap(), false)
            .await
            .unwrap();

        let res = app
            .post("/api/v1/file/thumbnail")
            .acting_as(&admin)
            .json(json!({ "id": id }))
            .await;
        res.assert_ok();
        res.assert_header("content-type", "image/svg+xml");
        res.assert_header("cache-control", "private, no-cache");
        assert!(res.text().contains(">IMG<"));
    });
}

#[test]
fn soft_delete_keeps_the_thumbnail_and_permanent_delete_removes_it() {
    run("media-file-delete", async |app| {
        let admin = make_admin("admin").await;
        let root = make_root("Home").await;
        let (id, object) = image_with_thumbnail(&app, &admin, root, "a.png").await;

        let (status, _) = post(&app, "/api/v1/file/delete", &admin, json!({ "id": id })).await;
        assert_eq!(status, 200);
        assert_eq!(thumbnails(id).await.len(), 1, "trash keeps the thumbnail");
        assert!(storage::exists(&object).await.unwrap());

        // Deleting a trashed file again deletes it permanently.
        let (status, _) = post(&app, "/api/v1/file/delete", &admin, json!({ "id": id })).await;
        assert_eq!(status, 200);
        assert_thumbnail_gone(id, &object).await;
    });
}

#[test]
fn delete_permanently_removes_the_thumbnail() {
    run("media-file-purge", async |app| {
        let admin = make_admin("admin").await;
        let root = make_root("Home").await;
        let (id, object) = image_with_thumbnail(&app, &admin, root, "b.png").await;

        let (status, _) = post(&app, "/api/v1/file/delete-permanently", &admin, json!({ "id": id })).await;
        assert_eq!(status, 200);
        assert_thumbnail_gone(id, &object).await;
        assert_eq!(media_rows().await, 0);
    });
}

#[test]
fn deleting_a_folder_permanently_removes_thumbnails_of_its_files() {
    run("media-folder", async |app| {
        let admin = make_admin("admin").await;
        let root = make_root("Home").await;
        let doomed = make_root("Doomed").await;
        let (kept, kept_object) = image_with_thumbnail(&app, &admin, root, "keep.png").await;
        let (first, first_object) = image_with_thumbnail(&app, &admin, doomed, "c.png").await;
        let (second, second_object) = image_with_thumbnail(&app, &admin, doomed, "d.png").await;

        let (status, _) = post(&app, "/api/v1/folders/delete", &admin, json!({ "id": doomed })).await;
        assert_eq!(status, 200);
        assert_eq!(thumbnails(first).await.len(), 1, "trashed folder keeps thumbnails");

        let (status, _) = post(
            &app,
            "/api/v1/folders/delete-permanently",
            &admin,
            json!({ "id": doomed }),
        )
        .await;
        assert_eq!(status, 200);
        assert_thumbnail_gone(first, &first_object).await;
        assert_thumbnail_gone(second, &second_object).await;
        assert_eq!(thumbnails(kept).await.len(), 1);
        assert!(storage::exists(&kept_object).await.unwrap());
    });
}

#[test]
fn deleting_a_user_removes_thumbnails_of_their_files() {
    run("media-user", async |app| {
        let admin = make_admin("admin").await;
        let root = make_root("Home").await;
        let uploader = make_user("uploader").await;
        access_grants::add(
            access_grants::Object::Folder(root),
            uploader.id,
            access_grants::Relation::Admin,
        )
        .await
        .unwrap();
        let (id, object) = image_with_thumbnail(&app, &uploader, root, "e.png").await;

        let (status, body) = post(&app, "/api/v1/admin/delete-user", &admin, json!({ "id": uploader.id })).await;
        assert_eq!(status, 200, "{body}");
        assert!(
            File::find_with_trashed(id).await.unwrap().is_none(),
            "files cascade with the user"
        );
        assert_thumbnail_gone(id, &object).await;
    });
}
