//! Property test: Shared-with-me reflects exactly the sharing graph (Req 9.4).
//!
//! Runs `POST /api/v1/shared-with-me` against an in-process SQLite database
//! migrated with the application's migrations (Postgres is not used), the same
//! approach as `share_link_manage_auth_prop.rs`.
//!
//! Each case builds a fixed forest of six folders (A > B > C, D > E, F), one file
//! per folder, and a subject user `U` plus another user `O`. The generator picks,
//! per folder and per file: `U`'s role on the folder, soft deletion, the file
//! owner, and a Share_Link (none, by `O`, by `U`, by `O` then revoked, by `O` then
//! expired). `U` is occasionally a global admin. The expected result is computed
//! from the graph as documented in `DriveViews::shared_with_me`:
//! - reachable folders: those `U` has a relation on, directly or inherited (all for an admin), not deleted;
//! - folder listed: reachable and (active Share_Link by someone else, or its
//!   parent is not itself reachable);
//! - file listed: in a reachable folder, not deleted, and (active Share_Link by
//!   someone else, or uploaded by someone else).
//!
//! Only ids created by the case are compared (an admin also sees other cases).

use std::collections::BTreeSet;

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
/// Parent index of each of the six folders (A, B, C, D, E, F).
const PARENTS: [Option<usize>; 6] = [None, Some(0), Some(1), None, Some(3), None];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Role {
    None,
    Viewer,
    Editor,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Link {
    None,
    ByOther,
    BySubject,
    RevokedByOther,
    ExpiredByOther,
}

#[derive(Debug, Clone)]
struct Node {
    role: Role,
    folder_deleted: bool,
    folder_link: Link,
    file_owned_by_subject: bool,
    file_deleted: bool,
    file_link: Link,
}

#[derive(Debug, Clone)]
struct Case {
    admin: bool,
    nodes: Vec<Node>,
}

fn link() -> impl Strategy<Value = Link> {
    prop_oneof![
        3 => Just(Link::None),
        2 => Just(Link::ByOther),
        2 => Just(Link::BySubject),
        1 => Just(Link::RevokedByOther),
        1 => Just(Link::ExpiredByOther),
    ]
}

fn node() -> impl Strategy<Value = Node> {
    (
        prop_oneof![
            2 => Just(Role::None),
            2 => Just(Role::Viewer),
            1 => Just(Role::Editor),
        ],
        prop_oneof![5 => Just(false), 1 => Just(true)],
        link(),
        any::<bool>(),
        prop_oneof![5 => Just(false), 1 => Just(true)],
        link(),
    )
        .prop_map(
            |(role, folder_deleted, folder_link, file_owned_by_subject, file_deleted, file_link)| Node {
                role,
                folder_deleted,
                folder_link,
                file_owned_by_subject,
                file_deleted,
                file_link,
            },
        )
}

fn case() -> impl Strategy<Value = Case> {
    (
        prop_oneof![5 => Just(false), 1 => Just(true)],
        proptest::collection::vec(node(), PARENTS.len()),
    )
        .prop_map(|(admin, nodes)| Case { admin, nodes })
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/shared-with-me");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "shared-with-me-test-secret-0123456789"),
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

/// Creates the link described by `link` on `(kind, id)`; returns whether the
/// subject's view should count it as an active link made by someone else.
async fn make_link(link: Link, kind: ShareableKind, id: u64, subject: u64, other: u64) -> Result<bool, String> {
    let creator = match link {
        Link::None => return Ok(false),
        Link::BySubject => subject,
        _ => other,
    };
    let created = ShareLinkService::create(creator, kind, id, "viewer", None, false)
        .await
        .map_err(|e| format!("create link: {e:?}"))?;
    let link_id = created.link.id;
    match link {
        Link::RevokedByOther => {
            ShareLinkService::revoke(link_id).await.map_err(|e| format!("{e:?}"))?;
        }
        Link::ExpiredByOther => {
            db::query!("UPDATE share_links SET expires_at = datetime('now', '-1 day') WHERE id = {link_id}")
                .update()
                .await
                .map_err(|e| format!("{e:?}"))?;
        }
        _ => {}
    }
    Ok(link == Link::ByOther)
}

/// `U` has a relation on the folder or inherits one; a folder without a parent passes nothing down.
fn holds_relation(c: &Case, i: usize) -> bool {
    c.nodes[i].role != Role::None || PARENTS[i].is_some_and(|p| PARENTS[p].is_some() && holds_relation(c, p))
}

async fn check_case(app: &Application, c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let tag = uuid::Uuid::new_v4();
    let subject = insert_user().await.map_err(e)?;
    let other = insert_user().await.map_err(e)?;
    if c.admin {
        permissions::assign_role(subject.id, "admin").await.map_err(e)?;
    }

    let mut folder_ids: Vec<u64> = Vec::new();
    let mut file_ids: Vec<u64> = Vec::new();
    let mut folder_active_link: Vec<bool> = Vec::new();
    let mut file_active_link: Vec<bool> = Vec::new();
    for (i, node) in c.nodes.iter().enumerate() {
        let parent = PARENTS[i].map(|p| folder_ids[p]);
        let folder = insert_folder(&format!("f{i}-{tag}"), parent).await.map_err(e)?;
        folder_ids.push(folder);
        let owner = if node.file_owned_by_subject {
            subject.id
        } else {
            other.id
        };
        let file = insert_file(&format!("file{i}-{tag}"), folder, owner).await.map_err(e)?;
        file_ids.push(file);
        match node.role {
            Role::None => {}
            Role::Viewer => access_grants::add(
                access_grants::Object::Folder(folder),
                subject.id,
                access_grants::Relation::Viewer,
            )
            .await
            .map_err(e)?,
            Role::Editor => access_grants::add(
                access_grants::Object::Folder(folder),
                subject.id,
                access_grants::Relation::Editor,
            )
            .await
            .map_err(e)?,
        }
        folder_active_link
            .push(make_link(node.folder_link, ShareableKind::Folder, folder, subject.id, other.id).await?);
        file_active_link.push(make_link(node.file_link, ShareableKind::File, file, subject.id, other.id).await?);
    }
    // Soft delete after links exist (links cannot target deleted items).
    for (i, node) in c.nodes.iter().enumerate() {
        if node.folder_deleted {
            let id = folder_ids[i];
            db::query!("UPDATE folders SET deleted_at = CURRENT_TIMESTAMP WHERE id = {id}")
                .update()
                .await
                .map_err(e)?;
        }
        if node.file_deleted {
            let id = file_ids[i];
            db::query!("UPDATE files SET deleted_at = CURRENT_TIMESTAMP WHERE id = {id}")
                .update()
                .await
                .map_err(e)?;
        }
    }

    // Expected result from the sharing graph.
    let reachable: Vec<bool> = (0..c.nodes.len())
        .map(|i| !c.nodes[i].folder_deleted && (c.admin || holds_relation(c, i)))
        .collect();
    let mut expected: BTreeSet<(String, u64)> = BTreeSet::new();
    for (i, node) in c.nodes.iter().enumerate() {
        if reachable[i] {
            let parent_reachable = PARENTS[i].is_some_and(|p| reachable[p]);
            if folder_active_link[i] || !(c.admin || parent_reachable) {
                expected.insert(("folder".into(), folder_ids[i]));
            }
            if !node.file_deleted && (file_active_link[i] || !node.file_owned_by_subject) {
                expected.insert(("file".into(), file_ids[i]));
            }
        }
    }

    let response = app
        .post("/api/v1/shared-with-me")
        .acting_as(&subject)
        .json(serde_json::json!({}))
        .await;
    let status = response.status().as_u16();
    let body: serde_json::Value = response.json();
    if status != 200 {
        return Err(format!("status {status}: {body}"));
    }
    let items = body["data"]["items"]
        .as_array()
        .ok_or_else(|| format!("no items array: {body}"))?;
    let mine: BTreeSet<(String, u64)> = folder_ids
        .iter()
        .map(|id| ("folder".to_string(), *id))
        .chain(file_ids.iter().map(|id| ("file".to_string(), *id)))
        .collect();
    let mut actual: BTreeSet<(String, u64)> = BTreeSet::new();
    for item in items {
        let key = (
            item["item_type"].as_str().unwrap_or_default().to_string(),
            item["id"].as_u64().unwrap_or_default(),
        );
        if mine.contains(&key) && !actual.insert(key.clone()) {
            return Err(format!("duplicate item {key:?}"));
        }
        if !c.admin && !mine.contains(&key) {
            return Err(format!("item outside the sharing graph: {key:?}"));
        }
    }
    if actual != expected {
        return Err(format!(
            "missing {:?}, unexpected {:?}",
            expected.difference(&actual).collect::<Vec<_>>(),
            actual.difference(&expected).collect::<Vec<_>>()
        ));
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 24: Shared-with-me reflects exactly the sharing graph
#[test]
fn shared_with_me_reflects_exactly_the_sharing_graph() {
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
