//! Quyền theo quan hệ trên thư mục và tệp: kế thừa, giới hạn truy cập, chia sẻ từng tệp, thời hạn.
mod support;

use app::jobs::run_access_expiry;
use app::models::{File, Folder, User};
use app::services::access_grants::{self, Object, Relation};
use app::services::quota::QuotaService;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::{SignedDuration, Timestamp};
use serde_json::Value;

/// `Home / project / inner`, `project` do `owner` tạo, và một tệp trong `inner`.
struct Tree {
    owner: User,
    home: Folder,
    project: Folder,
    inner: Folder,
    file: File,
}

async fn tree() -> laravel::Result<Tree> {
    let owner = User::factory().member().create().await?;
    let home = support::root_folder().await?;
    let project = Folder::factory().child_of(&home).authored(&owner).create().await?;
    let inner = Folder::factory().child_of(&project).create().await?;
    let file = File::factory()
        .for_(File::folder, &inner)
        .for_(File::user, &owner)
        .create()
        .await?;
    Ok(Tree {
        owner,
        home,
        project,
        inner,
        file,
    })
}

async fn member() -> laravel::Result<User> {
    User::factory().member().create().await
}

async fn call(app: &Application, action: &str, actor: &User, body: Value) -> TestResponse {
    app.post(format!("/api/v1/access/{action}"))
        .acting_as(actor)
        .json(body)
        .await
}

fn on_folder(folder: &Folder) -> Value {
    json!({ "shareable_type": "folder", "shareable_id": folder.id })
}

fn on_file(file: &File) -> Value {
    json!({ "shareable_type": "file", "shareable_id": file.id })
}

fn with(mut target: Value, extra: Value) -> Value {
    for (key, value) in extra.as_object().expect("object") {
        target[key] = value.clone();
    }
    target
}

async fn relation(user: &User, folder: &Folder) -> laravel::Result<Option<Relation>> {
    access_grants::folder_relation(user.id, folder.id).await
}

async fn opens_folder(app: &Application, user: &User, folder: &Folder) -> bool {
    app.post("/api/v1/folders")
        .acting_as(user)
        .json(json!({ "id": folder.id }))
        .await
        .status()
        .is_success()
}

async fn sees_versions(app: &Application, user: &User, file: &File) -> bool {
    app.post("/api/v1/file/versions")
        .acting_as(user)
        .json(json!({ "id": file.id }))
        .await
        .status()
        .is_success()
}

fn from_now(hours: i64) -> Timestamp {
    Timestamp::from(laravel::now()) + SignedDuration::from_hours(hours)
}

#[laravel::test]
async fn a_folder_share_reaches_everything_below_it(app: Application) -> laravel::Result<()> {
    let t = tree().await?;
    let guest = member().await?;
    assert!(!opens_folder(&app, &guest, &t.inner).await);
    assert!(!sees_versions(&app, &guest, &t.file).await);

    call(
        &app,
        "grant",
        &t.owner,
        with(
            on_folder(&t.project),
            json!({ "user_id": guest.id, "relation": "viewer" }),
        ),
    )
    .await
    .assert_ok();

    // Một dòng duy nhất, kể cả thư mục tạo sau đó cũng theo.
    app.assert_database_count("access_grants", 2).await;
    let later = Folder::factory().child_of(&t.inner).create().await?;
    for folder in [&t.project, &t.inner, &later] {
        assert_eq!(relation(&guest, folder).await?, Some(Relation::Viewer));
        assert!(opens_folder(&app, &guest, folder).await);
    }
    assert!(sees_versions(&app, &guest, &t.file).await);
    assert_eq!(relation(&guest, &t.home).await?, None);

    let shown = call(&app, "show", &t.owner, on_folder(&t.inner)).await;
    shown.assert_ok();
    let members = shown.json()["data"]["members"].clone();
    let row = members
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["user"]["id"] == json!(guest.id))
        .cloned()
        .expect("guest");
    assert_eq!(row["direct"], Value::Null);
    assert_eq!(row["inherited"]["folder_id"], json!(t.project.id));

    // Gỡ ở thư mục con thì không có gì để gỡ; gỡ ở nơi chia sẻ thì mất hết.
    call(
        &app,
        "revoke",
        &t.owner,
        with(on_folder(&t.inner), json!({ "user_id": guest.id })),
    )
    .await
    .assert_bad_request();
    call(
        &app,
        "revoke",
        &t.owner,
        with(on_folder(&t.project), json!({ "user_id": guest.id })),
    )
    .await
    .assert_ok();
    assert_eq!(relation(&guest, &later).await?, None);
    assert!(!sees_versions(&app, &guest, &t.file).await);
    Ok(())
}

#[laravel::test]
async fn a_restricted_folder_only_lets_in_its_own_people_and_parent_admins(app: Application) -> laravel::Result<()> {
    let t = tree().await?;
    let (outer, invited) = (member().await?, member().await?);
    access_grants::add(Object::Folder(t.project.id), outer.id, Relation::Editor).await?;
    access_grants::add(Object::Folder(t.inner.id), invited.id, Relation::Viewer).await?;

    let restrict = |on: bool, folder: u64| json!({ "shareable_id": folder, "restricted": on });
    call(&app, "restrict", &outer, restrict(true, t.inner.id))
        .await
        .assert_forbidden();
    let response = call(&app, "restrict", &t.owner, restrict(true, t.inner.id)).await;
    response.assert_ok();
    assert_eq!(response.json()["data"]["restricted"], json!(true));

    let below = Folder::factory().child_of(&t.inner).create().await?;
    for folder in [&t.inner, &below] {
        assert_eq!(relation(&outer, folder).await?, None);
        assert_eq!(relation(&invited, folder).await?, Some(Relation::Viewer));
        assert_eq!(relation(&t.owner, folder).await?, Some(Relation::Admin));
        // Bản tra theo người và bản tra theo thư mục phải khớp nhau.
        for user in [&outer, &invited, &t.owner] {
            assert_eq!(
                access_grants::folder_relations(user.id).await?.get(&folder.id).copied(),
                relation(user, folder).await?
            );
        }
    }
    assert_eq!(relation(&outer, &t.project).await?, Some(Relation::Editor));
    assert!(!sees_versions(&app, &outer, &t.file).await);

    call(&app, "restrict", &t.owner, restrict(false, t.inner.id))
        .await
        .assert_ok();
    assert_eq!(relation(&outer, &below).await?, Some(Relation::Editor));

    // Thư mục ngay dưới Home không kế thừa gì.
    call(&app, "restrict", &t.owner, restrict(true, t.project.id))
        .await
        .assert_bad_request();
    Ok(())
}

#[laravel::test]
async fn a_single_file_can_be_shared(app: Application) -> laravel::Result<()> {
    let t = tree().await?;
    let guest = member().await?;
    let sibling = File::factory()
        .for_(File::folder, &t.inner)
        .for_(File::user, &t.owner)
        .create()
        .await?;

    call(
        &app,
        "grant",
        &t.owner,
        with(on_file(&t.file), json!({ "user_id": guest.id, "relation": "admin" })),
    )
    .await
    .assert_bad_request();
    call(
        &app,
        "grant",
        &t.owner,
        with(on_file(&t.file), json!({ "user_id": guest.id, "relation": "viewer" })),
    )
    .await
    .assert_ok();

    assert!(sees_versions(&app, &guest, &t.file).await);
    assert!(!sees_versions(&app, &guest, &sibling).await);
    assert!(!opens_folder(&app, &guest, &t.inner).await);

    let shared = app
        .post("/api/v1/shared-with-me")
        .acting_as(&guest)
        .json(json!({}))
        .await;
    shared.assert_ok();
    let text = shared.json().to_string();
    assert!(text.contains(t.file.name.as_deref().unwrap()), "{text}");
    assert!(
        !text.contains(&t.inner.name),
        "không lộ tên thư mục chứa tệp cho người không vào được: {text}"
    );

    let rename = |name: &str| json!({ "id": t.file.id, "name": name });
    app.post("/api/v1/file/update")
        .acting_as(&guest)
        .json(rename("a.txt"))
        .await
        .assert_forbidden();
    access_grants::set(Object::File(t.file.id), guest.id, Relation::Editor, None, None).await?;
    app.post("/api/v1/file/update")
        .acting_as(&guest)
        .json(rename("b.txt"))
        .await
        .assert_ok();
    // Sửa được tệp không có nghĩa là chia sẻ tiếp hay xóa được.
    call(&app, "show", &guest, on_file(&t.file)).await.assert_forbidden();
    app.post("/api/v1/file/delete")
        .acting_as(&guest)
        .json(json!({ "id": t.file.id }))
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn an_expired_share_stops_at_once_and_is_cleaned_up_later(app: Application) -> laravel::Result<()> {
    let t = tree().await?;
    let guest = member().await?;
    let grant = |at: Timestamp| {
        with(
            on_folder(&t.project),
            json!({ "user_id": guest.id, "relation": "viewer", "expires_at": at }),
        )
    };
    call(&app, "grant", &t.owner, grant(from_now(-1)))
        .await
        .assert_bad_request();
    call(&app, "grant", &t.owner, grant(from_now(2))).await.assert_ok();
    assert!(opens_folder(&app, &guest, &t.inner).await);

    app.travel_to(from_now(3));
    assert!(!opens_folder(&app, &guest, &t.inner).await);
    assert!(access_grants::folder_relations(guest.id).await?.is_empty());
    let (_, removed) = run_access_expiry().await?;
    assert_eq!(removed, 1);
    app.assert_database_missing("access_grants", json!({ "user_id": guest.id }))
        .await;
    Ok(())
}

#[laravel::test]
async fn moving_a_folder_changes_what_it_inherits(_app: Application) -> laravel::Result<()> {
    let t = tree().await?;
    let (here, there) = (member().await?, member().await?);
    let target = Folder::factory().child_of(&t.home).create().await?;
    access_grants::add(Object::Folder(t.project.id), here.id, Relation::Viewer).await?;
    access_grants::add(Object::Folder(target.id), there.id, Relation::Editor).await?;

    let refused = QuotaService::move_folder_tree(t.inner.id, target.id, &t.inner.name).await?;
    assert!(refused.is_none());
    assert_eq!(relation(&here, &t.inner).await?, None);
    assert_eq!(relation(&there, &t.inner).await?, Some(Relation::Editor));
    Ok(())
}

#[laravel::test]
async fn sharing_rules_protect_admins_and_drives(app: Application) -> laravel::Result<()> {
    let t = tree().await?;
    let admin = User::factory().admin().create().await?;
    let (other, guest) = (member().await?, member().await?);
    access_grants::add(Object::Folder(t.project.id), other.id, Relation::Admin).await?;

    let set = |folder: &Folder, user: &User, relation: &str| {
        with(on_folder(folder), json!({ "user_id": user.id, "relation": relation }))
    };
    // Không tự đổi quyền mình, không hạ một admin khác; admin toàn cục thì được.
    call(&app, "grant", &t.owner, set(&t.project, &t.owner, "viewer"))
        .await
        .assert_bad_request();
    call(&app, "grant", &t.owner, set(&t.project, &other, "viewer"))
        .await
        .assert_forbidden();
    call(&app, "grant", &admin, set(&t.project, &other, "viewer"))
        .await
        .assert_ok();
    assert_eq!(relation(&other, &t.inner).await?, Some(Relation::Viewer));

    // Người xem không xem hay đổi được danh sách; người lạ không biết thư mục có tồn tại.
    for action in ["show", "grant", "revoke", "candidates"] {
        call(&app, action, &other, set(&t.project, &guest, "viewer"))
            .await
            .assert_forbidden();
    }

    let drive = support::shared_drive(&t.owner, "Phòng kế toán").await?;
    let root = Folder::find_alive(drive.root_folder_id).await?.expect("drive root");
    call(&app, "grant", &t.owner, set(&root, &guest, "viewer"))
        .await
        .assert_forbidden();
    let shown = call(&app, "show", &t.owner, on_folder(&root)).await;
    shown.assert_ok();
    assert_eq!(shown.json()["data"]["can_add"], json!(false));
    call(&app, "grant", &admin, set(&root, &guest, "viewer"))
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test]
async fn candidates_are_found_by_name_but_never_listed_wholesale(app: Application) -> laravel::Result<()> {
    let t = tree().await?;
    let person = User::factory()
        .state(|user, _| user.name("Đặng Thị Zyxmơ"))
        .create()
        .await?;
    for (q, expected) in [("zyxmo", vec![person.id]), ("  ", vec![])] {
        let response = call(
            &app,
            "candidates",
            &t.owner,
            with(on_folder(&t.project), json!({ "q": q })),
        )
        .await;
        response.assert_ok();
        let ids: Vec<u64> = response.json()["data"]["users"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|user| user["id"].as_u64())
            .collect();
        assert_eq!(ids, expected, "{q:?}");
    }
    Ok(())
}
