//! `services::permissions` on the spatie library backend, against PostgreSQL
//! (Task 3.7; Requirements 21.6, 21.7, 21.10, 21.14, 21.20, 21.21, 21.22, 21.25).
//!
//! Every function of the mapping table is exercised through the public
//! `permissions::*` facade. The `library::` module is also called directly for the cross-read test.

use app::models::User;
use app::services::permissions::{self, library};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use spatie_permission::Subject;

/// `DATABASE_URL` from the process environment or `.env.testing`.
fn database_url() -> String {
    std::env::var("DATABASE_URL").ok().unwrap_or_else(|| {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(".env.testing");
        std::fs::read_to_string(path)
            .expect("read .env.testing")
            .lines()
            .find_map(|line| line.trim().strip_prefix("DATABASE_URL=").map(|v| v.trim().to_string()))
            .expect("DATABASE_URL in .env.testing")
    })
}

fn library_app() -> Application {
    let url = database_url();
    assert!(
        url.starts_with("postgres"),
        "permissions_library tests require PostgreSQL, got `{}`",
        url.split("://").next().unwrap_or("")
    );
    app::testing::configure()
        .with_envs([("DATABASE_URL", url.as_str())])
        .create()
}

async fn make_user(username: &str) -> laravel::Result<User> {
    create!(User {
        name: "Nguoi Dung",
        username: username,
        password: "password",
    })
    .await
}

async fn count(sql_user_id: u64) -> laravel::Result<i64> {
    let id = sql_user_id as i64;
    Ok(db::query!("SELECT COUNT(*) FROM model_has_roles WHERE model_id = {id}")
        .scalar::<i64>()
        .await?
        .unwrap_or(0))
}

#[laravel::test(app = library_app)]
async fn missing_roles_and_permissions_are_not_errors(_app: Application) -> laravel::Result<()> {
    let user = make_user("missing").await?;

    assert!(!permissions::has_role(user.id, "ghost").await?);
    assert!(!permissions::has_permission(user.id, "ghost.perm").await?);
    assert_eq!(permissions::role_id_by_name("ghost").await?, None);
    assert_eq!(permissions::permission_id_by_name("ghost.perm").await?, None);
    assert!(permissions::role_names(user.id).await?.is_empty());
    assert!(permissions::roles_with_created_at(user.id).await?.is_empty());
    assert!(permissions::users_with_role("ghost").await?.is_empty());
    assert!(permissions::user_ids_with_role("ghost").await?.is_empty());
    assert_eq!(permissions::count_users_with_role("ghost").await?, 0);

    // Removing a role that does not exist, or is not assigned, is a no-op.
    permissions::remove_role(user.id, "ghost").await?;
    permissions::ensure_role("real").await?;
    permissions::remove_role(user.id, "real").await?;
    assert_eq!(count(user.id).await?, 0);

    let folder = permissions::folder_permissions(user.id, 99).await?;
    assert!(!folder.create && !folder.read && !folder.update && !folder.delete);

    // A missing role cannot receive a permission.
    let permission = permissions::ensure_permission("Folder.99.read").await?;
    assert!(
        permissions::give_permission_to_role(u32::MAX as u64, permission)
            .await
            .is_err()
    );
    Ok(())
}

#[laravel::test(app = library_app)]
async fn assigning_and_removing_repeatedly_is_idempotent(_app: Application) -> laravel::Result<()> {
    let user = make_user("repeat").await?;

    permissions::assign_role(user.id, "manager").await?;
    let first = permissions::roles_with_created_at(user.id).await?;
    permissions::assign_role(user.id, "manager").await?;
    permissions::assign_role(user.id, "manager").await?;
    let again = permissions::roles_with_created_at(user.id).await?;

    assert_eq!(count(user.id).await?, 1);
    assert_eq!(first.len(), 1);
    assert_eq!(first, again, "re-assigning must not change created_at");
    assert!(permissions::has_role(user.id, "manager").await?);
    assert_eq!(permissions::role_names(user.id).await?, vec!["manager".to_string()]);
    assert_eq!(
        permissions::ensure_role("manager").await?,
        permissions::role_id_by_name("manager").await?.unwrap()
    );

    permissions::remove_role(user.id, "manager").await?;
    permissions::remove_role(user.id, "manager").await?;
    assert!(!permissions::has_role(user.id, "manager").await?);
    assert_eq!(count(user.id).await?, 0);

    permissions::assign_role(user.id, "manager").await?;
    assert!(permissions::has_role(user.id, "manager").await?);
    Ok(())
}

#[laravel::test(app = library_app)]
async fn dotted_names_match_literally_with_wildcard_off(_app: Application) -> laravel::Result<()> {
    let user = make_user("dotted").await?;
    let other = make_user("dotted-other").await?;

    permissions::assign_role(user.id, "Folder.3.admin").await?;
    assert!(permissions::has_role(user.id, "Folder.3.admin").await?);
    assert!(!permissions::has_role(user.id, "Folder.3").await?);
    assert!(!permissions::has_role(user.id, "Folder.3.*").await?);
    assert!(!permissions::has_role(user.id, "Folder.4.admin").await?);
    assert!(!permissions::has_role(other.id, "Folder.3.admin").await?);

    let role = permissions::role_id_by_name("Folder.3.admin").await?.unwrap();
    for action in ["create", "read", "update", "delete"] {
        let permission = permissions::ensure_permission(&format!("Folder.3.{action}")).await?;
        permissions::give_permission_to_role(role, permission).await?;
    }
    // Granting again is not an error.
    let read = permissions::permission_id_by_name("Folder.3.read").await?.unwrap();
    permissions::give_permission_to_role(role, read).await?;

    assert!(permissions::has_permission(user.id, "Folder.3.read").await?);
    assert!(!permissions::has_permission(user.id, "Folder.3.*").await?);
    assert!(!permissions::has_permission(user.id, "Folder.3").await?);
    let folder = permissions::folder_permissions(user.id, 3).await?;
    assert!(folder.create && folder.read && folder.update && folder.delete);
    let none = permissions::folder_permissions(other.id, 3).await?;
    assert!(!none.read);
    Ok(())
}

#[laravel::test(app = library_app)]
async fn direct_permissions_and_permissions_via_role(_app: Application) -> laravel::Result<()> {
    let direct = make_user("direct").await?;
    let via_role = make_user("via-role").await?;
    let nobody = make_user("nobody").await?;

    let read = permissions::ensure_permission("Folder.7.read").await?;
    let update = permissions::ensure_permission("Folder.7.update").await?;

    // Direct permission: a `model_has_permissions` row, no role involved.
    library::registrar()
        .await?
        .user(Subject::new(permissions::MODEL_TYPE, direct.id, permissions::GUARD))?
        .give_permission_to(update as i64)
        .await?;

    let role = permissions::ensure_role("Folder.7.viewer").await?;
    permissions::give_permission_to_role(role, read).await?;
    permissions::assign_role(via_role.id, "Folder.7.viewer").await?;

    assert!(permissions::has_permission(direct.id, "Folder.7.update").await?);
    assert!(!permissions::has_permission(direct.id, "Folder.7.read").await?);
    assert!(permissions::has_permission(via_role.id, "Folder.7.read").await?);
    assert!(!permissions::has_permission(via_role.id, "Folder.7.update").await?);
    assert!(!permissions::has_permission(nobody.id, "Folder.7.read").await?);

    let folder = permissions::folder_permissions(direct.id, 7).await?;
    assert!(folder.update && !folder.read && !folder.create && !folder.delete);
    let folder = permissions::folder_permissions(via_role.id, 7).await?;
    assert!(folder.read && !folder.update);
    Ok(())
}

#[laravel::test(app = library_app)]
async fn users_with_role_returns_members_ordered_by_user_id(_app: Application) -> laravel::Result<()> {
    let a = make_user("member-a").await?;
    let b = make_user("member-b").await?;
    let c = make_user("member-c").await?;

    // Assign out of id order to prove the ordering is by `User::id`.
    permissions::assign_role(c.id, "Folder.5.editor").await?;
    permissions::assign_role(a.id, "Folder.5.editor").await?;
    permissions::assign_role(b.id, "Folder.5.viewer").await?;

    let editors: Vec<u64> = permissions::users_with_role("Folder.5.editor")
        .await?
        .iter()
        .map(|u| u.id)
        .collect();
    assert_eq!(editors, vec![a.id, c.id]);
    assert_eq!(permissions::count_users_with_role("Folder.5.editor").await?, 2);
    assert_eq!(
        permissions::user_ids_with_role("Folder.5.editor").await?,
        [a.id, c.id].into_iter().collect()
    );
    assert_eq!(permissions::users_with_role("Folder.5.viewer").await?.len(), 1);

    permissions::remove_role(a.id, "Folder.5.editor").await?;
    assert_eq!(permissions::count_users_with_role("Folder.5.editor").await?, 1);
    Ok(())
}

#[laravel::test(app = library_app)]
async fn roles_with_created_at_reports_pivot_time(_app: Application) -> laravel::Result<()> {
    let user = make_user("created-at").await?;
    permissions::assign_role(user.id, "Folder.1.viewer").await?;
    permissions::assign_role(user.id, "manager").await?;

    let rows = permissions::roles_with_created_at(user.id).await?;
    let mut names: Vec<&str> = rows.iter().map(|(name, _)| name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, vec!["Folder.1.viewer", "manager"]);
    assert!(rows.iter().all(|(_, created_at)| created_at.is_some()));

    let viewer = rows.iter().find(|(n, _)| n == "Folder.1.viewer").unwrap().1.unwrap();
    let manager = rows.iter().find(|(n, _)| n == "manager").unwrap().1.unwrap();
    assert!(viewer <= manager, "the role assigned first has the earlier created_at");
    Ok(())
}

#[laravel::test(app = library_app)]
async fn boundary_user_ids_zero_and_i64_max(_app: Application) -> laravel::Result<()> {
    for id in [0u64, i64::MAX as u64] {
        permissions::assign_role(id, "boundary").await?;
        assert!(permissions::has_role(id, "boundary").await?, "id {id}");
        assert_eq!(permissions::role_names(id).await?, vec!["boundary".to_string()]);
        assert_eq!(permissions::roles_with_created_at(id).await?.len(), 1);
        assert_eq!(count(id).await?, 1);
        permissions::remove_role(id, "boundary").await?;
        assert!(!permissions::has_role(id, "boundary").await?);
        assert_eq!(count(id).await?, 0);
    }

    // Above i64::MAX there is no BIGINT to bind: an error, and nothing is written.
    let too_big = i64::MAX as u64 + 1;
    assert!(permissions::assign_role(too_big, "boundary").await.is_err());
    assert!(permissions::has_role(too_big, "boundary").await.is_err());
    let rows = db::query!("SELECT COUNT(*) FROM model_has_roles")
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    assert_eq!(rows, 0);
    Ok(())
}

#[laravel::test(app = library_app)]
async fn pivot_rows_use_api_guard_user_morph_and_created_at(_app: Application) -> laravel::Result<()> {
    let user = make_user("pivot").await?;
    permissions::assign_role(user.id, "Folder.2.admin").await?;

    let id = user.id as i64;
    let row = db::query!(
        "SELECT r.name, r.guard_name, m.model_type, m.created_at FROM model_has_roles m \
         JOIN roles r ON r.id = m.role_id WHERE m.model_id = {id}"
    )
    .select_one()
    .await?
    .expect("pivot row");
    let name: String = row.try_get("name")?;
    let guard: String = row.try_get("guard_name")?;
    let model_type: String = row.try_get("model_type")?;
    let created_at: Option<laravel::time::Timestamp> = row.try_get("created_at")?;
    assert_eq!(name, "Folder.2.admin");
    assert_eq!(guard, "api");
    assert_eq!(model_type, "App\\Models\\User");
    assert!(created_at.is_some());
    Ok(())
}

#[laravel::test(app = library_app)]
async fn facade_and_library_read_each_others_writes(_app: Application) -> laravel::Result<()> {
    let from_facade = make_user("from-facade").await?;
    let from_library = make_user("from-library").await?;

    permissions::assign_role(from_facade.id, "Folder.9.admin").await?;
    library::assign_role(from_library.id, "Folder.9.admin").await?;

    for reader_user in [from_facade.id, from_library.id] {
        assert!(permissions::has_role(reader_user, "Folder.9.admin").await?);
        assert!(library::has_role(reader_user, "Folder.9.admin").await?);
        assert_eq!(
            permissions::role_names(reader_user).await?,
            vec!["Folder.9.admin".to_string()]
        );
        assert_eq!(
            library::role_names(reader_user).await?,
            vec!["Folder.9.admin".to_string()]
        );
        assert_eq!(permissions::roles_with_created_at(reader_user).await?.len(), 1);
    }
    let role = permissions::role_id_by_name("Folder.9.admin")
        .await?
        .expect("role exists");

    let ids = |users: Vec<User>| users.into_iter().map(|u| u.id).collect::<Vec<_>>();
    let expected = vec![from_facade.id, from_library.id];
    assert_eq!(ids(permissions::users_with_role("Folder.9.admin").await?), expected);
    assert_eq!(ids(library::users_with_role("Folder.9.admin").await?), expected);

    let permission = permissions::ensure_permission("Folder.9.read").await?;
    permissions::give_permission_to_role(role, permission).await?;
    assert!(library::has_permission(from_library.id, "Folder.9.read").await?);
    assert_eq!(library::ensure_permission("Folder.9.read").await?, permission);
    let created = library::ensure_permission("Folder.9.update").await?;
    assert_eq!(
        permissions::permission_id_by_name("Folder.9.update").await?,
        Some(created)
    );

    library::remove_role(from_facade.id, "Folder.9.admin").await?;
    assert!(!permissions::has_role(from_facade.id, "Folder.9.admin").await?);
    permissions::remove_role(from_library.id, "Folder.9.admin").await?;
    assert!(!library::has_role(from_library.id, "Folder.9.admin").await?);
    Ok(())
}
#[laravel::test(app = library_app)]
async fn deleting_a_user_through_the_orm_removes_its_pivot_rows(_app: Application) -> laravel::Result<()> {
    let doomed = make_user("doomed").await?;
    let survivor = make_user("survivor").await?;
    permissions::assign_role(doomed.id, "Folder.4.editor").await?;
    permissions::assign_role(doomed.id, "manager").await?;
    permissions::assign_role(survivor.id, "Folder.4.editor").await?;
    assert_eq!(count(doomed.id).await?, 2);

    let doomed_id = doomed.id;
    doomed.delete().await?;

    assert_eq!(count(doomed_id).await?, 0);
    assert_eq!(count(survivor.id).await?, 1);
    assert!(permissions::has_role(survivor.id, "Folder.4.editor").await?);
    Ok(())
}
