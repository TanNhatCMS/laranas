//! Test cho `laranas:db-seed` (+ `laranas:seed-admin` qua logic chung).
//!
//! Chay qua `app.command(...)` (`MakesConsoleRequests`): lenh doc mat khau
//! tu env cua process test (`std::env::var`, nhu khi chay CLI that), nen
//! test tu dat env bang `std::env::set_var`. Env la process-global va
//! cargo test chay song song trong cung process, nen moi test giu
//! `ENV_LOCK` trong suot than test — khong co hai test nao doc/ghi env
//! chen nhau. (An toan: moi test chay tren OS thread + runtime rieng,
//! thread cho lock chi bi park, khong deadlock voi thread dang giu lock.)
use app::models::{Folder, Permission, Role, User};
use app::services::permissions;
use laravel::db::{self, values};
use laravel::testing::prelude::*;

static ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const ADMIN_PASSWORD: &str = "admin-mat-khau-manh";
const DEMO_PASSWORD: &str = "demo-mat-khau-manh";

fn set_seed_env() {
    // `set_var` la unsafe tu edition 2024 (env la process-global);
    // xem ghi chu race o dau file.
    unsafe {
        std::env::set_var("SEED_ADMIN_PASSWORD", ADMIN_PASSWORD);
        std::env::set_var("SEED_DEMO_PASSWORD", DEMO_PASSWORD);
        std::env::set_var("SEED_ADMIN_USERNAME", "admin");
    }
}

async fn counts() -> laravel::Result<(u64, u64, u64, u64, u64)> {
    Ok((
        User::query().count().await?,
        Folder::query().count().await?,
        Role::query().count().await?,
        Permission::query().count().await?,
        db::table("model_has_roles").count().await?,
    ))
}

async fn user_by_username(username: &str) -> laravel::Result<User> {
    Ok(User::query()
        .filter(User::username.eq(username))
        .first()
        .await?
        .unwrap_or_else(|| panic!("user `{username}` phai ton tai sau seed")))
}

#[laravel::test]
async fn db_seed_base_only(app: Application) -> laravel::Result<()> {
    let _env_guard = ENV_LOCK.lock().await;
    set_seed_env();
    app.command("laranas:db-seed").await.assert_successful();

    // 1 user, 1 folder, 5 role (admin + manager + Folder.1.*), 4 permission.
    assert_eq!(counts().await?, (1, 1, 5, 4, 2));
    let admin = user_by_username("admin").await?;
    assert_eq!(admin.name, "Administrator");
    assert!(admin.has_role("admin").await?);
    assert!(admin.has_role("Folder.1.admin").await?);
    assert!(
        User::query()
            .filter(User::username.eq("user1"))
            .first()
            .await?
            .is_none()
    );
    assert!(Folder::find(2).await?.is_none());
    Ok(())
}

#[laravel::test]
async fn db_seed_demo_full(app: Application) -> laravel::Result<()> {
    let _env_guard = ENV_LOCK.lock().await;
    set_seed_env();
    app.command("laranas:db-seed --demo").await.assert_successful();

    // §6.3: 4 user, 11 folder, 35 role, 44 permission.
    let (users, folders, roles, perms, _) = counts().await?;
    assert_eq!((users, folders, roles, perms), (4, 11, 35, 44));

    for i in 1..=10 {
        let folder = Folder::find(1 + i).await?.expect("folder demo phai ton tai");
        assert_eq!(folder.name, format!("Demo {i}"));
        assert_eq!(folder.folder_id, Some(1));
        assert_eq!(folder.permission, "create,read,update,delete");
    }

    let admin = user_by_username("admin").await?;
    for id in 1..=11 {
        assert!(
            admin.has_role(&format!("Folder.{id}.admin")).await?,
            "admin thieu Folder.{id}.admin"
        );
    }
    assert_eq!(
        user_by_username("user1").await?.role_names().await?,
        vec!["Folder.2.admin"]
    );
    assert_eq!(
        user_by_username("user2").await?.role_names().await?,
        vec!["Folder.3.editor"]
    );
    assert_eq!(
        user_by_username("user3").await?.role_names().await?,
        vec!["Folder.4.viewer"]
    );
    Ok(())
}

#[laravel::test]
async fn db_seed_demo_idempotent_and_passwords_unchanged(app: Application) -> laravel::Result<()> {
    let _env_guard = ENV_LOCK.lock().await;
    set_seed_env();
    app.command("laranas:db-seed --demo").await.assert_successful();
    let before = counts().await?;
    app.command("laranas:db-seed --demo").await.assert_successful();
    assert_eq!(counts().await?, before, "chay lan 2 khong duoc doi counts");

    // Mat khau khong bi reset khi chay lai.
    app.post("/api/v1/auth/login")
        .json(json!({ "username": "admin", "password": ADMIN_PASSWORD }))
        .await
        .assert_ok();
    app.post("/api/v1/auth/login")
        .json(json!({ "username": "user1", "password": DEMO_PASSWORD }))
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test]
async fn demo_user_existing_keeps_password(app: Application) -> laravel::Result<()> {
    let _env_guard = ENV_LOCK.lock().await;
    set_seed_env();
    laravel::model::create!(User {
        name: "Demo User 1",
        username: "user1",
        password: "mat-khau-cu",
    })
    .await?;
    app.command("laranas:db-seed --demo").await.assert_successful();

    // user1 giu mat khau cu, chi duoc gan them role.
    app.post("/api/v1/auth/login")
        .json(json!({ "username": "user1", "password": "mat-khau-cu" }))
        .await
        .assert_ok();
    app.post("/api/v1/auth/login")
        .json(json!({ "username": "user1", "password": DEMO_PASSWORD }))
        .await
        .assert_unauthorized();
    assert_eq!(
        user_by_username("user1").await?.role_names().await?,
        vec!["Folder.2.admin"]
    );
    Ok(())
}

#[laravel::test]
async fn demo_folder_existing_is_kept(app: Application) -> laravel::Result<()> {
    let _env_guard = ENV_LOCK.lock().await;
    set_seed_env();
    let now: laravel::time::Timestamp = laravel::now().into();
    // Folder goc id=1 phai ton tai truoc (FK folders.folder_id).
    db::table("folders")
        .insert(values! {
            id: 1,
            name: "Home",
            folder_id: None::<u64>,
            permission: "create,read,update,delete",
            created_at: now,
            updated_at: now,
        })
        .await?;
    db::table("folders")
        .insert(values! {
            id: 2,
            name: "Da co",
            folder_id: Some(1i64),
            permission: "read",
            created_at: now,
            updated_at: now,
        })
        .await?;
    app.command("laranas:db-seed --demo").await.assert_successful();

    // Folder id=2 giu nguyen ten/cha/permission, chi them Folder.2.*.
    let folder = Folder::find(2).await?.expect("folder 2");
    assert_eq!(folder.name, "Da co");
    assert_eq!(folder.folder_id, Some(1));
    assert_eq!(folder.permission, "read");
    assert!(permissions::role_id_by_name("Folder.2.admin").await?.is_some());
    assert!(permissions::permission_id_by_name("Folder.2.create").await?.is_some());
    // Cac folder demo khac van duoc tao du.
    assert_eq!(Folder::query().count().await?, 11);
    Ok(())
}

#[laravel::test]
async fn db_seed_demo_missing_password_fails_without_writing(app: Application) -> laravel::Result<()> {
    let _env_guard = ENV_LOCK.lock().await;
    unsafe {
        std::env::set_var("SEED_ADMIN_PASSWORD", ADMIN_PASSWORD);
        std::env::remove_var("SEED_DEMO_PASSWORD");
    }
    let result = app.command("laranas:db-seed --demo").await;
    // Lenh chi `return` sau khi in loi (hanh vi cu cua seed-admin) nen
    // khong assert exit code o day — chi assert output loi + DB trong.
    result.assert_error_output_contains("SEED_DEMO_PASSWORD chua dat");
    assert_eq!(
        counts().await?,
        (0, 0, 2, 0, 0), // 2 role nen (admin, manager) tu seed_once(seeders::roles)
        "thieu mat khau demo thi khong seed gi ca"
    );
    Ok(())
}

#[laravel::test]
async fn seed_admin_still_works(app: Application) -> laravel::Result<()> {
    let _env_guard = ENV_LOCK.lock().await;
    set_seed_env();
    app.command("laranas:seed-admin").await.assert_successful();
    assert_eq!(counts().await?, (1, 1, 5, 4, 2));
    assert!(
        Folder::find(2).await?.is_none(),
        "seed-admin khong duoc sinh folder demo"
    );
    Ok(())
}
