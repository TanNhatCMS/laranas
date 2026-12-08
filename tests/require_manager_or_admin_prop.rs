//! Feature: laranas-feature-proposals, Property 47: `require_manager_or_admin`
//! lets exactly Manager and Admin through and blocks Member and guests.
//!
//! **Validates: Requirements 17.10**
//!
//! No production route uses the middleware yet, so the test registers its own
//! route (`/__test/manager-or-admin`) on a test-only application. Users get
//! their roles through `permissions::assign_role`.

use app::http::middleware::require_manager_or_admin;
use app::models::User;
use app::services::permissions;
use laravel::db;
use laravel::prelude::*;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;
const PATH: &str = "/__test/manager-or-admin";

#[derive(Debug, Clone, Copy, PartialEq)]
enum Actor {
    Guest,
    Member,
    FolderRoleOnly,
    Manager,
    Admin,
    ManagerAndAdmin,
}

impl Actor {
    fn allowed(self) -> bool {
        matches!(self, Actor::Manager | Actor::Admin | Actor::ManagerAndAdmin)
    }
}

fn actor() -> impl Strategy<Value = Actor> {
    prop_oneof![
        Just(Actor::Guest),
        Just(Actor::Member),
        Just(Actor::FolderRoleOnly),
        Just(Actor::Manager),
        Just(Actor::Admin),
        Just(Actor::ManagerAndAdmin),
    ]
}

fn actors() -> Vec<Actor> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = actor();
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/require-manager-or-admin");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "require-manager-or-admin-test-secret-0123456789"),
        ])
        .with_routing(|routing, _| {
            routing.web(|route: &mut Router| {
                route
                    .get(PATH, async |_request: Request| "ok")
                    .middleware(require_manager_or_admin);
            });
        })
        .create()
}

async fn insert_user() -> laravel::Result<User> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Mgr', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<u64>()
        .await?
        .expect("user id");
    Ok(User::find(id).await?.expect("user"))
}

async fn check(app: &Application, actor: Actor) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let user = insert_user().await.map_err(e)?;
    let roles: &[&str] = match actor {
        Actor::Guest | Actor::Member => &[],
        Actor::FolderRoleOnly => &["Folder.1.admin"],
        Actor::Manager => &["manager"],
        Actor::Admin => &["admin"],
        Actor::ManagerAndAdmin => &["manager", "admin"],
    };
    for role in roles {
        permissions::assign_role(user.id, role).await.map_err(e)?;
    }

    let response = if actor == Actor::Guest {
        app.get(PATH).await
    } else {
        app.get(PATH).acting_as(&user).await
    };
    let status = response.status().as_u16();
    let expected = if actor.allowed() { 200 } else { 403 };
    if status != expected {
        return Err(format!("{actor:?} got {status}, expected {expected}"));
    }
    Ok(())
}

// Feature: laranas-feature-proposals, Property 47: require_manager_or_admin
#[test]
fn require_manager_or_admin_lets_only_manager_and_admin_through() {
    let cases = actors();
    let app = application();
    let handle = app.clone();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            for (n, actor) in cases.iter().enumerate() {
                if let Err(message) = check(&handle, *actor).await {
                    panic!("case {n} failed: {message}");
                }
            }
        }));
}
