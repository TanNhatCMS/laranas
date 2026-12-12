//! Property 52: boundary user ids neither corrupt data nor panic
//! (Requirements 21.17, 21.18, 21.19, 21.20).
//!
//! Runs on a temporary SQLite database (its INTEGER is also `i64`), no `users`
//! rows needed: the pivot has no foreign key on `model_id`.
//!
//! - Ids up to `i64::MAX` (0, 1, `i64::MAX - 1`, `i64::MAX` and random): after
//!   `assign_role`, `has_role` / `role_names` are right for exactly that id and
//!   no other id changes. Checked against an in-memory model.
//! - Ids above `i64::MAX` (`i64::MAX + 1`, `u64::MAX` and random): the library
//!   backend returns `Err` from every user-id function and writes no row.

use std::collections::{BTreeMap, BTreeSet};

use app::services::permissions::{self, library};
use laravel::db;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 30;
const I64_MAX: u64 = u64::MAX >> 1;

fn library_app() -> Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/permissions-p52");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!(
        "sqlite://{}?mode=rwc&journal_mode=memory&synchronous=off",
        path.to_string_lossy().replace('\\', "/")
    );
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "permissions-p52-test-secret-0123456789abcdef"),
            ("PERMISSION_TEAMS", "false"),
        ])
        .create()
}

fn in_range_id() -> impl Strategy<Value = u64> {
    prop_oneof![Just(0), Just(1), Just(I64_MAX - 1), Just(I64_MAX), 0..=I64_MAX,]
}

fn overflow_id() -> impl Strategy<Value = u64> {
    prop_oneof![Just(I64_MAX + 1), Just(u64::MAX), (I64_MAX + 1)..=u64::MAX]
}

fn sample<S: Strategy>(strategy: S, runner: &mut TestRunner) -> S::Value {
    strategy.new_tree(runner).expect("generate").current()
}

fn runner() -> TestRunner {
    TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    })
}

async fn counts() -> laravel::Result<Vec<i64>> {
    Ok(vec![
        db::query!("SELECT COUNT(*) FROM roles")
            .scalar::<i64>()
            .await?
            .unwrap_or(0),
        db::query!("SELECT COUNT(*) FROM model_has_roles")
            .scalar::<i64>()
            .await?
            .unwrap_or(0),
        db::query!("SELECT COUNT(*) FROM model_has_permissions")
            .scalar::<i64>()
            .await?
            .unwrap_or(0),
    ])
}

async fn sorted_roles(id: u64) -> laravel::Result<BTreeSet<String>> {
    Ok(permissions::role_names(id).await?.into_iter().collect())
}

/// Assigns per-id roles and compares every id seen so far with the model.
async fn check_in_range() -> laravel::Result<()> {
    let mut runner = runner();
    let mut model: BTreeMap<u64, BTreeSet<String>> = BTreeMap::new();
    let ids_strategy = proptest::collection::btree_set(in_range_id(), 1..4);
    // Always cover the four fixed boundaries once.
    let mut batches: Vec<BTreeSet<u64>> = vec![BTreeSet::from([0, 1, I64_MAX - 1, I64_MAX])];
    batches.extend((0..CASES).map(|_| sample(&ids_strategy, &mut runner)));

    for (n, ids) in batches.into_iter().enumerate() {
        for id in &ids {
            let role = format!("p52-{n}-{id}");
            permissions::assign_role(*id, &role).await?;
            model.entry(*id).or_default().insert(role.clone());
            assert!(
                permissions::has_role(*id, &role).await?,
                "case {n}: id {id} lost `{role}`"
            );
            // Assigning again is a no-op.
            permissions::assign_role(*id, &role).await?;
        }
        for (id, expected) in &model {
            assert_eq!(&sorted_roles(*id).await?, expected, "case {n}: roles of id {id}");
            for role in expected {
                assert!(permissions::has_role(*id, role).await?, "case {n}: id {id} `{role}`");
            }
            // Neighbouring ids, when untouched, must not see this id's roles.
            for other in [id.checked_sub(1), id.checked_add(1).filter(|v| *v <= I64_MAX)]
                .into_iter()
                .flatten()
                .filter(|v| !model.contains_key(v))
            {
                assert!(
                    permissions::role_names(other).await?.is_empty(),
                    "case {n}: id {other} gained roles from id {id}"
                );
            }
        }
        // Removing one role touches only that id.
        let (&id, roles) = model.iter().find(|(_, roles)| !roles.is_empty()).expect("some role");
        let role = roles.iter().next().expect("one role").clone();
        permissions::remove_role(id, &role).await?;
        assert!(
            !permissions::has_role(id, &role).await?,
            "case {n}: `{role}` not removed from {id}"
        );
        model.get_mut(&id).expect("id").remove(&role);
        for (other, expected) in &model {
            assert_eq!(
                &sorted_roles(*other).await?,
                expected,
                "case {n}: after remove, id {other}"
            );
        }
    }
    Ok(())
}

async fn check_overflow() -> laravel::Result<()> {
    permissions::ensure_role("p52-seed").await?;
    let before = counts().await?;
    let mut runner = runner();
    let mut ids = vec![I64_MAX + 1, u64::MAX];
    ids.extend((0..CASES).map(|_| sample(overflow_id(), &mut runner)));

    for id in ids {
        let ctx = format!("id {id}");
        assert!(
            permissions::assign_role(id, "p52-seed").await.is_err(),
            "{ctx}: assign_role"
        );
        assert!(
            permissions::assign_role(id, "p52-new").await.is_err(),
            "{ctx}: assign_role new"
        );
        assert!(
            permissions::remove_role(id, "p52-seed").await.is_err(),
            "{ctx}: remove_role"
        );
        assert!(permissions::has_role(id, "p52-seed").await.is_err(), "{ctx}: has_role");
        assert!(
            permissions::has_permission(id, "p52-perm").await.is_err(),
            "{ctx}: has_permission"
        );
        assert!(permissions::role_names(id).await.is_err(), "{ctx}: role_names");
        assert!(
            permissions::roles_with_created_at(id).await.is_err(),
            "{ctx}: roles_with_created_at"
        );
        assert!(
            permissions::folder_permissions(id, 1).await.is_err(),
            "{ctx}: folder_permissions"
        );
        assert!(
            library::assign_role(id, "p52-seed").await.is_err(),
            "{ctx}: library::assign_role"
        );
        assert_eq!(counts().await?, before, "{ctx}: rows were written");
    }
    // The boundary id itself is still fine afterwards.
    permissions::assign_role(I64_MAX, "p52-seed").await?;
    assert!(permissions::has_role(I64_MAX, "p52-seed").await?);
    Ok(())
}

// Feature: laranas-feature-proposals, Property 52: boundary user ids do not corrupt data or panic
#[laravel::test(app = library_app)]
async fn library_in_range_boundary_ids_are_isolated(_app: Application) -> laravel::Result<()> {
    check_in_range().await
}

// Feature: laranas-feature-proposals, Property 52: boundary user ids do not corrupt data or panic
#[laravel::test(app = library_app)]
async fn library_ids_above_i64_max_return_errors_and_write_nothing(_app: Application) -> laravel::Result<()> {
    check_overflow().await
}
