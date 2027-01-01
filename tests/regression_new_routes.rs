//! Task 15.1 integration tests (Requirements 15.1, 15.2, 15.4): one test per
//! route and per job added by the drive-parity work.
//!
//! Runs on an in-process SQLite database (Postgres is unavailable), see
//! `tests/regression_support/mod.rs`.

mod regression_support;

use app::jobs::{ContentIndexJob, ThumbnailJob, TrashPurgeJob, UploadSessionExpiryJob};
use app::models::{File, THUMBNAIL_COLLECTION};
use app::services::access_grants;
use app::services::activity_log::ACTION_CREATED;
use app::services::thumbnails::thumbnail_path;
use laravel::db::{self, col, values};
use laravel::http::client::Attachment;
use laravel::storage::{self, Bytes};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use regression_support::*;
use serde_json::{Value, json};

async fn setup(app: &Application) -> (app::models::User, u64) {
    let _ = app;
    let admin = make_admin("admin").await;
    let root = make_root("Home").await;
    (admin, root)
}

// ------------------------------------------------------------ share links

#[test]
fn share_link_routes_create_list_access_content_thumbnail_revoke() {
    run("share-links", async |app| {
        let (admin, root) = setup(&app).await;
        let file_id = upload_png(&app, &admin, root, "pic.png", 3).await;

        // create: token is returned once; list never exposes it.
        let (status, created) = post(
            &app,
            "/api/v1/share-links/create",
            &admin,
            json!({ "shareable_type": "file", "shareable_id": file_id, "role": "viewer" }),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        assert_eq!(created["success"], json!(true));
        let token = created["data"]["token"].as_str().expect("token").to_string();
        let link_id = created["data"]["id"].as_u64().unwrap();
        assert!(created["data"].get("token_hash").is_none());

        let (status, listed) = post(
            &app,
            "/api/v1/share-links/list",
            &admin,
            json!({ "shareable_type": "file", "shareable_id": file_id }),
        )
        .await;
        assert_eq!(status, 200);
        assert_keys(&listed["data"], &["share_links"]);
        assert_eq!(listed["data"]["share_links"].as_array().map(Vec::len), Some(1));
        assert!(!listed.to_string().contains(&token));

        // Public access (no auth, no CSRF).
        let res = app.post("/api/v1/share/access").json(json!({ "token": token })).await;
        assert_eq!(res.status().as_u16(), 200, "{}", res.text());
        let body = res.json();
        assert_eq!(body["data"]["type"], json!("file"));
        assert_keys(
            &body["data"]["link"],
            &["role", "expires_at", "block_download", "can_download"],
        );
        assert_eq!(body["data"]["file"]["id"].as_u64(), Some(file_id));

        let res = app
            .post("/api/v1/share/content")
            .json(json!({ "token": token, "mode": "download" }))
            .await;
        assert_eq!(res.status().as_u16(), 200);
        assert!(
            res.header("content-disposition")
                .unwrap_or("")
                .starts_with("attachment")
        );
        let res = app.post("/api/v1/share/content").json(json!({ "token": token })).await;
        assert_eq!(res.status().as_u16(), 200);
        assert!(res.header("content-disposition").unwrap_or("").starts_with("inline"));
        let res = app
            .post("/api/v1/share/thumbnail")
            .json(json!({ "token": token }))
            .await;
        assert_eq!(res.status().as_u16(), 200);
        assert!(res.header("content-type").is_some());

        // block_download: preview ok, download 403.
        let (_, blocked) = post(
            &app,
            "/api/v1/share-links/create",
            &admin,
            json!({ "shareable_type": "file", "shareable_id": file_id, "role": "viewer", "block_download": true }),
        )
        .await;
        let blocked_token = blocked["data"]["token"].as_str().unwrap().to_string();
        let res = app
            .post("/api/v1/share/content")
            .json(json!({ "token": blocked_token, "mode": "download" }))
            .await;
        assert_eq!(res.status().as_u16(), 403);
        let res = app
            .post("/api/v1/share/content")
            .json(json!({ "token": blocked_token }))
            .await;
        assert_eq!(res.status().as_u16(), 200);

        // Non-owner cannot manage; unknown token is a uniform 404.
        let stranger = make_user("stranger").await;
        let (status, _) = post(
            &app,
            "/api/v1/share-links/create",
            &stranger,
            json!({ "shareable_type": "file", "shareable_id": file_id, "role": "viewer" }),
        )
        .await;
        assert_eq!(status, 403);
        let res = app.post("/api/v1/share/access").json(json!({ "token": "bogus" })).await;
        assert_eq!(res.status().as_u16(), 404);

        // revoke, then the token stops working.
        let (status, revoked) = post(&app, "/api/v1/share-links/revoke", &admin, json!({ "id": link_id })).await;
        assert_eq!(status, 200, "{revoked}");
        assert_eq!(revoked["data"]["id"].as_u64(), Some(link_id));
        let res = app.post("/api/v1/share/access").json(json!({ "token": token })).await;
        assert_eq!(res.status().as_u16(), 404);

        // The legacy signed `/view/{base64}` route is untouched: unsigned -> 401.
        let res = app.get("/view/ZG90LnBuZw==").await;
        assert_eq!(res.status().as_u16(), 401);
    });
}

// ----------------------------------------------------------- file requests

#[test]
fn file_request_routes_create_and_public_upload() {
    run("file-requests", async |app| {
        let (admin, root) = setup(&app).await;
        let (status, created) = post(
            &app,
            "/api/v1/file-requests/create",
            &admin,
            json!({ "folder_id": root }),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        assert_keys(
            &created["data"],
            &["id", "folder_id", "expires_at", "created_by", "created_at", "token"],
        );
        let token = created["data"]["token"].as_str().unwrap().to_string();

        let stranger = make_user("stranger").await;
        let (status, _) = post(
            &app,
            "/api/v1/file-requests/create",
            &stranger,
            json!({ "folder_id": root }),
        )
        .await;
        assert_eq!(status, 403);

        // Public upload, no auth: the file lands in the linked folder.
        let upload = |token: String| {
            let app = app.clone();
            async move {
                app.post("/api/v1/file-requests/upload")
                    .attach("files[]", Attachment::from_data(png_bytes(9), "guest.png"))
                    .form([("token", token)])
                    .await
            }
        };
        let res = upload(token.clone()).await;
        assert_eq!(res.status().as_u16(), 200, "{}", res.text());
        let body = res.json();
        assert_keys(&body["data"]["files"][0], &["id", "name", "size"]);
        assert_eq!(body["data"]["files"][0]["name"], json!("guest.png"));
        // A second upload with the same name never overwrites: it gets a free name.
        let res = upload(token).await;
        assert_eq!(res.status().as_u16(), 200);
        assert_eq!(res.json()["data"]["files"][0]["name"], json!("guest (1).png"));
        let count = File::query().filter(File::folder_id.eq(root)).count().await.unwrap();
        assert_eq!(count, 2);

        let res = upload("bogus".to_string()).await;
        assert_eq!(res.status().as_u16(), 404);
    });
}

// ------------------------------------------------- versions and thumbnail

#[test]
fn version_and_thumbnail_routes() {
    run("versions", async |app| {
        let (admin, root) = setup(&app).await;
        let file_id = upload_png(&app, &admin, root, "v.png", 1).await;

        // Overwrite through the chunked upload route -> version 1 is kept.
        let again = upload_png(&app, &admin, root, "v.png", 2).await;
        assert_eq!(again, file_id);

        let (status, body) = post(&app, "/api/v1/file/versions", &admin, json!({ "id": file_id })).await;
        assert_eq!(status, 200, "{body}");
        let versions = body["data"]["versions"].as_array().expect("versions");
        assert_eq!(versions.len(), 1);
        assert_keys(
            &versions[0],
            &[
                "id",
                "file_id",
                "version_number",
                "size",
                "content_hash",
                "created_by",
                "created_by_name",
                "created_at",
            ],
        );
        assert_eq!(versions[0]["version_number"].as_i64(), Some(1));

        // restore -> another version (the replaced content) and descending order.
        let (status, body) = post(
            &app,
            "/api/v1/file/versions/restore",
            &admin,
            json!({ "id": file_id, "version_number": 1 }),
        )
        .await;
        assert_eq!(status, 200, "{body}");
        let (_, body) = post(&app, "/api/v1/file/versions", &admin, json!({ "id": file_id })).await;
        let numbers: Vec<i64> = body["data"]["versions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["version_number"].as_i64().unwrap())
            .collect();
        assert!(numbers.windows(2).all(|w| w[0] > w[1]), "descending: {numbers:?}");
        let (status, _) = post(
            &app,
            "/api/v1/file/versions/restore",
            &admin,
            json!({ "id": file_id, "version_number": 999 }),
        )
        .await;
        assert_eq!(status, 404);
        let stranger = make_user("stranger").await;
        let (status, _) = post(&app, "/api/v1/file/versions", &stranger, json!({ "id": file_id })).await;
        assert_eq!(status, 403);
        let (status, _) = post(&app, "/api/v1/file/versions", &admin, json!({ "id": 99_999 })).await;
        assert_eq!(status, 404);

        // thumbnail route: image bytes after the job, 403/404 per access.
        ThumbnailJob { file_id }.handle().await.expect("thumbnail job");
        let res = app
            .post("/api/v1/file/thumbnail")
            .acting_as(&admin)
            .json(json!({ "id": file_id }))
            .await;
        assert_eq!(res.status().as_u16(), 200);
        assert_eq!(res.header("content-type"), Some("image/png"));
        let (status, _) = post(&app, "/api/v1/file/thumbnail", &stranger, json!({ "id": file_id })).await;
        assert_eq!(status, 403);
        let (status, _) = post(&app, "/api/v1/file/thumbnail", &admin, json!({ "id": 99_999 })).await;
        assert_eq!(status, 404);
    });
}

// ----------------------------------------------- star / recent / shared / trash

#[test]
fn star_starred_recent_and_shared_with_me_routes() {
    run("drive-views", async |app| {
        let (admin, root) = setup(&app).await;
        let file_id = upload_png(&app, &admin, root, "s.png", 4).await;

        let star = json!({ "starrable_type": "file", "starrable_id": file_id, "starred": true });
        let (status, body) = post(&app, "/api/v1/stars/set", &admin, star.clone()).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(
            body["data"],
            json!({ "starrable_type": "file", "starrable_id": file_id, "starred": true })
        );
        // Idempotent.
        let (status, _) = post(&app, "/api/v1/stars/set", &admin, star).await;
        assert_eq!(status, 200);
        let (status, body) = post(&app, "/api/v1/starred", &admin, json!({})).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["items"].as_array().map(Vec::len), Some(1));

        let (status, body) = post(&app, "/api/v1/recent", &admin, json!({})).await;
        assert_eq!(status, 200, "{body}");
        assert!(body["data"].get("items").is_some());

        // A viewer of the folder sees the item in shared-with-me; a stranger does not.
        let viewer = make_user("viewer").await;
        access_grants::add(
            access_grants::Object::Folder(root),
            viewer.id,
            access_grants::Relation::Viewer,
        )
        .await
        .unwrap();
        let (status, body) = post(&app, "/api/v1/shared-with-me", &viewer, json!({})).await;
        assert_eq!(status, 200, "{body}");
        assert!(body["data"]["items"].is_array());
        let stranger = make_user("stranger").await;
        let (status, _) = post(
            &app,
            "/api/v1/stars/set",
            &stranger,
            json!({ "starrable_type": "file", "starrable_id": file_id, "starred": true }),
        )
        .await;
        assert_eq!(status, 403);

        let (status, _) = post(
            &app,
            "/api/v1/stars/set",
            &admin,
            json!({ "starrable_type": "file", "starrable_id": file_id, "starred": false }),
        )
        .await;
        assert_eq!(status, 200);
        let (_, body) = post(&app, "/api/v1/starred", &admin, json!({})).await;
        assert_eq!(body["data"]["items"].as_array().map(Vec::len), Some(0));

        // Trash list carries days_remaining (additive field; existing keys unchanged).
        post(&app, "/api/v1/file/delete", &admin, json!({ "id": file_id })).await;
        let (_, body) = post(&app, "/api/v1/trash", &admin, json!({})).await;
        let trashed = &body["data"]["trash"]["files"][0];
        assert!(trashed.get("days_remaining").is_some(), "{trashed}");
    });
}

// ---------------------------------------------------------- chunked upload

#[test]
fn chunked_upload_init_part_status_complete_routes() {
    run("uploads", async |app| {
        let (admin, root) = setup(&app).await;
        let bytes = png_bytes(5);

        let (status, init) = post(
            &app,
            "/api/v1/upload/init",
            &admin,
            json!({ "folder_id": root, "file_name": "c.png", "size": bytes.len() }),
        )
        .await;
        assert_eq!(status, 200, "{init}");
        assert_keys(&init["data"], &["session_id", "part_size", "part_count"]);
        let session = init["data"]["session_id"].as_u64().unwrap();

        // Complete before any part: 422 with missing_parts, session kept.
        let (status, body) = post(
            &app,
            "/api/v1/upload/complete",
            &admin,
            json!({ "session_id": session }),
        )
        .await;
        assert_eq!(status, 422, "{body}");
        assert_eq!(body["success"], json!(false));
        assert_eq!(body["data"]["missing_parts"], json!([0]));

        let res = app
            .post(format!("/api/v1/upload/part?session_id={session}&index=0"))
            .acting_as(&admin)
            .header("content-type", "application/octet-stream")
            .body(bytes.clone())
            .await;
        assert_eq!(res.status().as_u16(), 200);
        assert_eq!(
            res.json()["data"],
            json!({ "session_id": session, "index": 0, "size": bytes.len() })
        );

        let (status, body) = post(&app, "/api/v1/upload/status", &admin, json!({ "session_id": session })).await;
        assert_eq!(status, 200);
        assert_keys(
            &body["data"],
            &[
                "session_id",
                "status",
                "file_name",
                "folder_id",
                "declared_size",
                "part_size",
                "part_count",
                "received_parts",
                "missing_parts",
            ],
        );
        assert_eq!(body["data"]["status"], json!("in_progress"));
        assert_eq!(body["data"]["received_parts"], json!([0]));

        let (status, done) = post(
            &app,
            "/api/v1/upload/complete",
            &admin,
            json!({ "session_id": session }),
        )
        .await;
        assert_eq!(status, 200, "{done}");
        assert_eq!(done["message"], json!("Tải lên thành công!"));
        assert_eq!(done["data"]["replaced"], json!(false));
        assert_eq!(done["data"]["file"]["name"], json!("c.png"));

        // Sessions belong to their creator.
        let stranger = make_user("stranger").await;
        let (status, _) = post(
            &app,
            "/api/v1/upload/status",
            &stranger,
            json!({ "session_id": session }),
        )
        .await;
        assert_eq!(status, 404);

        // Folder upload with a relative path creates the sub folders.
        let (status, init3) = post(
            &app,
            "/api/v1/upload/init",
            &admin,
            json!({ "folder_id": root, "relative_path": "a/b/deep.png", "size": bytes.len() }),
        )
        .await;
        assert_eq!(status, 200, "{init3}");
        let (status, _) = post(
            &app,
            "/api/v1/upload/init",
            &admin,
            json!({ "folder_id": root, "relative_path": "../x.png", "size": 1 }),
        )
        .await;
        assert_eq!(status, 422);
    });
}

// ------------------------------------- comments / activity / audit / dashboard

#[test]
fn comment_activity_audit_and_dashboard_routes() {
    run("comments-activity", async |app| {
        let (admin, root) = setup(&app).await;
        let file_id = upload_png(&app, &admin, root, "n.png", 6).await;
        let bob = make_user("bob").await;
        access_grants::add(
            access_grants::Object::Folder(root),
            bob.id,
            access_grants::Relation::Viewer,
        )
        .await
        .unwrap();

        let (status, body) = post(
            &app,
            "/api/v1/comments/create",
            &admin,
            json!({ "file_id": file_id, "body": "hello @bob" }),
        )
        .await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["message"], json!("Đã đăng bình luận."));
        assert_keys(
            &body["data"]["comment"],
            &["id", "file_id", "user", "body", "created_at", "mentions"],
        );
        assert_keys(&body["data"]["comment"]["user"], &["id", "name", "username"]);
        assert_eq!(body["data"]["comment"]["mentions"][0]["username"], json!("bob"));
        let (status, _) = post(
            &app,
            "/api/v1/comments/create",
            &admin,
            json!({ "file_id": file_id, "body": "  " }),
        )
        .await;
        assert_eq!(status, 400);
        let (status, body) = post(&app, "/api/v1/comments", &admin, json!({ "file_id": file_id })).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["comments"].as_array().map(Vec::len), Some(1));
        let stranger = make_user("stranger").await;
        let (status, _) = post(&app, "/api/v1/comments", &stranger, json!({ "file_id": file_id })).await;
        assert_eq!(status, 403);

        // Item activity feed.
        let (status, body) = post(
            &app,
            "/api/v1/activity",
            &admin,
            json!({ "subject_type": "file", "subject_id": file_id }),
        )
        .await;
        assert_eq!(status, 200, "{body}");
        assert_keys(&body["data"], &["activities", "page", "per_page", "has_more"]);
        let entries = body["data"]["activities"].as_array().unwrap();
        assert!(entries.iter().any(|e| e["action"] == json!(ACTION_CREATED)), "{body}");
        assert_keys(
            &entries[0],
            &[
                "id",
                "action",
                "subject_type",
                "subject_model",
                "subject_id",
                "causer",
                "properties",
                "created_at",
            ],
        );
        let (status, _) = post(
            &app,
            "/api/v1/activity",
            &stranger,
            json!({ "subject_type": "file", "subject_id": file_id }),
        )
        .await;
        assert_eq!(status, 403);
        // Admins may read any feed (also of purged items); others get 404 for a missing item.
        let (status, _) = post(
            &app,
            "/api/v1/activity",
            &stranger,
            json!({ "subject_type": "file", "subject_id": 99_999 }),
        )
        .await;
        assert_eq!(status, 404);

        // Admin audit log (admin only).
        let (status, body) = post(
            &app,
            "/api/v1/admin/audit-log",
            &admin,
            json!({ "action": ACTION_CREATED }),
        )
        .await;
        assert_eq!(status, 200, "{body}");
        assert_keys(&body["data"], &["activities", "page", "per_page", "has_more"]);
        let (status, _) = post(&app, "/api/v1/admin/audit-log", &bob, json!({})).await;
        assert_eq!(status, 403);

        // Dashboard.
        let (status, body) = post(&app, "/api/v1/admin/dashboard", &admin, json!({})).await;
        assert_eq!(status, 200, "{body}");
        assert_keys(
            &body["data"],
            &[
                "total_users",
                "total_files",
                "total_folders",
                "total_used_bytes",
                "disk_total_bytes",
                "disk_free_bytes",
                "disk_used_percent",
                "status",
            ],
        );
        assert_eq!(body["data"]["total_files"].as_i64(), Some(1));
        let (status, _) = post(&app, "/api/v1/admin/dashboard", &bob, json!({})).await;
        assert_eq!(status, 403);
    });
}

// ------------------------------------------------------ quota + shared drives

#[test]
fn quota_and_shared_drive_routes() {
    run("quota-drives", async |app| {
        let (admin, root) = setup(&app).await;
        upload_png(&app, &admin, root, "q.png", 7).await;
        let member = make_user("member").await;

        let (status, body) = post(&app, "/api/v1/storage/usage", &admin, json!({})).await;
        assert_eq!(status, 200, "{body}");
        assert_keys(&body["data"], &["used_bytes", "quota_bytes", "file_count"]);
        assert_eq!(body["data"]["file_count"].as_i64(), Some(1));
        assert!(body["data"]["used_bytes"].as_i64().unwrap() > 0);

        let (status, body) = post(
            &app,
            "/api/v1/admin/quota/set",
            &admin,
            json!({ "user_id": member.id, "quota_bytes": 12_345 }),
        )
        .await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["data"]["quota_bytes"].as_i64(), Some(12_345));
        let (status, _) = post(
            &app,
            "/api/v1/admin/quota/set",
            &member,
            json!({ "user_id": 1, "quota_bytes": 1 }),
        )
        .await;
        assert_eq!(status, 403);
        let (status, body) = post(&app, "/api/v1/admin/quota/recalculate", &admin, json!({})).await;
        assert_eq!(status, 200);
        assert!(body["data"]["users"].is_array());

        // Over-quota uploads are rejected with 413 and used/quota bytes.
        let (status, _) = post(
            &app,
            "/api/v1/admin/quota/set",
            &admin,
            json!({ "user_id": admin.id, "quota_bytes": 1 }),
        )
        .await;
        assert_eq!(status, 200);
        let (status, body) = post(
            &app,
            "/api/v1/upload/init",
            &admin,
            json!({ "folder_id": root, "file_name": "big.png", "size": 1_000 }),
        )
        .await;
        assert_eq!(status, 413, "{body}");
        assert_keys(&body["data"], &["used_bytes", "quota_bytes"]);
        post(
            &app,
            "/api/v1/admin/quota/set",
            &admin,
            json!({ "user_id": admin.id, "quota_bytes": 0 }),
        )
        .await;

        // Shared drives.
        let (status, body) = post(
            &app,
            "/api/v1/admin/shared-drives/create",
            &admin,
            json!({ "name": "Team" }),
        )
        .await;
        assert_eq!(status, 200, "{body}");
        let drive = &body["data"]["shared_drive"];
        for key in ["id", "name", "used_bytes", "quota_bytes", "file_count"] {
            assert!(drive.get(key).is_some(), "shared_drive keeps `{key}`: {drive}");
        }
        let drive_id = drive["id"].as_u64().unwrap();
        let (status, _) = post(
            &app,
            "/api/v1/admin/shared-drives/create",
            &admin,
            json!({ "name": "Team" }),
        )
        .await;
        assert_eq!(status, 400, "duplicate drive name");

        let (status, body) = post(&app, "/api/v1/admin/shared-drives/list", &admin, json!({})).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["shared_drives"].as_array().map(Vec::len), Some(1));

        let add = json!({ "drive_id": drive_id, "user_id": member.id, "role": "viewer" });
        let (status, body) = post(&app, "/api/v1/admin/shared-drives/add-member", &admin, add.clone()).await;
        assert_eq!(status, 200, "{body}");
        let (status, _) = post(&app, "/api/v1/admin/shared-drives/add-member", &admin, add).await;
        assert_eq!(status, 409);
        let (status, body) = post(
            &app,
            "/api/v1/admin/shared-drives/members",
            &admin,
            json!({ "drive_id": drive_id }),
        )
        .await;
        assert_eq!(status, 200);
        assert_keys(&body["data"], &["admin", "editors", "viewers"]);
        assert_eq!(body["data"]["viewers"].as_array().map(Vec::len), Some(1));
        let (status, _) = post(
            &app,
            "/api/v1/admin/shared-drives/change-role",
            &admin,
            json!({ "drive_id": drive_id, "user_id": member.id, "role": "editor" }),
        )
        .await;
        assert_eq!(status, 200);
        let (_, body) = post(
            &app,
            "/api/v1/admin/shared-drives/members",
            &admin,
            json!({ "drive_id": drive_id }),
        )
        .await;
        assert_eq!(body["data"]["editors"].as_array().map(Vec::len), Some(1));
        let (status, body) = post(
            &app,
            "/api/v1/admin/shared-drives/quota/set",
            &admin,
            json!({ "drive_id": drive_id, "quota_bytes": 5_000 }),
        )
        .await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["data"]["shared_drive"]["quota_bytes"].as_i64(), Some(5_000));
        let (status, _) = post(
            &app,
            "/api/v1/admin/shared-drives/remove-member",
            &admin,
            json!({ "drive_id": drive_id, "user_id": member.id }),
        )
        .await;
        assert_eq!(status, 200);
        let (status, _) = post(&app, "/api/v1/admin/shared-drives/list", &member, json!({})).await;
        assert_eq!(status, 403);
    });
}

// -------------------------------------------------------------------- jobs

async fn insert_file_row(name: &str, path: &str, folder_id: u64, user_id: u64) -> u64 {
    db::query!(
        "INSERT INTO files (name, path, type, size, folder_id, user_id, created_at, updated_at) \
         VALUES ({name}, {path}, 'file', '5', {folder_id}, {user_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .expect("insert file");
    db::query!("SELECT id FROM files WHERE name = {name}")
        .scalar::<u64>()
        .await
        .expect("select file")
        .expect("file id")
}

#[test]
fn trash_purge_job_removes_expired_trash_and_keeps_recent() {
    run("job-trash", async |app| {
        let (admin, root) = setup(&app).await;
        let old = upload_png(&app, &admin, root, "old.png", 1).await;
        let recent = upload_png(&app, &admin, root, "recent.png", 2).await;
        let old_path: String = db::query!("SELECT path FROM files WHERE id = {old}")
            .scalar::<String>()
            .await
            .unwrap()
            .unwrap();
        for id in [old, recent] {
            post(&app, "/api/v1/file/delete", &admin, json!({ "id": id })).await;
        }
        let now: Timestamp = laravel::now().into();
        let long_ago = Timestamp::from_second(now.as_second() - 31 * 86_400).unwrap();
        db::table("files")
            .filter(col("id").eq(old))
            .update(values! { deleted_at: long_ago })
            .await
            .unwrap();

        TrashPurgeJob.handle().await.expect("purge job");

        assert!(
            File::find_with_trashed(old).await.unwrap().is_none(),
            "expired file is purged"
        );
        assert!(!storage::exists(&old_path).await.unwrap(), "its object is removed");
        assert!(
            File::find_with_trashed(recent).await.unwrap().is_some(),
            "recent trash stays"
        );
    });
}

#[test]
fn upload_session_expiry_job_expires_idle_sessions() {
    run("job-expiry", async |app| {
        let (admin, root) = setup(&app).await;
        let bytes = png_bytes(1);
        let (_, init) = post(
            &app,
            "/api/v1/upload/init",
            &admin,
            json!({ "folder_id": root, "file_name": "idle.png", "size": bytes.len() }),
        )
        .await;
        let idle = init["data"]["session_id"].as_u64().unwrap();
        let (_, init) = post(
            &app,
            "/api/v1/upload/init",
            &admin,
            json!({ "folder_id": root, "file_name": "fresh.png", "size": bytes.len() }),
        )
        .await;
        let fresh = init["data"]["session_id"].as_u64().unwrap();
        app.post(format!("/api/v1/upload/part?session_id={idle}&index=0"))
            .acting_as(&admin)
            .header("content-type", "application/octet-stream")
            .body(bytes)
            .await;
        let now: Timestamp = laravel::now().into();
        let stale = Timestamp::from_second(now.as_second() - 25 * 3600).unwrap();
        db::table("upload_sessions")
            .filter(col("id").eq(idle))
            .update(values! { last_activity_at: stale })
            .await
            .unwrap();

        UploadSessionExpiryJob.handle().await.expect("expiry job");

        let status = |id: u64| {
            let app = app.clone();
            let admin = admin.clone();
            async move {
                let (_, body) = post(&app, "/api/v1/upload/status", &admin, json!({ "session_id": id })).await;
                body["data"]["status"].clone()
            }
        };
        assert_eq!(status(idle).await, json!("expired"));
        assert_eq!(status(fresh).await, json!("in_progress"));
        let (status, body) = post(&app, "/api/v1/upload/complete", &admin, json!({ "session_id": idle })).await;
        assert_eq!(status, 409, "an expired session cannot be completed: {body}");
    });
}

#[test]
fn thumbnail_job_writes_thumbnail_object() {
    run("job-thumbnail", async |app| {
        let (admin, root) = setup(&app).await;
        let file_id = upload_png(&app, &admin, root, "t.png", 8).await;
        let library = laravel::resolve::<spatie_medialibrary::MediaLibrary>().await.unwrap();
        let owner = File::media_owner_for(file_id).unwrap();
        library.delete_owner(&owner, false).await.unwrap();
        assert!(!library.has_media(&owner, THUMBNAIL_COLLECTION).await.unwrap());
        ThumbnailJob { file_id }.handle().await.expect("thumbnail job");
        let media = library.get_media(&owner, THUMBNAIL_COLLECTION).await.unwrap();
        assert_eq!(media.len(), 1);
        assert!(storage::exists(&media[0].original_path).await.unwrap());
        assert!(!storage::exists(&thumbnail_path(file_id)).await.unwrap());
        // A missing file is skipped without error.
        ThumbnailJob { file_id: 99_999 }
            .handle()
            .await
            .expect("missing file is ok");
    });
}

#[test]
fn content_index_job_indexes_text_files_for_content_search() {
    run("job-content", async |app| {
        let (admin, root) = setup(&app).await;
        storage::put(
            "files/notes.txt",
            Bytes::from("quarterly budget zebra".as_bytes().to_vec()),
        )
        .await
        .unwrap();
        let file_id = insert_file_row("notes.txt", "files/notes.txt", root, admin.id).await;

        ContentIndexJob { file_id }.handle().await.expect("content index job");

        let rows = db::query!("SELECT COUNT(*) FROM file_contents WHERE file_id = {file_id}")
            .scalar::<i64>()
            .await
            .unwrap()
            .unwrap_or(0);
        assert_eq!(rows, 1, "the text content is indexed");
        let (status, body) = post(
            &app,
            "/api/v1/file/search",
            &admin,
            json!({ "name": "zebra", "content": true }),
        )
        .await;
        assert_eq!(status, 200, "{body}");
        let files: &Vec<Value> = body["data"]["files"].as_array().unwrap();
        assert!(files.iter().any(|f| f["id"].as_u64() == Some(file_id)), "{body}");
        // Without `content` the response shape is the old one and the match is by name only.
        let (_, body) = post(&app, "/api/v1/file/search", &admin, json!({ "name": "zebra" })).await;
        assert_eq!(body["data"]["files"].as_array().map(Vec::len), Some(0));
    });
}
