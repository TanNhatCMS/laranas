//! Feature: laranas-feature-proposals, Property 48: every function of the\n//! Requirement 21.8 mapping table behaves like a fixed in-memory model.\n//!\n//! **Validates: Requirements 21.1, 21.8, 21.25, 21.26**\n//!\n//! Each case generates one random sequence of write operations and replays it\n//! on an isolated temporary SQLite database through `permissions::*`, and on an\n//! in-memory model. Users are created through the application (`create!`).\n//! Every write must succeed and every read function must match the model.

use std::collections::BTreeSet;

use app::models::User;
use app::services::permissions;
use laravel::model::create;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 6;
const USERS: usize = 3;
const ROLES: &[&str] = &["admin", "editor", "Folder.1.admin", "Folder.2.viewer"];
const PERMISSIONS: &[&str] = &[
    "Folder.1.create",
    "Folder.1.read",
    "Folder.1.update",
    "Folder.1.delete",
    "Folder.2.read",
    "Folder.2.delete",
];
const FOLDERS: &[u64] = &[1, 2, 3];

#[derive(Debug, Clone)]
enum Op {
    EnsureRole(usize),
    EnsurePermission(usize),
    Give(usize, usize),
    Assign(usize, usize),
    Remove(usize, usize),
}

fn op() -> impl Strategy<Value = Op> {
    let user = 0..USERS;
    let role = 0..ROLES.len();
    let permission = 0..PERMISSIONS.len();
    prop_oneof![
        role.clone().prop_map(Op::EnsureRole),
        permission.clone().prop_map(Op::EnsurePermission),
        (role.clone(), permission).prop_map(|(r, p)| Op::Give(r, p)),
        (user.clone(), role.clone()).prop_map(|(u, r)| Op::Assign(u, r)),
        (user, role).prop_map(|(u, r)| Op::Remove(u, r)),
    ]
}

fn sequences() -> Vec<Vec<Op>> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = prop::collection::vec(op(), 0..40);
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/permissions-p48");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "permissions-p48-test-secret-0123456789"),
        ])
        .create()
}

/// Expected state: what the permission tables should contain.
#[derive(Default)]
struct Model {
    roles: BTreeSet<&'static str>,
    permissions: BTreeSet<&'static str>,
    role_permissions: BTreeSet<(&'static str, &'static str)>,
    assigned: BTreeSet<(usize, &'static str)>,
}

/// Roles `app::seeders::roles` creates in every test database (`seed_once` in `app::testing`).
const SEEDED_ROLES: &[&str] = &["admin", "manager"];

impl Model {
    /// The state of a fresh test database: only the seeded global roles.
    fn seeded() -> Self {
        Self {
            roles: SEEDED_ROLES.iter().copied().collect(),
            ..Self::default()
        }
    }

    fn apply(&mut self, op: &Op) {
        match *op {
            Op::EnsureRole(r) => {
                self.roles.insert(ROLES[r]);
            }
            Op::EnsurePermission(p) => {
                self.permissions.insert(PERMISSIONS[p]);
            }
            Op::Give(r, p) => {
                self.roles.insert(ROLES[r]);
                self.permissions.insert(PERMISSIONS[p]);
                self.role_permissions.insert((ROLES[r], PERMISSIONS[p]));
            }
            Op::Assign(u, r) => {
                self.roles.insert(ROLES[r]);
                self.assigned.insert((u, ROLES[r]));
            }
            Op::Remove(u, r) => {
                self.assigned.remove(&(u, ROLES[r]));
            }
        }
    }

    fn has_role(&self, user: usize, role: &str) -> bool {
        self.assigned.iter().any(|&(u, r)| u == user && r == role)
    }

    fn has_permission(&self, user: usize, permission: &str) -> bool {
        self.assigned
            .iter()
            .filter(|&&(u, _)| u == user)
            .any(|&(_, role)| self.role_permissions.iter().any(|&(r, p)| r == role && p == permission))
    }

    fn members(&self, role: &str) -> Vec<usize> {
        self.assigned
            .iter()
            .filter(|&&(_, r)| r == role)
            .map(|&(u, _)| u)
            .collect()
    }
}

/// Replays `ops` through the facade and checks every read against the model.
async fn run_case(ops: &[Op]) -> Result<(), String> {
    let e = |error: laravel::Error| format!("{error:?}");
    let mut ids = Vec::new();
    for n in 0..USERS {
        let user: User = create!(User {
            name: "P48 User",
            username: format!("p48-user-{n}"),
            password: "secret-pass",
        })
        .await
        .map_err(|error| format!("{error:?}"))?;
        ids.push(user.id);
    }

    let mut model = Model::seeded();
    for op in ops {
        match *op {
            Op::EnsureRole(r) => drop(permissions::ensure_role(ROLES[r]).await.map_err(e)?),
            Op::EnsurePermission(p) => drop(permissions::ensure_permission(PERMISSIONS[p]).await.map_err(e)?),
            Op::Give(r, p) => {
                let role = permissions::ensure_role(ROLES[r]).await.map_err(e)?;
                let permission = permissions::ensure_permission(PERMISSIONS[p]).await.map_err(e)?;
                permissions::give_permission_to_role(role, permission)
                    .await
                    .map_err(e)?;
            }
            Op::Assign(u, r) => permissions::assign_role(ids[u], ROLES[r]).await.map_err(e)?,
            Op::Remove(u, r) => permissions::remove_role(ids[u], ROLES[r]).await.map_err(e)?,
        }
        model.apply(op);
    }

    let all_roles = || ROLES.iter().copied().chain(["missing-role"]);
    let all_permissions = || PERMISSIONS.iter().copied().chain(["missing-permission"]);
    let check = |what: String, same: bool| {
        if same {
            Ok(())
        } else {
            Err(format!("{what} diverges for {ops:?}"))
        }
    };

    for (u, &id) in ids.iter().enumerate() {
        let mut expected: Vec<String> = model
            .assigned
            .iter()
            .filter(|&&(x, _)| x == u)
            .map(|&(_, r)| r.to_string())
            .collect();
        expected.sort();
        let mut names = permissions::role_names(id).await.map_err(e)?;
        names.sort();
        check(
            format!("user{u} role_names {names:?} vs {expected:?}"),
            names == expected,
        )?;

        let mut pivots: Vec<_> = permissions::roles_with_created_at(id)
            .await
            .map_err(e)?
            .into_iter()
            .map(|(name, at)| (name, at.is_some()))
            .collect();
        pivots.sort();
        let pivot_expected: Vec<_> = expected.iter().cloned().map(|name| (name, true)).collect();
        check(
            format!("user{u} roles_with_created_at {pivots:?}"),
            pivots == pivot_expected,
        )?;

        for role in all_roles() {
            let actual = permissions::has_role(id, role).await.map_err(e)?;
            check(
                format!("user{u} has_role {role} = {actual}"),
                actual == model.has_role(u, role),
            )?;
        }
        for permission in all_permissions() {
            let actual = permissions::has_permission(id, permission).await.map_err(e)?;
            check(
                format!("user{u} has_permission {permission} = {actual}"),
                actual == model.has_permission(u, permission),
            )?;
        }
        for &folder in FOLDERS {
            let actual = permissions::folder_permissions(id, folder).await.map_err(e)?;
            let admin = model.has_role(u, "admin");
            let expect = |action: &str| admin || model.has_permission(u, &format!("Folder.{folder}.{action}"));
            check(
                format!("user{u} folder_permissions {folder} = {actual:?}"),
                (actual.create, actual.read, actual.update, actual.delete)
                    == (expect("create"), expect("read"), expect("update"), expect("delete")),
            )?;
        }
    }

    for role in all_roles() {
        let exists = permissions::role_id_by_name(role).await.map_err(e)?.is_some();
        check(
            format!("role_id_by_name {role} = {exists}"),
            exists == model.roles.contains(role),
        )?;

        let members: Vec<u64> = model.members(role).into_iter().map(|u| ids[u]).collect();
        let mut by_ids: Vec<u64> = permissions::user_ids_with_role(role)
            .await
            .map_err(e)?
            .into_iter()
            .collect();
        by_ids.sort();
        check(format!("user_ids_with_role {role} = {by_ids:?}"), by_ids == members)?;
        let count = permissions::count_users_with_role(role).await.map_err(e)?;
        check(
            format!("count_users_with_role {role} = {count}"),
            count == members.len() as u64,
        )?;
        let users: Vec<u64> = permissions::users_with_role(role)
            .await
            .map_err(e)?
            .into_iter()
            .map(|u| u.id)
            .collect();
        check(format!("users_with_role {role} = {users:?}"), users == members)?;
    }
    for permission in all_permissions() {
        let exists = permissions::permission_id_by_name(permission)
            .await
            .map_err(e)?
            .is_some();
        check(
            format!("permission_id_by_name {permission} = {exists}"),
            exists == model.permissions.contains(permission),
        )?;
    }
    Ok(())
}

fn run_isolated(ops: &[Op]) -> Result<(), String> {
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || run_case(ops).await))
}

// Feature: laranas-feature-proposals, Property 48: facade matches the model
#[test]
fn permissions_facade_matches_in_memory_model() {
    for (n, ops) in sequences().iter().enumerate() {
        run_isolated(ops).unwrap_or_else(|error| panic!("case {n}: {error}"));
    }
}
