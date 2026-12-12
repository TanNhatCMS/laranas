//! Property test: starring is idempotent (Req 9.1).
//!
//! Drives `POST /api/v1/stars/set` on the test Postgres database. All cases run in
//! one `#[laravel::test]`, i.e. one rolled-back transaction; every case creates its
//! own users, folder and file and only asserts on rows it owns.
//!
//! Each case picks a file or folder and a sequence of star/unstar operations,
//! each repeated several times. After the first application of an operation the
//! `file_stars` rows for that user and item must not change on any repeat, the
//! row count must be 1 (starred) or 0 (unstarred), and another user's star on
//! the same item must stay untouched.
mod support;

use app::models::{File, Folder, User};
use laravel::db;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone)]
struct Case {
    folder_target: bool,
    /// Each entry: (starred, number of times the request is repeated, 1..=4).
    ops: Vec<(bool, u8)>,
}

fn case() -> impl Strategy<Value = Case> {
    (any::<bool>(), prop::collection::vec((any::<bool>(), 1u8..=4), 1..=6))
        .prop_map(|(folder_target, ops)| Case { folder_target, ops })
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

async fn set_star(app: &Application, actor: &User, kind: &str, id: u64, starred: bool) {
    app.post("/api/v1/stars/set")
        .acting_as(actor)
        .json(json!({ "starrable_type": kind, "starrable_id": id, "starred": starred }))
        .await
        .assert_ok()
        .assert_json(json!({ "data": { "starred": starred } }));
}

async fn assert_star(app: &Application, user: &User, kind: &str, id: u64, starred: bool) {
    let row = json!({ "user_id": user.id, "starrable_type": kind, "starrable_id": id });
    if starred {
        app.assert_database_has("file_stars", row).await;
    } else {
        app.assert_database_missing("file_stars", row).await;
    }
}

async fn total_stars(user: &User) -> laravel::Result<i64> {
    let user_id = user.id;
    Ok(db::query!("SELECT COUNT(*) FROM file_stars WHERE user_id = {user_id}")
        .scalar::<i64>()
        .await?
        .unwrap_or(0))
}

async fn run_case(app: &Application, c: &Case) -> laravel::Result<()> {
    // A global admin can read every folder, so the read check never masks the property.
    let user = User::factory().admin().create().await?;
    let other = User::factory().admin().create().await?;
    let folder = Folder::factory().root().create().await?;
    let (kind, id) = if c.folder_target {
        ("folder", folder.id)
    } else {
        let file = File::factory()
            .for_(File::folder, &folder)
            .for_(File::user, &user)
            .create()
            .await?;
        ("file", file.id)
    };

    // Another user's star on the same item must never change.
    set_star(app, &other, kind, id, true).await;

    for (starred, repeats) in &c.ops {
        set_star(app, &user, kind, id, *starred).await;
        assert_star(app, &user, kind, id, *starred).await;
        let total_first = total_stars(&user).await?;
        assert_eq!(total_first, i64::from(*starred), "user's star rows after first request");
        for _ in 1..*repeats {
            set_star(app, &user, kind, id, *starred).await;
            assert_star(app, &user, kind, id, *starred).await;
            assert_eq!(total_stars(&user).await?, total_first, "a repeat changed the star rows");
        }
        assert_star(app, &other, kind, id, true).await;
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 21: Starring is idempotent
#[laravel::test]
async fn starring_is_idempotent(app: Application) -> laravel::Result<()> {
    for (n, c) in cases().iter().enumerate() {
        run_case(&app, c)
            .await
            .map_err(|e| laravel::Error::msg(format!("case {n} failed: {e:?}\ncase: {c:#?}")))?;
    }
    Ok(())
}
