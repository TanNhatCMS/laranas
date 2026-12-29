//! Thùng rác qua WebDAV (`/remote.php/dav/trashbin/{user}`, docs/spec-nextcloud-compat.md
//! NC-13): liệt kê theo quyền `delete` trên cha, khôi phục tại chỗ và về gốc `Home`, xóa vĩnh
//! viễn đúng `delete-permanently`, dọn cả thùng rác.
mod support;

use app::models::{File, Folder, User};
use app::services::nextcloud::app_tokens::AppTokenService;
use base64::Engine as _;
use laravel::http::Method;
use laravel::model::create;
use laravel::storage;
use laravel::testing::{TestRequest, prelude::*};
use serde_json::json;

const UA: &str = "Mozilla/5.0 (Android) Nextcloud-android/35.2.0 Alpha 51";
const DAV: &str = "/remote.php/dav";

fn basic(login: &str, password: &str) -> String {
    let credentials = format!("{login}:{password}");
    format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(credentials)
    )
}

/// Request với method bất kỳ — test client chỉ có sẵn các method HTTP chuẩn.
fn dav(app: &Application, method: &str, uri: impl AsRef<str>) -> TestRequest {
    app.request(Method::from_bytes(method.as_bytes()).expect("HTTP method"), uri)
}

async fn issue(user: &User) -> laravel::Result<String> {
    Ok(AppTokenService::issue(user, UA).await?.password)
}

/// `Authorization: Basic` của một app password mới cho `user`.
async fn auth_of(user: &User) -> laravel::Result<String> {
    Ok(basic(&user.username, &issue(user).await?))
}

async fn file(parent: &Folder, author: &User, name: &str, size: i64) -> laravel::Result<File> {
    create!(File {
        name: Some(name.to_string()),
        path: Some(format!("files/{name}")),
        file_type: "document".to_string(),
        size,
        folder_id: parent.id,
        user_id: author.id,
    })
    .await
}

fn propfind(app: &Application, auth: &str, uri: impl AsRef<str>, depth: &str) -> TestRequest {
    dav(app, "PROPFIND", uri)
        .header("authorization", auth)
        .header("depth", depth)
}

/// Giây xóa của một mục đã soft-delete (đọc lại từ DB) — dùng để dựng đúng tên href
/// `{tên}.d{giây xóa}` của thùng rác.
async fn trashed_seconds(table: &str, id: u64) -> laravel::Result<i64> {
    let deleted_at = match table {
        "files" => {
            File::find_with_trashed(id)
                .await?
                .expect("hàng còn ở thùng rác")
                .deleted_at
        }
        _ => {
            Folder::find_with_trashed(id)
                .await?
                .expect("hàng còn ở thùng rác")
                .deleted_at
        }
    };
    Ok(deleted_at.expect("đã xóa mềm").as_second())
}

/// Vị trí của `needle` trong thân phản hồi; `usize::MAX` khi không có, để so thứ tự.
fn at(body: &str, needle: &str) -> usize {
    body.find(needle).unwrap_or(usize::MAX)
}

/// URI dưới `trashbin/{user}`: `tail` rỗng là gốc, `"trash"` là thùng rác, `"trash/{tên}"`
/// là một mục.
fn trash_uri(user: &str, tail: &str) -> String {
    format!("{DAV}/trashbin/{user}/{tail}")
}

#[laravel::test]
async fn trash_lists_items_the_user_may_delete(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let docs = Folder::factory()
        .child_of(&home)
        .state(|f, _| f.name("Docs"))
        .create()
        .await?;
    let mut note = file(&docs, &admin, "note.txt", 7).await?;
    note.soft_delete().await?;
    let mut old = Folder::factory()
        .child_of(&home)
        .state(|f, _| f.name("Old"))
        .create()
        .await?;
    old.soft_delete().await?;
    // Con của thư mục đã vào thùng rác không liệt kê riêng: khôi phục `Old` là khôi phục cả cây.
    let mut inner = file(&old, &admin, "inner.txt", 3).await?;
    inner.soft_delete().await?;
    let auth = auth_of(&admin).await?;

    let note_name = format!("note.txt.d{}", trashed_seconds("files", note.id).await?);
    let old_name = format!("Old.d{}", trashed_seconds("folders", old.id).await?);
    let note_seconds = trashed_seconds("files", note.id).await?;
    let res = propfind(&app, &auth, trash_uri(&admin.username, "trash"), "1").await;
    res.assert_status(207);
    let body = res.text();
    // Collection `trash` đứng đầu, rồi các mục.
    assert!(body.contains(&format!(
        "<d:href>http://localhost{DAV}/trashbin/{}/trash/</d:href>",
        admin.username
    )));
    assert!(
        body.contains(&format!(
            "<d:href>http://localhost{DAV}/trashbin/{}/trash/{}</d:href>",
            admin.username, note_name
        )),
        "{body}"
    );
    assert!(
        body.contains("<nc:trashbin-filename>note.txt</nc:trashbin-filename>"),
        "{body}"
    );
    assert!(
        body.contains("<nc:trashbin-filename>Old</nc:trashbin-filename>"),
        "{body}"
    );
    assert!(
        body.contains(&format!(
            "<nc:trashbin-deletion-time>{note_seconds}</nc:trashbin-deletion-time>"
        )),
        "{body}"
    );
    assert!(
        body.contains("<nc:trashbin-original-location>Docs</nc:trashbin-original-location>"),
        "{body}"
    );
    assert!(body.contains("<oc:permissions>GD</oc:permissions>"), "{body}");
    assert!(body.contains("<d:getcontentlength>7</d:getcontentlength>"), "{body}");
    // Thư mục trong thùng rác là collection; con của nó không liệt kê riêng.
    assert!(
        body.contains(&format!(
            "<d:href>http://localhost{DAV}/trashbin/{}/trash/{}/</d:href>",
            admin.username, old_name
        )),
        "{body}"
    );
    assert_eq!(at(&body, "inner.txt"), usize::MAX, "{body}");
    Ok(())
}

#[laravel::test]
async fn trash_hides_items_the_user_cannot_delete(app: Application) -> laravel::Result<()> {
    let home = support::root_folder().await?;
    let owner = User::factory().create().await?;
    let shared = Folder::factory()
        .child_of(&home)
        .state(|f, _| f.name("Shared"))
        .authored(&owner)
        .create()
        .await?;
    let mut note = file(&shared, &owner, "note.txt", 2).await?;
    note.soft_delete().await?;
    let viewer = User::factory().create().await?;
    let keeper = User::factory().create().await?;
    shared.assign_roles_to_user(&viewer, "viewer").await?;
    shared.assign_roles_to_user(&keeper, "admin").await?;

    // Viewer chỉ đọc (không có `delete`): thùng rác của họ rỗng.
    let auth = auth_of(&viewer).await?;
    let body = propfind(&app, &auth, trash_uri(&viewer.username, "trash"), "1")
        .await
        .text();
    assert_eq!(
        body.matches("<d:response>").count(),
        1,
        "chỉ có collection trash: {body}"
    );
    // Folder admin của `Shared` thấy mục của mình; người ngoài không thấy gì.
    let auth = auth_of(&keeper).await?;
    let body = propfind(&app, &auth, trash_uri(&keeper.username, "trash"), "1")
        .await
        .text();
    assert!(
        body.contains("<nc:trashbin-filename>note.txt</nc:trashbin-filename>"),
        "{body}"
    );
    let stranger = User::factory().create().await?;
    let auth = auth_of(&stranger).await?;
    let body = propfind(&app, &auth, trash_uri(&stranger.username, "trash"), "1")
        .await
        .text();
    assert_eq!(body.matches("<d:response>").count(), 1, "{body}");
    Ok(())
}

#[laravel::test]
async fn restore_puts_a_file_back_where_it_was(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let docs = Folder::factory()
        .child_of(&home)
        .state(|f, _| f.name("Docs"))
        .create()
        .await?;
    let mut note = file(&docs, &admin, "note.txt", 7).await?;
    note.soft_delete().await?;
    let version_before = note.version;
    let auth = auth_of(&admin).await?;
    let name = format!("note.txt.d{}", trashed_seconds("files", note.id).await?);

    // Mục depth 0 đọc được trước khi khôi phục.
    propfind(&app, &auth, trash_uri(&admin.username, &format!("trash/{name}")), "0")
        .await
        .assert_status(207);
    dav(&app, "MOVE", trash_uri(&admin.username, &format!("trash/{name}")))
        .header("authorization", &auth)
        .header(
            "destination",
            format!("http://localhost{DAV}/trashbin/{}/restore/note.txt", admin.username),
        )
        .await
        .assert_status(201);

    let restored = File::find_alive(note.id).await?.expect("file sống lại");
    assert_eq!(restored.folder_id, docs.id);
    assert_eq!(restored.version, version_before + 1);
    app.assert_database_has(
        "activity_log",
        json!({ "description": "restored", "subject_id": note.id.to_string() }),
    )
    .await;
    app.assert_database_has(
        "changes",
        json!({ "item_type": "file", "item_id": note.id, "action": "restored" }),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn restore_moves_to_home_when_the_parent_is_gone(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let mut folder = Folder::factory()
        .child_of(&home)
        .state(|f, _| f.name("Gone"))
        .create()
        .await?;
    let mut kept = file(&folder, &admin, "kept.txt", 4).await?;
    let mut subtree = Folder::factory()
        .child_of(&home)
        .state(|f, _| f.name("Subtree"))
        .create()
        .await?;
    let mut child = file(&subtree, &admin, "child.txt", 2).await?;
    // Cha vào thùng rác kéo theo con (như `delete_children` của web).
    folder.soft_delete().await?;
    kept.soft_delete().await?;
    subtree.soft_delete().await?;
    child.soft_delete().await?;
    let auth = auth_of(&admin).await?;

    // Khôi phục FILE có cha đã mất: về gốc `Home`, tên giữ nguyên.
    let kept_name = format!("kept.txt.d{}", trashed_seconds("files", kept.id).await?);
    dav(&app, "MOVE", trash_uri(&admin.username, &format!("trash/{kept_name}")))
        .header("authorization", &auth)
        .await
        .assert_status(201);
    let restored = File::find_alive(kept.id).await?.expect("file sống lại");
    assert_eq!(restored.folder_id, home.id);
    assert_eq!(restored.name.as_deref(), Some("kept.txt"));

    // Khôi phục FOLDER có cha đã mất: cả cây về `Home`.
    let subtree_name = format!("Subtree.d{}", trashed_seconds("folders", subtree.id).await?);
    dav(
        &app,
        "MOVE",
        trash_uri(&admin.username, &format!("trash/{subtree_name}")),
    )
    .header("authorization", &auth)
    .await
    .assert_status(201);
    let moved = Folder::find_alive(subtree.id).await?.expect("folder sống lại");
    assert_eq!(moved.folder_id, Some(home.id));
    let child_back = File::find_alive(child.id).await?.expect("con sống lại cùng cây");
    assert_eq!(child_back.folder_id, moved.id);
    Ok(())
}

#[laravel::test]
async fn restore_to_home_picks_a_free_name_when_taken(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    // `Home` đã có một `kept.txt` sống: mục khôi phục về `Home` phải đổi tên.
    create!(File {
        name: Some("kept.txt".to_string()),
        path: Some("files/kept.txt".to_string()),
        file_type: "document".to_string(),
        size: 1,
        folder_id: home.id,
        user_id: admin.id,
    })
    .await?;
    let mut folder = Folder::factory()
        .child_of(&home)
        .state(|f, _| f.name("Elsewhere"))
        .create()
        .await?;
    let mut kept = file(&folder, &admin, "kept.txt", 4).await?;
    folder.soft_delete().await?;
    kept.soft_delete().await?;
    let auth = auth_of(&admin).await?;

    let name = format!("kept.txt.d{}", trashed_seconds("files", kept.id).await?);
    dav(&app, "MOVE", trash_uri(&admin.username, &format!("trash/{name}")))
        .header("authorization", &auth)
        .await
        .assert_status(201);
    let restored = File::find_alive(kept.id).await?.expect("file sống lại");
    assert_eq!(restored.folder_id, home.id);
    assert_eq!(restored.name.as_deref(), Some("kept.txt (2)"));
    // Cả hai cùng sống, không ai mất tên.
    assert!(File::query().filter(File::folder_id.eq(home.id)).count().await? >= 2);
    Ok(())
}

#[laravel::test]
async fn delete_permanently_removes_the_row_and_the_object(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let mut note = file(&home, &admin, "note.txt", 7).await?;
    support::put_content(&note, b"payload").await?;
    note.soft_delete().await?;
    let mut folder = Folder::factory()
        .child_of(&home)
        .state(|f, _| f.name("Docs"))
        .create()
        .await?;
    let mut child = file(&folder, &admin, "child.txt", 3).await?;
    support::put_content(&child, b"abc").await?;
    folder.soft_delete().await?;
    child.soft_delete().await?;
    let auth = auth_of(&admin).await?;

    // Xóa vĩnh viễn FILE: hàng, object, phiên bản và quota đều dọn sạch.
    let name = format!("note.txt.d{}", trashed_seconds("files", note.id).await?);
    dav(&app, "DELETE", trash_uri(&admin.username, &format!("trash/{name}")))
        .header("authorization", &auth)
        .await
        .assert_no_content();
    app.assert_database_missing("files", json!({ "id": note.id })).await;
    assert!(!storage::exists("files/note.txt").await?);
    // Quota của file được giải phóng; con của `Docs` vẫn trong thùng rác nên vẫn tính used.
    let usage = app::services::quota::QuotaService::usage(admin.id).await?;
    assert_eq!(usage.used_bytes, 3);
    app.assert_database_has(
        "activity_log",
        json!({ "description": "deleted", "subject_id": note.id.to_string() }),
    )
    .await;
    app.assert_database_has(
        "changes",
        json!({ "item_type": "file", "item_id": note.id, "action": "deleted" }),
    )
    .await;

    // Xóa vĩnh viễn FOLDER: cả cây con và object của con cũng biến mất.
    let folder_name = format!("Docs.d{}", trashed_seconds("folders", folder.id).await?);
    dav(
        &app,
        "DELETE",
        trash_uri(&admin.username, &format!("trash/{folder_name}")),
    )
    .header("authorization", &auth)
    .await
    .assert_no_content();
    app.assert_database_missing("folders", json!({ "id": folder.id })).await;
    app.assert_database_missing("files", json!({ "id": child.id })).await;
    assert!(!storage::exists("files/child.txt").await?);
    let usage = app::services::quota::QuotaService::usage(admin.id).await?;
    assert_eq!(usage.used_bytes, 0);
    Ok(())
}

#[laravel::test]
async fn delete_all_empties_the_trash(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let mut first = file(&home, &admin, "a.txt", 1).await?;
    let mut second = file(&home, &admin, "b.txt", 2).await?;
    let mut folder = Folder::factory()
        .child_of(&home)
        .state(|f, _| f.name("Docs"))
        .create()
        .await?;
    first.soft_delete().await?;
    second.soft_delete().await?;
    folder.soft_delete().await?;
    let auth = auth_of(&admin).await?;

    dav(&app, "DELETE", trash_uri(&admin.username, "trash"))
        .header("authorization", &auth)
        .await
        .assert_no_content();
    assert_eq!(File::query().filter(File::deleted_at.is_not_null()).count().await?, 0);
    assert_eq!(
        Folder::query().filter(Folder::deleted_at.is_not_null()).count().await?,
        0
    );
    // Dọn xong thì danh sách rỗng, chỉ còn collection.
    let body = propfind(&app, &auth, trash_uri(&admin.username, "trash"), "1")
        .await
        .text();
    assert_eq!(body.matches("<d:response>").count(), 1, "{body}");
    Ok(())
}

#[laravel::test]
async fn duplicate_trash_names_get_unique_suffixes(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let docs = Folder::factory()
        .child_of(&home)
        .state(|f, _| f.name("Docs"))
        .create()
        .await?;
    let more = Folder::factory()
        .child_of(&home)
        .state(|f, _| f.name("More"))
        .create()
        .await?;
    let mut first = file(&docs, &admin, "dup.txt", 1).await?;
    let mut second = file(&more, &admin, "dup.txt", 2).await?;
    app.freeze_time();
    first.soft_delete().await?;
    second.soft_delete().await?;
    let auth = auth_of(&admin).await?;

    // Cùng tên, cùng giây xóa: cả hai mang `-{id}` để client gọi lại được đúng mục.
    let seconds = trashed_seconds("files", first.id).await?;
    assert_eq!(
        trashed_seconds("files", second.id).await?,
        seconds,
        "freeze_time giữ cùng giây xóa"
    );
    let first_name = format!("dup.txt.d{seconds}-{}", first.id);
    let second_name = format!("dup.txt.d{seconds}-{}", second.id);
    let body = propfind(&app, &auth, trash_uri(&admin.username, "trash"), "1")
        .await
        .text();
    assert!(
        body.contains(&format!("trashbin/{}/trash/{}", admin.username, first_name)),
        "{body}"
    );
    assert!(
        body.contains(&format!("trashbin/{}/trash/{}", admin.username, second_name)),
        "{body}"
    );

    // Gọi đúng href thì khôi phục đúng mục: bản trong `More` về lại `More`.
    dav(
        &app,
        "MOVE",
        trash_uri(&admin.username, &format!("trash/{second_name}")),
    )
    .header("authorization", &auth)
    .await
    .assert_status(201);
    let restored = File::find_alive(second.id).await?.expect("bản thứ hai sống lại");
    assert_eq!(restored.folder_id, more.id);
    assert!(
        File::find_alive(first.id).await?.is_none(),
        "bản thứ nhất vẫn nằm trong thùng rác"
    );
    Ok(())
}

#[laravel::test]
async fn a_trash_item_outside_the_visible_set_is_404(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let docs = Folder::factory()
        .child_of(&home)
        .state(|f, _| f.name("Docs"))
        .create()
        .await?;
    let mut note = file(&docs, &admin, "note.txt", 3).await?;
    note.soft_delete().await?;
    let stranger = User::factory().create().await?;
    let auth = auth_of(&stranger).await?;
    let name = format!("note.txt.d{}", trashed_seconds("files", note.id).await?);

    // Mục của người khác: 404, không lộ sự tồn tại; tên lạ cũng vậy.
    for uri in [
        trash_uri(&stranger.username, &format!("trash/{name}")),
        trash_uri(&stranger.username, "trash/junk"),
        trash_uri(&stranger.username, "trash/note.txt.d9999999999"),
    ] {
        propfind(&app, &auth, &uri, "0").await.assert_not_found();
        dav(&app, "MOVE", &uri)
            .header("authorization", &auth)
            .await
            .assert_not_found();
        dav(&app, "DELETE", &uri)
            .header("authorization", &auth)
            .await
            .assert_not_found();
    }
    // Method không hỗ trợ ở địa chỉ hợp lệ là 405.
    let own = trash_uri(&admin.username, &format!("trash/{name}"));
    let auth = auth_of(&admin).await?;
    dav(&app, "PUT", &own)
        .header("authorization", &auth)
        .body(b"x".to_vec())
        .await
        .assert_status(405);
    Ok(())
}
