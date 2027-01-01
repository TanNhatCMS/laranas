//! Property test: only owners and folder admins can manage Share_Links (Req 6.7).
//!
//! Runs the real `ShareLinkService::can_manage` and the authenticated handlers
//! (`POST /api/v1/share-links/{create,list,revoke}`) against an in-process
//! SQLite database migrated with the application's migrations, the same
//! approach as `share_link_invalid_prop.rs`. Postgres is not used.
//!
//! Each case builds a parent folder, a sub folder and a file (owned by `owner`),
//! then picks an actor: the file owner, a global admin, an admin of the folder
//! (or of the file's parent folder), or an unauthorized user (no role, a
//! non-admin folder role, or admin of an unrelated folder). Unauthorized actors
//! must get HTTP 403 on create, list and revoke and must not change any state;
//! authorized actors must not get 403.

use app::models::User;
use app::services::access_grants;
use app::services::permissions;
use app::services::share_links::{ShareLinkService, ShareableKind};
use laravel::db;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Actor {
    /// Owns the file (authorized for file targets only).
    Owner,
    GlobalAdmin,
    /// `Folder.{id}.admin` on the target folder, or on the file's parent folder.
    FolderAdmin,
    /// No roles at all.
    Nobody,
    /// Non-admin role on the target folder (`Folder.{id}.editor`).
    FolderNonAdminRole,
    /// `Folder.{other}.admin` for an unrelated folder.
    OtherFolderAdmin,
}

#[derive(Debug, Clone)]
struct Case {
    actor: Actor,
    folder_target: bool,
    role_editor: bool,
    block_download: bool,
}

fn case() -> impl Strategy<Value = Case> {
    (
        prop_oneof![
            Just(Actor::Owner),
            Just(Actor::GlobalAdmin),
            Just(Actor::FolderAdmin),
            Just(Actor::Nobody),
            Just(Actor::FolderNonAdminRole),
            Just(Actor::OtherFolderAdmin),
        ],
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(|(actor, folder_target, role_editor, block_download)| Case {
            actor,
            folder_target,
            role_editor,
            block_download,
        })
}

fn cases() -> Vec<Case> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = case();
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/share-link-manage-auth");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "share-link-manage-auth-test-secret-0123456789"),
        ])
        .create()
}

async fn insert_user() -> laravel::Result<User> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Share', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<u64>()
        .await?
        .expect("user id");
    Ok(User::find(id).await?.expect("user"))
}

async fn insert_folder(name: &str, parent: Option<u64>) -> laravel::Result<u64> {
    db::query!(
        "INSERT INTO folders (name, folder_id, created_at, updated_at) \
         VALUES ({name}, {parent}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM folders WHERE name = {name}")
        .scalar::<u64>()
        .await?
        .expect("folder id"))
}

async fn insert_file(name: &str, folder_id: u64, user_id: u64) -> laravel::Result<u64> {
    db::query!(
        "INSERT INTO files (name, path, type, size, folder_id, user_id, created_at, updated_at) \
         VALUES ({name}, 'p', 'file', '10', {folder_id}, {user_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM files WHERE name = {name}")
        .scalar::<u64>()
        .await?
        .expect("file id"))
}

async fn post(app: &Application, uri: &str, actor: &User, body: serde_json::Value) -> (u16, serde_json::Value) {
    let response = app.post(uri).acting_as(actor).json(body).await;
    let status = response.status().as_u16();
    (status, response.json())
}

async fn link_count(shareable_id: u64, kind: ShareableKind) -> Result<i64, String> {
    let kind = kind.as_str();
    db::query!("SELECT COUNT(*) FROM share_links WHERE shareable_type = {kind} AND shareable_id = {shareable_id}")
        .scalar::<i64>()
        .await
        .map_err(|e| format!("{e:?}"))?
        .ok_or_else(|| "no count".to_string())
}

async fn check_case(app: &Application, c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let tag = uuid::Uuid::new_v4();
    let owner = insert_user().await.map_err(e)?;
    let actor = if c.actor == Actor::Owner {
        owner.clone()
    } else {
        insert_user().await.map_err(e)?
    };

    let parent = insert_folder(&format!("parent-{tag}"), None).await.map_err(e)?;
    let sub = insert_folder(&format!("sub-{tag}"), Some(parent)).await.map_err(e)?;
    let unrelated = insert_folder(&format!("other-{tag}"), None).await.map_err(e)?;
    let file = insert_file(&format!("file-{tag}"), sub, owner.id).await.map_err(e)?;

    let (kind, target) = if c.folder_target {
        (ShareableKind::Folder, sub)
    } else {
        (ShareableKind::File, file)
    };

    match c.actor {
        Actor::Owner | Actor::Nobody => {}
        Actor::GlobalAdmin => permissions::assign_role(actor.id, "admin").await.map_err(e)?,
        // The file's parent folder is `sub`, which is also the folder target.
        Actor::FolderAdmin => access_grants::add(
            access_grants::Object::Folder(sub),
            actor.id,
            access_grants::Relation::Admin,
        )
        .await
        .map_err(e)?,
        Actor::FolderNonAdminRole => access_grants::add(
            access_grants::Object::Folder(sub),
            actor.id,
            access_grants::Relation::Editor,
        )
        .await
        .map_err(e)?,
        Actor::OtherFolderAdmin => access_grants::add(
            access_grants::Object::Folder(unrelated),
            actor.id,
            access_grants::Relation::Admin,
        )
        .await
        .map_err(e)?,
    }

    let authorized = match c.actor {
        Actor::GlobalAdmin | Actor::FolderAdmin => true,
        Actor::Owner => !c.folder_target,
        _ => false,
    };

    let service = ShareLinkService::can_manage(actor.id, kind, target).await.map_err(e)?;
    if service != authorized {
        return Err(format!("can_manage returned {service}, expected {authorized}"));
    }

    // An existing link made by the owner's side, to attempt to list/revoke.
    let existing = ShareLinkService::create(owner.id, kind, target, "viewer", None, false)
        .await
        .map_err(|err| format!("seed link: {err:?}"))?;

    let role = if c.role_editor { "editor" } else { "viewer" };
    let before = link_count(target, kind).await?;
    let create_body = serde_json::json!({
        "shareable_type": kind.as_str(),
        "shareable_id": target,
        "role": role,
        "block_download": c.block_download,
    });
    let target_body = serde_json::json!({ "shareable_type": kind.as_str(), "shareable_id": target });

    let (create_status, create_json) = post(app, "/api/v1/share-links/create", &actor, create_body).await;
    let (list_status, list_json) = post(app, "/api/v1/share-links/list", &actor, target_body).await;
    let (revoke_status, revoke_json) = post(
        app,
        "/api/v1/share-links/revoke",
        &actor,
        serde_json::json!({ "id": existing.link.id }),
    )
    .await;

    if authorized {
        for (name, status, json) in [
            ("create", create_status, &create_json),
            ("list", list_status, &list_json),
            ("revoke", revoke_status, &revoke_json),
        ] {
            if status == 403 {
                return Err(format!("authorized {:?} got 403 on {name}: {json}", c.actor));
            }
        }
        return Ok(());
    }

    for (name, status, json) in [
        ("create", create_status, &create_json),
        ("list", list_status, &list_json),
        ("revoke", revoke_status, &revoke_json),
    ] {
        if status != 403 {
            return Err(format!("{:?} {name}: status {status}, expected 403 ({json})", c.actor));
        }
    }
    // No data leaked and no state changed.
    let text = list_json.to_string();
    if text.contains(&existing.link.token_hash) || text.contains(&existing.token) {
        return Err(format!("list 403 body leaks link data: {text}"));
    }
    if link_count(target, kind).await? != before {
        return Err("a 403 create still stored a link".into());
    }
    let stored = ShareLinkService::find(existing.link.id)
        .await
        .map_err(e)?
        .ok_or("seed link vanished")?;
    if stored.revoked_at.is_some() {
        return Err("a 403 revoke still revoked the link".into());
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 8: Only owners and folder admins can manage Share_Links
#[test]
fn only_owners_and_folder_admins_can_manage_share_links() {
    let cases = cases();
    let app = application();
    let handle = app.clone();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            for (n, c) in cases.iter().enumerate() {
                if let Err(message) = check_case(&handle, c).await {
                    panic!("case {n} failed: {message}\ncase: {c:#?}");
                }
            }
        }));
}
