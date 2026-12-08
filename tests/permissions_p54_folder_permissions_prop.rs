//! Feature: laranas-feature-proposals, Property 54: `folder_permissions` gives
//! the same result however it is computed internally.
//!
//! **Validates: Requirements 21.8**
//!
//! One temporary SQLite database is booted once. The
//! `Folder.{id}.*` permissions and roles are seeded like
//! `Folder::init_authored_folder` (admin = 4, editor = create/read/update,
//! viewer = read). Each case assigns random global `admin`, `Folder.{id}.role`
//! roles and direct `Folder.{id}.perm` permissions to a few users, then
//! compares `library::folder_permissions` with:
//! - a reference of four independent `has_permission` calls (all true for admin),
//! - an expectation derived from the generated assignments.

use std::collections::BTreeSet;

use app::models::User;
use app::services::permissions::{self, GUARD, MODEL_TYPE, library};
use laravel::model::create;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};
use spatie_permission::Subject;

const CASES: u32 = 20;
const USERS: usize = 3;
const FOLDERS: u64 = 3;
const PERMISSIONS: [&str; 4] = ["create", "read", "update", "delete"];
const ROLES: [&str; 3] = ["admin", "editor", "viewer"];

#[derive(Debug, Clone)]
struct Assignment {
    global_admin: bool,
    /// `(folder, role index)`.
    roles: BTreeSet<(u64, usize)>,
    /// `(folder, permission index)`.
    direct: BTreeSet<(u64, usize)>,
}

fn assignment() -> impl Strategy<Value = Assignment> {
    (
        any::<bool>(),
        prop::collection::btree_set((1..=FOLDERS, 0..ROLES.len()), 0..5),
        prop::collection::btree_set((1..=FOLDERS, 0..PERMISSIONS.len()), 0..5),
    )
        .prop_map(|(global_admin, roles, direct)| Assignment {
            global_admin,
            roles,
            direct,
        })
}

fn cases() -> Vec<Vec<Assignment>> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = prop::collection::vec(assignment(), USERS);
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/permissions-p54");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "permissions-p54-test-secret-0123456789"),
        ])
        .create()
}

fn grants(role: usize, permission: usize) -> bool {
    match ROLES[role] {
        "admin" => true,
        "editor" => permission < 3,
        _ => permission == 1,
    }
}

async fn seed_folder_roles() -> laravel::Result<()> {
    for folder in 1..=FOLDERS {
        for (role, role_name) in ROLES.iter().enumerate() {
            let role_id = permissions::ensure_role(&format!("Folder.{folder}.{role_name}")).await?;
            for (permission, permission_name) in PERMISSIONS.iter().enumerate() {
                let permission_id =
                    permissions::ensure_permission(&format!("Folder.{folder}.{permission_name}")).await?;
                if grants(role, permission) {
                    permissions::give_permission_to_role(role_id, permission_id).await?;
                }
            }
        }
    }
    permissions::ensure_role("admin").await?;
    Ok(())
}

fn flat(p: &permissions::FolderPermissions) -> [bool; 4] {
    [p.create, p.read, p.update, p.delete]
}

async fn check_case(n: usize, users: &[u64], assignments: &[Assignment]) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let registrar = library::registrar().await.map_err(e)?;

    for (user, a) in users.iter().zip(assignments) {
        if a.global_admin {
            permissions::assign_role(*user, "admin").await.map_err(e)?;
        }
        for (folder, role) in &a.roles {
            permissions::assign_role(*user, &format!("Folder.{folder}.{}", ROLES[*role]))
                .await
                .map_err(e)?;
        }
        for (folder, permission) in &a.direct {
            let id = permissions::ensure_permission(&format!("Folder.{folder}.{}", PERMISSIONS[*permission]))
                .await
                .map_err(e)?;
            registrar
                .user(Subject::new(MODEL_TYPE, *user, GUARD))
                .map_err(e)?
                .give_permission_to(id as i64)
                .await
                .map_err(e)?;
        }
    }

    // Folder `FOLDERS + 1` has no permissions at all.
    for (user, a) in users.iter().zip(assignments) {
        for folder in 1..=FOLDERS + 1 {
            let actual = flat(&library::folder_permissions(*user, folder).await.map_err(e)?);
            let reference = if library::has_role(*user, "admin").await.map_err(e)? {
                [true; 4]
            } else {
                let mut out = [false; 4];
                for (i, name) in PERMISSIONS.iter().enumerate() {
                    out[i] = library::has_permission(*user, &format!("Folder.{folder}.{name}"))
                        .await
                        .map_err(e)?;
                }
                out
            };

            let expected: [bool; 4] = std::array::from_fn(|p| {
                a.global_admin
                    || a.direct.contains(&(folder, p))
                    || a.roles.iter().any(|(f, r)| *f == folder && grants(*r, p))
            });

            if actual != reference || actual != expected {
                return Err(format!(
                    "case {n}, user {user}, folder {folder}: library={actual:?} reference={reference:?} expected={expected:?}\nassignment: {a:#?}"
                ));
            }
        }
    }

    // Clean the pivots so the next case starts from an empty assignment set.
    for (user, a) in users.iter().zip(assignments) {
        if a.global_admin {
            permissions::remove_role(*user, "admin").await.map_err(e)?;
        }
        for (folder, role) in &a.roles {
            permissions::remove_role(*user, &format!("Folder.{folder}.{}", ROLES[*role]))
                .await
                .map_err(e)?;
        }
        for (folder, permission) in &a.direct {
            let id = permissions::ensure_permission(&format!("Folder.{folder}.{}", PERMISSIONS[*permission]))
                .await
                .map_err(e)?;
            registrar
                .user(Subject::new(MODEL_TYPE, *user, GUARD))
                .map_err(e)?
                .revoke_permission_to(id as i64)
                .await
                .map_err(e)?;
        }
    }
    Ok(())
}

// Feature: laranas-feature-proposals, Property 54: folder_permissions equals four has_permission calls (or all true for admin)
#[test]
fn folder_permissions_equals_independent_reference() {
    let cases = cases();
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            seed_folder_roles().await.expect("seed folder roles");
            let mut users = Vec::new();
            for n in 0..USERS {
                let user: User = create!(User {
                    name: "P54 User",
                    username: format!("p54-user-{n}"),
                    password: "secret-pass",
                })
                .await
                .expect("create user");
                users.push(user.id);
            }
            for (n, assignments) in cases.iter().enumerate() {
                if let Err(message) = check_case(n, &users, assignments).await {
                    panic!("{message}");
                }
            }
        }));
}
