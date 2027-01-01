//! Task 15.1 regression tests (Requirements 15.1, 15.2, 15.4): response shapes
//! of the pre-existing routes in `src/routes/api.rs` and the JWT access/refresh
//! behaviour are unchanged.
//!
//! Runs on an in-process SQLite database (Postgres is unavailable), see
//! `tests/regression_support/mod.rs`.

mod regression_support;

use app::models::File;
use laravel::http::client::Attachment;
use laravel::testing::prelude::*;
use regression_support::*;
use serde_json::{Value, json};

const ACCESS_TTL_SECS: u64 = 1440 * 60;
const REFRESH_TTL_SECS: u64 = 20160 * 60;
const CREDENTIALS: &str = "Thông tin đăng nhập không đúng.";
const EXPIRED: &str = "Phiên đăng nhập đã hết hạn, vui lòng đăng nhập lại.";

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn decode_payload(token: &str) -> Value {
    use base64::Engine as _;
    let payload = token.split('.').nth(1).expect("three JWT parts");
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload)
        .expect("base64url payload");
    serde_json::from_slice(&bytes).expect("payload json")
}

fn forge(claims: Value) -> String {
    let key = jsonwebtoken::EncodingKey::from_secret(JWT_SECRET.as_bytes()).expect("encoding key");
    jsonwebtoken::encode(
        &jsonwebtoken::Header::new(jsonwebtoken::Algorithm::HS256),
        &claims,
        &key,
    )
    .expect("forge token")
}

fn claims(user_id: u64, typ: &str, iat: u64, exp: u64) -> Value {
    json!({
        "iss": "laranas",
        "sub": user_id.to_string(),
        "iat": iat,
        "exp": exp,
        "nbf": iat,
        "jti": uuid::Uuid::new_v4().to_string(),
        "typ": typ,
        "sid": uuid::Uuid::new_v4().to_string(),
    })
}

async fn login(app: &Application, username: &str) -> (String, String, Value) {
    let res = app
        .post("/api/v1/auth/login")
        .json(json!({ "username": username, "password": "password" }))
        .await;
    assert_eq!(res.status().as_u16(), 200, "login: {}", res.text());
    let body = res.json();
    (
        body["access_token"].as_str().expect("access_token").to_string(),
        body["refresh_token"].as_str().expect("refresh_token").to_string(),
        body,
    )
}

// ---------------------------------------------------------------- JWT

#[test]
fn jwt_login_register_and_refresh_shapes_are_unchanged() {
    run("jwt-shapes", async |app| {
        let user = make_user("alice").await;

        // Login envelope: success, access_token, refresh_token, token_type, expires_in, data.user.
        let (access, refresh, body) = login(&app, "alice").await;
        assert_keys(
            &body,
            &[
                "success",
                "access_token",
                "refresh_token",
                "token_type",
                "role",
                "expires_in",
                "data",
            ],
        );
        assert_eq!(body["success"], json!(true));
        assert_eq!(body["token_type"], json!("bearer"));
        assert_eq!(body["expires_in"].as_u64(), Some(ACCESS_TTL_SECS));
        assert_keys(&body["data"], &["user"]);
        assert_keys(
            &body["data"]["user"],
            &["id", "name", "username", "created_at", "updated_at"],
        );
        assert_eq!(body["data"]["user"]["username"], json!("alice"));

        // Claims: typ, shared sid, distinct jti, TTLs.
        let a = decode_payload(&access);
        let r = decode_payload(&refresh);
        assert_eq!(a["typ"], json!("access"));
        assert_eq!(r["typ"], json!("refresh"));
        assert_eq!(a["iss"], json!("laranas"));
        assert_eq!(a["sub"].as_str(), Some(user.id.to_string()).as_deref());
        assert_eq!(a["sid"], r["sid"]);
        assert_ne!(a["jti"], r["jti"]);
        assert_eq!(a["exp"].as_u64().unwrap() - a["iat"].as_u64().unwrap(), ACCESS_TTL_SECS);
        assert_eq!(
            r["exp"].as_u64().unwrap() - r["iat"].as_u64().unwrap(),
            REFRESH_TTL_SECS
        );

        // Wrong credentials keep the 401 envelope.
        let res = app
            .post("/api/v1/auth/login")
            .json(json!({ "username": "alice", "password": "nope" }))
            .await;
        assert_eq!(res.status().as_u16(), 401);
        assert_eq!(res.json(), json!({ "success": false, "message": CREDENTIALS }));

        // Refresh rotates the pair: same sid/sub, new jti, absolute expiry kept.
        let res = app.post("/api/v1/auth/refresh").token(&refresh).json(json!({})).await;
        assert_eq!(res.status().as_u16(), 200);
        let rotated = res.json();
        assert_keys(
            &rotated,
            &[
                "success",
                "access_token",
                "refresh_token",
                "token_type",
                "role",
                "expires_in",
                "data",
            ],
        );
        let new_access = rotated["access_token"].as_str().unwrap().to_string();
        let new_refresh = rotated["refresh_token"].as_str().unwrap().to_string();
        let na = decode_payload(&new_access);
        let nr = decode_payload(&new_refresh);
        assert_eq!(na["sid"], a["sid"]);
        assert_eq!(nr["sid"], r["sid"]);
        assert_ne!(nr["jti"], r["jti"]);
        assert_eq!(nr["exp"], r["exp"], "refresh keeps the absolute expiry");

        // Reusing the rotated refresh token: 401 and the whole family is revoked.
        let res = app.post("/api/v1/auth/refresh").token(&refresh).json(json!({})).await;
        assert_eq!(res.status().as_u16(), 401);
        assert_eq!(res.json(), json!({ "success": false, "message": CREDENTIALS }));
        let res = app
            .post("/api/v1/auth/refresh")
            .token(&new_refresh)
            .json(json!({}))
            .await;
        assert_eq!(res.status().as_u16(), 401, "reuse detection revokes the family");

        // Register (admin only) returns 201 with the same envelope.
        let admin = make_admin("boss").await;
        let (status, reg) = post(
            &app,
            "/api/v1/auth/register",
            &admin,
            json!({
                "name": "Carol",
                "username": "carol",
                "password": "password",
                "password_confirmation": "password",
            }),
        )
        .await;
        assert_eq!(status, 201, "{reg}");
        assert_keys(
            &reg,
            &[
                "success",
                "access_token",
                "refresh_token",
                "token_type",
                "role",
                "expires_in",
                "data",
            ],
        );
        assert_eq!(
            decode_payload(reg["refresh_token"].as_str().unwrap())["typ"],
            json!("refresh")
        );
        // Non-admin cannot register.
        let (status, _) = post(
            &app,
            "/api/v1/auth/register",
            &user,
            json!({ "name": "Eve", "username": "eve", "password": "password", "password_confirmation": "password" }),
        )
        .await;
        assert_eq!(status, 403);
    });
}

#[test]
fn jwt_guard_refresh_rules_and_logout_are_unchanged() {
    run("jwt-guard", async |app| {
        let user = make_user("alice").await;
        let now = now_secs();

        // Guests and garbage bearer tokens: 401 credentials envelope.
        let res = app.post("/api/v1/auth/profile").json(json!({})).await;
        assert_eq!(res.status().as_u16(), 401);
        assert_eq!(res.json(), json!({ "success": false, "message": CREDENTIALS }));
        let res = app
            .post("/api/v1/auth/profile")
            .token("not-a-token")
            .json(json!({}))
            .await;
        assert_eq!(res.status().as_u16(), 401);
        assert_eq!(res.json(), json!({ "success": false, "message": CREDENTIALS }));

        // Expired access token: 401 token_expired envelope.
        let expired = forge(claims(user.id, "access", now - 3600, now - 60));
        let res = app.post("/api/v1/auth/profile").token(&expired).json(json!({})).await;
        assert_eq!(res.status().as_u16(), 401);
        assert_eq!(res.json(), json!({ "success": false, "message": EXPIRED }));

        let (access, refresh, _) = login(&app, "alice").await;

        // Access token works as Bearer; profile returns the bare user object (no envelope).
        let res = app.post("/api/v1/auth/profile").token(&access).json(json!({})).await;
        assert_eq!(res.status().as_u16(), 200);
        let profile = res.json();
        assert_keys(&profile, &["id", "name", "username", "created_at", "updated_at"]);
        assert_eq!(profile["username"], json!("alice"));

        // A refresh token is rejected by the guard; an access token is rejected by /refresh.
        let res = app.post("/api/v1/auth/profile").token(&refresh).json(json!({})).await;
        assert_eq!(res.status().as_u16(), 401);
        let res = app.post("/api/v1/auth/refresh").token(&access).json(json!({})).await;
        assert_eq!(res.status().as_u16(), 401);
        assert_eq!(res.json(), json!({ "success": false, "message": CREDENTIALS }));
        let res = app.post("/api/v1/auth/refresh").json(json!({})).await;
        assert_eq!(res.status().as_u16(), 401);

        // Refresh token past its exp: token_expired envelope.
        let stale = forge(claims(user.id, "refresh", now - 15 * 86_400, now - 14 * 86_400));
        let res = app.post("/api/v1/auth/refresh").token(&stale).json(json!({})).await;
        assert_eq!(res.status().as_u16(), 401);
        assert_eq!(res.json(), json!({ "success": false, "message": EXPIRED }));
        // Unknown (correctly signed) refresh token: credentials envelope.
        let unknown = forge(claims(user.id, "refresh", now, now + REFRESH_TTL_SECS));
        let res = app.post("/api/v1/auth/refresh").token(&unknown).json(json!({})).await;
        assert_eq!(res.status().as_u16(), 401);
        assert_eq!(res.json(), json!({ "success": false, "message": CREDENTIALS }));

        // Logout with the access token: message, blacklists the jti, revokes the refresh token.
        let res = app.post("/api/v1/auth/logout").token(&access).json(json!({})).await;
        assert_eq!(res.status().as_u16(), 200);
        assert_eq!(res.json(), json!({ "message": "Đăng xuất thành công" }));
        let res = app.post("/api/v1/auth/profile").token(&access).json(json!({})).await;
        assert_eq!(res.status().as_u16(), 401);
        assert_eq!(res.json(), json!({ "success": false, "message": CREDENTIALS }));
        let res = app.post("/api/v1/auth/refresh").token(&refresh).json(json!({})).await;
        assert_eq!(res.status().as_u16(), 401);

        // Logout as a guest stays 401.
        let res = app.post("/api/v1/auth/logout").json(json!({})).await;
        assert_eq!(res.status().as_u16(), 401);
        assert_eq!(res.json(), json!({ "success": false, "message": CREDENTIALS }));

        // Session logout (no Bearer) keeps the `{message}` shape.
        let (status, body) = post(&app, "/api/v1/auth/logout", &user, json!({})).await;
        assert_eq!(status, 200);
        assert_eq!(body, json!({ "message": "Đăng xuất thành công" }));
    });
}

// ------------------------------------------------- folders / files / trash

#[test]
fn folder_file_and_trash_response_shapes_are_unchanged() {
    run("shapes", async |app| {
        let admin = make_admin("admin").await;
        let root = make_root("Home").await;

        // folders/create: `{message, data:{folder, m}}` (no `success`).
        let (status, body) = post(
            &app,
            "/api/v1/folders/create",
            &admin,
            json!({ "id": root, "name": "Docs" }),
        )
        .await;
        assert_eq!(status, 200, "{body}");
        assert_keys(&body, &["message", "data"]);
        assert_eq!(body["message"], json!("Folder created!"));
        assert_keys(&body["data"], &["folder", "m"]);
        assert_keys(
            &body["data"]["folder"],
            &[
                "id",
                "name",
                "permission",
                "folder_id",
                "is_restricted",
                "deleted_at",
                "created_at",
                "updated_at",
                "_display",
                "permissions",
            ],
        );
        assert_keys(
            &body["data"]["folder"]["permission"],
            &["create", "read", "update", "delete"],
        );
        assert_keys(&body["data"]["m"], &["admin", "editors", "viewers"]);
        let docs = body["data"]["folder"]["id"].as_u64().unwrap();
        let (_, other) = post(
            &app,
            "/api/v1/folders/create",
            &admin,
            json!({ "id": root, "name": "Other" }),
        )
        .await;
        let other = other["data"]["folder"]["id"].as_u64().unwrap();

        // folders (detail): `{success, data:{folders, members}}`.
        let (status, body) = post(&app, "/api/v1/folders", &admin, json!({ "id": root })).await;
        assert_eq!(status, 200);
        assert_eq!(body["success"], json!(true));
        assert_keys(&body["data"], &["folders", "members"]);

        // folder name uniqueness stays a 400 envelope.
        let (status, body) = post(
            &app,
            "/api/v1/folders/create",
            &admin,
            json!({ "id": root, "name": "Docs" }),
        )
        .await;
        assert_eq!(status, 400);
        assert_eq!(body["success"], json!(false));

        // folders/update: `{message, data:{folder}}`.
        let (status, body) = post(
            &app,
            "/api/v1/folders/update",
            &admin,
            json!({ "id": docs, "name": "Docs2" }),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["message"], json!("Đã chỉnh sửa thư mục!"));
        assert_keys(&body["data"], &["folder"]);

        // Multipart upload: `{message, data:{files:[file]}}`, no `success`.
        let res = app
            .post("/api/v1/file/upload")
            .acting_as(&admin)
            .attach("files[]", Attachment::fake_image("dot.png", 1, 1))
            .form([
                ("folder_id", docs.to_string()),
                ("type", "image".to_string()),
                ("path", "_".to_string()),
            ])
            .await;
        assert_eq!(res.status().as_u16(), 200, "{}", res.text());
        let body = res.json();
        assert_keys(&body, &["message", "data"]);
        assert_eq!(body["message"], json!("Tải lên thành công!"));
        let file = &body["data"]["files"][0];
        assert_keys(
            file,
            &[
                "id",
                "name",
                "path",
                "type",
                "size",
                "folder_id",
                "user_id",
                "version",
                "deleted_at",
                "created_at",
                "updated_at",
                "_display",
                "permissions",
                "upload_by",
            ],
        );
        assert_eq!(file["name"], json!("dot.png"));
        assert_eq!(file["type"], json!("image"));
        assert_eq!(file["upload_by"], json!("Name admin"));
        let file_id = file["id"].as_u64().unwrap();

        // Link upload and the unique-name rule for links.
        let link = json!({ "path": "https://example.com/a.pdf", "name": "Ext", "folder_id": docs, "type": "link" });
        let (status, body) = post(&app, "/api/v1/file/upload", &admin, link.clone()).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["message"], json!("Tải lên thành công!"));
        let (status, body) = post(&app, "/api/v1/file/upload", &admin, link).await;
        assert_eq!(status, 400, "a duplicate link name is still rejected: {body}");
        assert_eq!(body["success"], json!(false));
        // Disallowed MIME stays 400.
        let res = app
            .post("/api/v1/file/upload")
            .acting_as(&admin)
            .attach("files[]", Attachment::fake("notes.txt", 1))
            .form([
                ("folder_id", docs.to_string()),
                ("type", "document".to_string()),
                ("path", "_".to_string()),
            ])
            .await;
        assert_eq!(res.status().as_u16(), 400);

        // file detail: `{success, data:{file}}`.
        let (status, body) = post(&app, "/api/v1/file", &admin, json!({ "id": file_id })).await;
        assert_eq!(status, 200);
        assert_eq!(body["success"], json!(true));
        assert_keys(&body["data"], &["file"]);
        assert_eq!(body["data"]["file"]["id"].as_u64(), Some(file_id));

        // file/update: rename + move, message shape.
        let (status, body) = post(
            &app,
            "/api/v1/file/update",
            &admin,
            json!({ "id": file_id, "name": "moved.png", "folder_id": other }),
        )
        .await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["message"], json!("Tập tin đã được cập nhật!"));
        assert_eq!(body["data"]["file"]["folder_id"].as_u64(), Some(other));

        // folders/file-search: `{success, data:{files}}`.
        let (status, body) = post(
            &app,
            "/api/v1/folders/file-search",
            &admin,
            json!({ "id": other, "name": "moved" }),
        )
        .await;
        assert_eq!(status, 200);
        assert_keys(&body["data"], &["files"]);
        assert_eq!(body["data"]["files"][0]["name"], json!("moved.png"));

        // file/search: `{success, data:{files, folders}}`.
        let (status, body) = post(&app, "/api/v1/file/search", &admin, json!({ "name": "moved" })).await;
        assert_eq!(status, 200);
        assert_keys(&body["data"], &["files", "folders"]);

        // Shortcuts: set, duplicate -> 400, my-shortcut shape, unset.
        let sc = json!({ "file_id": file_id, "shortcut": true });
        let (status, body) = post(&app, "/api/v1/file/set-shortcut", &admin, sc.clone()).await;
        assert_eq!(status, 200);
        assert_eq!(body["success"], json!(true));
        let (status, _) = post(&app, "/api/v1/file/set-shortcut", &admin, sc).await;
        assert_eq!(status, 400);
        let (status, body) = post(&app, "/api/v1/auth/my-shortcut", &admin, json!({})).await;
        assert_eq!(status, 200);
        assert_keys(&body["data"], &["folders", "files"]);
        assert_eq!(body["data"]["files"].as_array().map(Vec::len), Some(1));
        let (status, _) = post(
            &app,
            "/api/v1/file/set-shortcut",
            &admin,
            json!({ "file_id": file_id, "shortcut": false }),
        )
        .await;
        assert_eq!(status, 200);
        let (status, _) = post(
            &app,
            "/api/v1/folders/set-shortcut",
            &admin,
            json!({ "folder_id": docs, "shortcut": true }),
        )
        .await;
        assert_eq!(status, 200);

        // my-folder: `{success, data:{folders: paginator}}`.
        let (status, body) = post(&app, "/api/v1/auth/my-folder", &admin, json!({})).await;
        assert_eq!(status, 200);
        assert_keys(&body["data"], &["folders"]);

        // getfile with an unknown path: 200 `{success:false}`.
        let (status, body) = post(&app, "/api/v1/getfile", &admin, json!({ "path": "missing.png" })).await;
        assert_eq!(status, 200);
        assert_eq!(body["success"], json!(false));

        // Soft delete -> trash (shape; now carries days_remaining) -> restore -> permanent delete.
        let (status, body) = post(&app, "/api/v1/file/delete", &admin, json!({ "id": file_id })).await;
        assert_eq!(status, 200);
        assert_eq!(body["message"], json!("Đã xóa thành công!"));
        let (status, _) = post(&app, "/api/v1/file", &admin, json!({ "id": file_id })).await;
        assert_eq!(status, 404);
        let (status, body) = post(&app, "/api/v1/trash", &admin, json!({})).await;
        assert_eq!(status, 200);
        assert_keys(&body["data"], &["trash"]);
        assert_keys(&body["data"]["trash"], &["files", "folders"]);
        let trashed = &body["data"]["trash"]["files"][0];
        assert_eq!(trashed["id"].as_u64(), Some(file_id));
        for key in [
            "id",
            "name",
            "path",
            "type",
            "size",
            "folder_id",
            "upload_by",
            "deleted_at",
            "permissions",
        ] {
            assert!(trashed.get(key).is_some(), "trash file keeps `{key}`: {trashed}");
        }
        let (status, body) = post(&app, "/api/v1/file/restore", &admin, json!({ "id": file_id })).await;
        assert_eq!(status, 200);
        assert_eq!(body["message"], json!("Đã khôi phục tập tin!"));
        let (status, _) = post(&app, "/api/v1/file/delete", &admin, json!({ "id": file_id })).await;
        assert_eq!(status, 200);
        let (status, body) = post(
            &app,
            "/api/v1/file/delete-permanently",
            &admin,
            json!({ "id": file_id }),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["message"], json!("File deleted!"));
        let (status, _) = post(&app, "/api/v1/file", &admin, json!({ "id": file_id })).await;
        assert_eq!(status, 404);

        // Folder soft delete / restore / permanent delete message shapes.
        let (status, body) = post(&app, "/api/v1/folders/delete", &admin, json!({ "id": docs })).await;
        assert_eq!(status, 200);
        assert_keys(&body["data"]["folder"], &["id", "name"]);
        let (status, body) = post(&app, "/api/v1/folders/restore", &admin, json!({ "id": docs })).await;
        assert_eq!(status, 200);
        assert_eq!(body["message"], json!("Thư mục đã được khôi phục!"));
        let (status, body) = post(
            &app,
            "/api/v1/folders/delete-permanently",
            &admin,
            json!({ "id": docs }),
        )
        .await;
        assert_eq!(status, 200);
        assert_keys(&body["data"]["folder"], &["id", "name"]);

        // Guests still get 401 on a protected route.
        let res = app.post("/api/v1/file").json(json!({ "id": 1 })).await;
        assert_eq!(res.status().as_u16(), 401);
    });
}

#[test]
fn admin_user_routes_and_permissions_are_unchanged() {
    run("admin-users", async |app| {
        let admin = make_admin("admin").await;
        let user = make_user("bobby").await;
        let root = make_root("Home").await;

        // list-user: `{success, message, data:{users:[...]}}` with get_all.
        let (status, body) = post(&app, "/api/v1/admin/list-user", &admin, json!({ "get_all": true })).await;
        assert_eq!(status, 200);
        assert_eq!(body["message"], json!("Lấy danh sách người dùng thành công"));
        assert_keys(&body["data"], &["users"]);
        assert_eq!(body["data"]["users"].as_array().map(Vec::len), Some(2));
        // Paginated form.
        let (status, body) = post(&app, "/api/v1/admin/list-user", &admin, json!({})).await;
        assert_eq!(status, 200);
        assert!(body["data"]["users"].get("data").is_some() || body["data"]["users"].get("items").is_some());

        // Non-admin: 403 on every /admin route group member that is guarded.
        for uri in [
            "/api/v1/admin/list-user",
            "/api/v1/admin/folder/home",
            "/api/v1/admin/edit-user",
        ] {
            let (status, _) = post(&app, uri, &user, json!({})).await;
            assert_eq!(status, 403, "{uri}");
        }

        // edit-user message + data.user.
        let (status, body) = post(
            &app,
            "/api/v1/admin/edit-user",
            &admin,
            json!({ "id": user.id, "name": "Bobby Name", "username": "bobby" }),
        )
        .await;
        assert_eq!(status, 200, "{body}");
        assert_keys(&body["data"], &["user"]);
        assert_eq!(body["data"]["user"]["name"], json!("Bobby Name"));

        // folder membership routes keep the envelope.
        let (status, body) = post(
            &app,
            "/api/v1/admin/folder/add-user",
            &admin,
            json!({ "id": root, "user_id": user.id, "role": "viewer" }),
        )
        .await;
        assert!(status == 200 || status == 400, "add-user: {status} {body}");
        assert!(body.get("success").is_some() || body.get("message").is_some());

        // delete-user: the admin cannot be deleted; a regular user can.
        let (status, body) = post(&app, "/api/v1/admin/delete-user", &admin, json!({ "id": admin.id })).await;
        assert_eq!(status, 400);
        assert_eq!(body["success"], json!(false));
        let (status, body) = post(&app, "/api/v1/admin/delete-user", &admin, json!({ "id": user.id })).await;
        assert_eq!(status, 200, "{body}");
        assert_keys(&body["data"], &["user"]);
    });
}

// ------------------------------------------------ behaviour changes pinned

/// Pins the one deliberate change to an existing route: `POST /file/upload`
/// of a file whose name already exists in the folder now replaces the content
/// and keeps the previous bytes as a File_Version (Req 7.1, 11.9) instead of
/// storing a second, renamed file.
#[test]
fn upload_with_same_name_replaces_and_versions_the_existing_file() {
    run("same-name", async |app| {
        let admin = make_admin("admin").await;
        let root = make_root("Home").await;
        let upload = |name: &'static str, seed: u8| {
            let app = app.clone();
            let admin = admin.clone();
            async move {
                app.post("/api/v1/file/upload")
                    .acting_as(&admin)
                    .attach("files[]", Attachment::from_data(png_bytes(seed), name))
                    .form([
                        ("folder_id", root.to_string()),
                        ("type", "image".to_string()),
                        ("path", "_".to_string()),
                    ])
                    .await
            }
        };
        let first = upload("same.png", 1).await;
        assert_eq!(first.status().as_u16(), 200);
        let first_id = first.json()["data"]["files"][0]["id"].as_u64().unwrap();
        let second = upload("same.png", 2).await;
        assert_eq!(second.status().as_u16(), 200, "{}", second.text());
        let second_id = second.json()["data"]["files"][0]["id"].as_u64().unwrap();

        assert_eq!(second_id, first_id, "same name now replaces the existing file");
        let count = File::query()
            .filter(File::name.eq("same.png") & File::folder_id.eq(root))
            .count()
            .await
            .unwrap();
        assert_eq!(count, 1, "no renamed duplicate is created");
        let (_, versions) = post(&app, "/api/v1/file/versions", &admin, json!({ "id": first_id })).await;
        assert_eq!(versions["data"]["versions"].as_array().map(Vec::len), Some(1));
    });
}
