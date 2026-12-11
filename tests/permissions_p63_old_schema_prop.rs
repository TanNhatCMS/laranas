//! Feature: laranas-feature-proposals, Property 63: the permission library
//! reads and writes correctly on the old schema.
//!
//! **Validates: Requirements 21.39**
//!
//! A temporary SQLite database is built like an existing installation: every
//! migration except the permission ones, the hand-written permission tables
//! (`legacy_permission_tables`, DDL only), the old permission migration recorded
//! in `migrations`, then `migrate` with the new code (only the `created_at`
//! migration runs). Each case applies a random sequence of `ensure_role`,
//! `assign_role`, `remove_role`, `give_permission_to_role` and direct grants
//! (through the library registrar) and compares `has_role`, `has_permission`,
//! `role_names`, `folder_permissions`, `users_with_role` and
//! `roles_with_created_at` with an in-memory model on the same database. Never uses `laranas_test`. No SQL writes to the
//! permission tables: all data goes through `permissions::*` or the registrar.

use std::collections::{BTreeMap, BTreeSet};

use app::models::User;
use app::services::permissions::{GUARD, MODEL_TYPE, library};
use laravel::config::database::{ConnectionConfig, Database};
use laravel::db::AssertSqlSafe;
use laravel::db::{DatabaseManager, Migrations, Transaction};
use laravel::model::create;
use laravel_database::db::migrations::MigrationsInternals;
use laravel_database::db::migrations::Migrator;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};
use spatie_permission::Subject;

laravel::db::migrations!(fn migrations = "database/migrations");

const PERMISSION_MIGRATION: &str = "2024_07_18_205049_create_permission_tables";
const CREATED_AT_MIGRATION: &str = "2026_12_06_000200_add_created_at_to_model_has_roles_table";

const CASES: u32 = 15;
const USERS: usize = 3;
const ROLES: [&str; 4] = ["admin", "Folder.1.editor", "Folder.1.viewer", "Folder.2.editor"];
const PERMS: [&str; 6] = [
    "Folder.1.create",
    "Folder.1.read",
    "Folder.1.update",
    "Folder.1.delete",
    "Folder.2.read",
    "Folder.2.update",
];
const FOLDERS: u64 = 3;
const ACTIONS: [&str; 4] = ["create", "read", "update", "delete"];

/// The old hand-written DDL of the five permission tables (copied from
/// `tests/permissions_old_schema.rs`).
async fn legacy_permission_tables(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("permissions", |table| {
            table.big_increments("id");
            table.string("name");
            table.string("guard_name");
            table.timestamps();
            table.unique(["name", "guard_name"]);
        })
        .await?;
    tx.schema()
        .create("roles", |table| {
            table.big_increments("id");
            table.string("name");
            table.string("guard_name");
            table.timestamps();
            table.unique(["name", "guard_name"]);
        })
        .await?;
    tx.schema()
        .create("model_has_permissions", |table| {
            table.big_integer("permission_id");
            table.string("model_type");
            table.big_integer("model_id");
            table
                .index(["model_id", "model_type"])
                .name("model_has_permissions_model_id_model_type_index");
            table
                .foreign("permission_id")
                .references("permissions", ["id"])
                .cascade_on_delete();
            table
                .primary(["permission_id", "model_id", "model_type"])
                .name("model_has_permissions_permission_model_type_primary");
        })
        .await?;
    tx.schema()
        .create("model_has_roles", |table| {
            table.big_integer("role_id");
            table.string("model_type");
            table.big_integer("model_id");
            table
                .index(["model_id", "model_type"])
                .name("model_has_roles_model_id_model_type_index");
            table.foreign("role_id").references("roles", ["id"]).cascade_on_delete();
            table
                .primary(["role_id", "model_id", "model_type"])
                .name("model_has_roles_role_model_type_primary");
            table.timestamp("created_at").use_current();
        })
        .await?;
    tx.schema()
        .create("role_has_permissions", |table| {
            table.big_integer("permission_id");
            table.big_integer("role_id");
            table
                .foreign("permission_id")
                .references("permissions", ["id"])
                .cascade_on_delete();
            table.foreign("role_id").references("roles", ["id"]).cascade_on_delete();
            table
                .primary(["permission_id", "role_id"])
                .name("role_has_permissions_permission_id_role_id_primary");
        })
        .await
}

#[derive(Debug, Clone)]
enum Op {
    EnsureRole(usize),
    Assign(usize, usize),
    Remove(usize, usize),
    GiveToRole(usize, usize),
    Direct(usize, usize),
}

fn op() -> impl Strategy<Value = Op> {
    let (u, r, p) = (0..USERS, 0..ROLES.len(), 0..PERMS.len());
    prop_oneof![
        r.clone().prop_map(Op::EnsureRole),
        (u.clone(), r.clone()).prop_map(|(u, r)| Op::Assign(u, r)),
        (u.clone(), r.clone()).prop_map(|(u, r)| Op::Remove(u, r)),
        (r, p.clone()).prop_map(|(r, p)| Op::GiveToRole(r, p)),
        (u, p).prop_map(|(u, p)| Op::Direct(u, p)),
    ]
}

fn cases() -> Vec<Vec<Op>> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = prop::collection::vec(op(), 1..12);
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

/// In-memory model of the logical data; indexes into `ROLES`, `PERMS`, users.
#[derive(Default)]
struct Model {
    roles: BTreeSet<usize>,
    user_roles: BTreeSet<(usize, usize)>,
    role_perms: BTreeSet<(usize, usize)>,
    direct: BTreeSet<(usize, usize)>,
}

impl Model {
    fn has_role(&self, user: usize, role: usize) -> bool {
        self.user_roles.contains(&(user, role))
    }

    fn has_permission(&self, user: usize, perm_name: &str) -> bool {
        PERMS.iter().position(|p| *p == perm_name).is_some_and(|perm| {
            self.direct.contains(&(user, perm))
                || self
                    .user_roles
                    .iter()
                    .any(|(u, r)| *u == user && self.role_perms.contains(&(*r, perm)))
        })
    }
}

async fn apply(op: &Op, users: &[u64], model: &mut Model) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{op:?}: {e:?}");
    match *op {
        Op::EnsureRole(r) => {
            library::ensure_role(ROLES[r]).await.map_err(e)?;
            model.roles.insert(r);
        }
        Op::Assign(u, r) => {
            library::assign_role(users[u], ROLES[r]).await.map_err(e)?;
            model.roles.insert(r);
            model.user_roles.insert((u, r));
        }
        Op::Remove(u, r) => {
            library::remove_role(users[u], ROLES[r]).await.map_err(e)?;
            model.user_roles.remove(&(u, r));
        }
        Op::GiveToRole(r, p) => {
            let role_id = library::ensure_role(ROLES[r]).await.map_err(e)?;
            let perm_id = library::ensure_permission(PERMS[p]).await.map_err(e)?;
            library::give_permission_to_role(role_id, perm_id).await.map_err(e)?;
            model.roles.insert(r);
            model.role_perms.insert((r, p));
        }
        Op::Direct(u, p) => {
            let perm_id = library::ensure_permission(PERMS[p]).await.map_err(e)?;
            library::registrar()
                .await
                .map_err(e)?
                .user(Subject::new(MODEL_TYPE, users[u], GUARD))
                .map_err(e)?
                .give_permission_to(perm_id as i64)
                .await
                .map_err(e)?;
            model.direct.insert((u, p));
        }
    }
    Ok(())
}

fn flat(p: &app::services::permissions::FolderPermissions) -> [bool; 4] {
    [p.create, p.read, p.update, p.delete]
}

async fn verify(users: &[u64], model: &Model) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let mut by_role: BTreeMap<usize, Vec<u64>> = BTreeMap::new();

    for (u, user) in users.iter().enumerate() {
        let mut expected_roles: Vec<String> = (0..ROLES.len())
            .filter(|r| model.has_role(u, *r))
            .map(|r| ROLES[r].to_owned())
            .collect();
        expected_roles.sort();

        for (r, role) in ROLES.iter().enumerate() {
            let actual = library::has_role(*user, role).await.map_err(e)?;
            if actual != model.has_role(u, r) {
                return Err(format!(
                    "has_role(user {user}, {role}): library={actual} model={}",
                    model.has_role(u, r)
                ));
            }
            if actual {
                by_role.entry(r).or_default().push(*user);
            }
        }
        for perm in PERMS {
            let actual = library::has_permission(*user, perm).await.map_err(e)?;
            if actual != model.has_permission(u, perm) {
                return Err(format!(
                    "has_permission(user {user}, {perm}): library={actual} model={}",
                    model.has_permission(u, perm)
                ));
            }
        }

        let mut names = library::role_names(*user).await.map_err(e)?;
        names.sort();
        if names != expected_roles {
            return Err(format!(
                "role_names(user {user}): library={names:?} model={expected_roles:?}"
            ));
        }
        let dated_names: Vec<String> = library::roles_with_created_at(*user)
            .await
            .map_err(e)?
            .into_iter()
            .map(|(name, at)| {
                assert!(at.is_some(), "created_at must be set for {name}");
                name
            })
            .collect();
        let mut dated_names = dated_names;
        dated_names.sort();
        if dated_names != expected_roles {
            return Err(format!(
                "roles_with_created_at(user {user}) names {dated_names:?} != model {expected_roles:?}"
            ));
        }

        for folder in 1..=FOLDERS {
            let actual = flat(&library::folder_permissions(*user, folder).await.map_err(e)?);
            let expected: [bool; 4] = std::array::from_fn(|a| {
                model.has_role(u, 0) || model.has_permission(u, &format!("Folder.{folder}.{}", ACTIONS[a]))
            });
            if actual != expected {
                return Err(format!(
                    "folder_permissions(user {user}, folder {folder}): library={actual:?} model={expected:?}"
                ));
            }
        }
    }

    for (r, role) in ROLES.iter().enumerate() {
        let mut actual: Vec<u64> = library::users_with_role(role)
            .await
            .map_err(e)?
            .into_iter()
            .map(|u| u.id)
            .collect();
        let mut expected = by_role.remove(&r).unwrap_or_default();
        actual.sort_unstable();
        expected.sort_unstable();
        if actual != expected {
            return Err(format!(
                "users_with_role({role}): library={actual:?} model={expected:?}"
            ));
        }
    }
    Ok(())
}

fn manager() -> DatabaseManager {
    DatabaseManager::new(&Database::default(), env!("CARGO_MANIFEST_DIR"))
}

fn application(url: &str) -> laravel::Application {
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "testing"),
            ("APP_DEBUG", "true"),
            ("BCRYPT_ROUNDS", "4"),
            ("BROADCAST_CONNECTION", "discard"),
            ("CACHE_STORE", "memory"),
            ("DATABASE_URL", url),
            ("DB_CONNECTION", "primary"),
            ("FEATURE_STORE", "memory"),
            ("INERTIA_SSR", "false"),
            ("JWT_SECRET", "permissions-p63-test-secret-0123456789"),
            ("APP_URL", "http://localhost"),
            ("URL_SIGNER_KEY", "test-url-signer-key-0123456789abcdefghij"),
            ("MAIL_MAILER", "log"),
            ("OTEL_SDK_DISABLED", "true"),
            ("PERMISSION_CACHE_KEY", "laranas.permission.names"),
            ("PERMISSION_CACHE_SECONDS", "86400"),
            ("PERMISSION_EVENTS", "false"),
            ("PERMISSION_GUARD", "api"),
            ("PERMISSION_TEAMS", "false"),
            ("PERMISSION_WILDCARD", "false"),
            ("QUEUE_CONNECTION", "sync"),
            ("SEARCH_ENGINE", "database"),
            ("SESSION_DRIVER", "memory"),
            ("SMS_SENDER", "log"),
            ("WORKFLOW_STORE", "memory"),
        ])
        .create()
}

async fn build_old_database(url: &str) -> Result<(), String> {
    let db = manager()
        .connect(ConnectionConfig::new(url.to_owned()))
        .map_err(|e| format!("{e:?}"))?;
    let all = migrations();
    let old = all
        .by_name()
        .into_iter()
        .filter(|(name, _)| *name != CREATED_AT_MIGRATION && *name != PERMISSION_MIGRATION)
        .map(|(_, migration)| *migration)
        .collect();
    let old = Migrations::__new(1, false, old);
    Migrator {
        connection: db.clone(),
        migrations: &old,
    }
    .migrate(|_| {})
    .await
    .map_err(|e| format!("old migrations: {e:?}"))?;
    db.transaction(async |tx| legacy_permission_tables(tx).await)
        .await
        .map_err(|e| format!("legacy tables: {e:?}"))?;
    db.query(AssertSqlSafe(format!(
        "INSERT INTO migrations (migration, batch) VALUES ('{PERMISSION_MIGRATION}', 1)"
    )))
    .statement()
    .await
    .map_err(|e| format!("record migration: {e:?}"))?;
    let ran = Migrator {
        connection: db.clone(),
        migrations: &all,
    }
    .migrate(|_| {})
    .await
    .map_err(|e| format!("new migrations: {e:?}"))?;
    if ran != 1 {
        return Err(format!("expected only the created_at migration to run, ran {ran}"));
    }
    Ok(())
}

// Feature: laranas-feature-proposals, Property 63: Permission_Library reads and writes correctly on the old schema
#[test]
fn library_reads_and_writes_match_model_on_old_schema() {
    let cases = cases();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/permissions-p63");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!(
        "sqlite://{}?mode=rwc&journal_mode=memory&synchronous=off",
        path.to_string_lossy().replace('\\', "/")
    );
    let app = application(&url);
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            build_old_database(&url).await.expect("build old database");
            let mut users = Vec::new();
            for n in 0..USERS {
                let user: User = create!(User {
                    name: "P63 User",
                    username: format!("p63-user-{n}"),
                    password: "secret-pass",
                })
                .await
                .expect("create user");
                users.push(user.id);
            }
            let mut model = Model::default();
            for (n, ops) in cases.iter().enumerate() {
                for op in ops {
                    if let Err(message) = apply(op, &users, &mut model).await {
                        panic!("case {n}: {message}");
                    }
                }
                if let Err(message) = verify(&users, &model).await {
                    panic!("case {n} after {ops:?}: {message}");
                }
            }
        }));
}
