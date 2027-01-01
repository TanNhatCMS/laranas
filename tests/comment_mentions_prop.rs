//! Property test: mentions are recorded only for users with access (Req 12.2).
//!
//! Runs `POST /api/v1/comments/create` against an in-process SQLite database
//! migrated with the application's migrations (same approach as
//! `file_version_access_prop.rs`). Postgres is not used.
//!
//! Each case builds a folder with a file, an author with some access level and
//! a comment body holding zero or more `@username` references to users with
//! access (viewer, editor, folder admin, global admin), users without access
//! (no role, admin of an unrelated folder) and unknown usernames. References
//! may repeat. When the comment is posted, the stored mentions must be exactly
//! the distinct referenced users that exist and can access the file. When the
//! comment is not posted (author without access, or empty body), no comment and
//! no mention row may appear.

use app::models::User;
use app::services::access_grants;
use app::services::permissions;
use laravel::db;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Level {
    GlobalAdmin,
    FolderAdmin,
    FolderEditor,
    FolderViewer,
    Nobody,
    OtherFolderAdmin,
}

impl Level {
    fn has_access(self) -> bool {
        !matches!(self, Level::Nobody | Level::OtherFolderAdmin)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Target {
    User(Level),
    Unknown,
}

#[derive(Debug, Clone)]
struct Case {
    author: Level,
    refs: Vec<(Target, bool)>,
    empty_body: bool,
}

fn level() -> impl Strategy<Value = Level> {
    prop_oneof![
        Just(Level::GlobalAdmin),
        Just(Level::FolderAdmin),
        Just(Level::FolderEditor),
        Just(Level::FolderViewer),
        Just(Level::Nobody),
        Just(Level::OtherFolderAdmin),
    ]
}

fn case() -> impl Strategy<Value = Case> {
    (
        level(),
        prop::collection::vec(
            (
                prop_oneof![level().prop_map(Target::User), Just(Target::Unknown)],
                any::<bool>(),
            ),
            0..6,
        ),
        prop::bool::weighted(0.1),
    )
        .prop_map(|(author, refs, empty_body)| Case {
            author,
            refs,
            empty_body,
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/comment-mentions");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "comment-mentions-test-secret-0123456789"),
        ])
        .create()
}

/// Username limited to `[A-Za-z0-9_.]`, the set `@username` parsing accepts.
fn username(prefix: &str) -> String {
    format!("{prefix}{}", uuid::Uuid::new_v4().simple())
}

async fn insert_user(username: &str) -> laravel::Result<User> {
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Mention', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<u64>()
        .await?
        .expect("user id");
    Ok(User::find(id).await?.expect("user"))
}

async fn insert_folder(name: &str) -> laravel::Result<u64> {
    db::query!(
        "INSERT INTO folders (name, created_at, updated_at) \
         VALUES ({name}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM folders WHERE name = {name}")
        .scalar::<u64>()
        .await?
        .expect("folder id");
    Ok(id)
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

async fn assign(user: &User, level: Level, folder: u64, unrelated: u64) -> laravel::Result<()> {
    match level {
        Level::Nobody => Ok(()),
        Level::GlobalAdmin => permissions::assign_role(user.id, "admin").await,
        Level::FolderAdmin => {
            access_grants::add(
                access_grants::Object::Folder(folder),
                user.id,
                access_grants::Relation::Admin,
            )
            .await
        }
        Level::FolderEditor => {
            access_grants::add(
                access_grants::Object::Folder(folder),
                user.id,
                access_grants::Relation::Editor,
            )
            .await
        }
        Level::FolderViewer => {
            access_grants::add(
                access_grants::Object::Folder(folder),
                user.id,
                access_grants::Relation::Viewer,
            )
            .await
        }
        Level::OtherFolderAdmin => {
            access_grants::add(
                access_grants::Object::Folder(unrelated),
                user.id,
                access_grants::Relation::Admin,
            )
            .await
        }
    }
}

async fn count(sql_comments: bool) -> Result<i64, String> {
    let n = if sql_comments {
        db::query!("SELECT COUNT(*) FROM comments").scalar::<i64>().await
    } else {
        db::query!("SELECT COUNT(*) FROM comment_mentions")
            .scalar::<i64>()
            .await
    };
    n.map_err(|e| format!("{e:?}")).map(|n| n.unwrap_or(0))
}

async fn stored_mentions(comment_id: u64) -> Result<Vec<String>, String> {
    let rows = db::query!(
        "SELECT u.username FROM comment_mentions m JOIN users u ON u.id = m.mentioned_user_id \
         WHERE m.comment_id = {comment_id}"
    )
    .select()
    .await
    .map_err(|e| format!("{e:?}"))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.try_get::<String>("username").map_err(|e| format!("{e:?}"))?);
    }
    out.sort();
    Ok(out)
}

async fn check_case(app: &Application, c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let tag = uuid::Uuid::new_v4();
    let owner = insert_user(&username("own")).await.map_err(e)?;
    let author = insert_user(&username("aut")).await.map_err(e)?;
    let folder = insert_folder(&format!("folder-{tag}")).await.map_err(e)?;
    let unrelated = insert_folder(&format!("other-{tag}")).await.map_err(e)?;
    let file = insert_file(&format!("file-{tag}"), folder, owner.id).await.map_err(e)?;
    assign(&author, c.author, folder, unrelated).await.map_err(e)?;

    // Build referenced users; a repeat flag re-uses the previous reference.
    let mut names: Vec<String> = Vec::new();
    let mut expected: Vec<String> = Vec::new();
    for (target, repeat) in &c.refs {
        if *repeat && !names.is_empty() {
            let previous = names.last().cloned().unwrap();
            names.push(previous);
            continue;
        }
        match target {
            Target::Unknown => names.push(username("ghost")),
            Target::User(level) => {
                let name = username("usr");
                let user = insert_user(&name).await.map_err(e)?;
                assign(&user, *level, folder, unrelated).await.map_err(e)?;
                if level.has_access() {
                    expected.push(name.clone());
                }
                names.push(name);
            }
        }
    }
    expected.sort();

    let body = if c.empty_body {
        "   ".to_string()
    } else {
        let refs: Vec<String> = names.iter().map(|n| format!("@{n}")).collect();
        format!("note {}, end", refs.join(", "))
    };

    let comments_before = count(true).await?;
    let mentions_before = count(false).await?;
    let response = app
        .post("/api/v1/comments/create")
        .acting_as(&author)
        .json(serde_json::json!({ "file_id": file, "body": body }))
        .await;
    let status = response.status().as_u16();
    let json: serde_json::Value = response.json();

    let posted = c.author.has_access() && !c.empty_body;
    if !posted {
        // Input validation runs before the access check.
        let want = if c.empty_body { 400 } else { 403 };
        if status != want {
            return Err(format!("not posted: status {status}, expected {want} ({json})"));
        }
        if count(true).await? != comments_before || count(false).await? != mentions_before {
            return Err("a comment that was not posted left comment or mention rows".into());
        }
        return Ok(());
    }

    if status != 200 {
        return Err(format!("post: status {status}, expected 200 ({json})"));
    }
    let comment_id = json["data"]["comment"]["id"]
        .as_u64()
        .or_else(|| json["comment"]["id"].as_u64())
        .ok_or_else(|| format!("no comment id in {json}"))?;
    let stored = stored_mentions(comment_id).await?;
    if stored != expected {
        return Err(format!(
            "stored mentions {stored:?}, expected {expected:?} (body {body:?})"
        ));
    }
    if count(false).await? != mentions_before + expected.len() as i64 {
        return Err("mention rows were created for other comments".into());
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 41: Mentions are recorded only for users with access
#[test]
fn mentions_are_recorded_only_for_users_with_access() {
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
