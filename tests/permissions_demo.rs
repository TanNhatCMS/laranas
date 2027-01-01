//! Demo seed (`laranas:db-seed --demo`): moi user demo chi co quyen tren folder cua minh.
use app::models::User;
use app::services::access_grants::{self, FolderPermissions};
use laravel::testing::prelude::*;

const ADMIN_PASSWORD: &str = "admin-mat-khau-manh";
const DEMO_PASSWORD: &str = "demo-mat-khau-manh";

type Perms = (bool, bool, bool, bool);

const ALL: Perms = (true, true, true, true);
const NONE: Perms = (false, false, false, false);

fn application() -> Application {
    // `set_var` la unsafe tu edition 2024; binary test nay chi co mot test.
    unsafe {
        std::env::set_var("SEED_ADMIN_PASSWORD", ADMIN_PASSWORD);
        std::env::set_var("SEED_DEMO_PASSWORD", DEMO_PASSWORD);
        std::env::set_var("SEED_ADMIN_USERNAME", "admin");
    }
    app::testing::create()
}

fn tuple(p: FolderPermissions) -> Perms {
    (p.create, p.read, p.update, p.delete)
}

async fn user_id(username: &str) -> laravel::Result<u64> {
    Ok(User::query()
        .filter(User::username.eq(username))
        .first()
        .await?
        .unwrap_or_else(|| panic!("user `{username}` phai ton tai sau seed"))
        .id)
}

/// Quyen cua `user` tren folder 2..=11 phai bang `expected_own` tren
/// `own_folder` va khong co gi tren cac folder con lai.
async fn assert_only_own_folder(username: &str, own_folder: u64, expected_own: Perms) -> laravel::Result<()> {
    let id = user_id(username).await?;
    for folder in 1..=11 {
        let expected = if folder == own_folder { expected_own } else { NONE };
        assert_eq!(
            tuple(access_grants::folder_permissions(id, folder).await?),
            expected,
            "{username} tren folder {folder}"
        );
    }
    Ok(())
}

#[test]
fn demo_users_have_only_their_role_permissions() {
    let app = application();
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            app.command("laranas:db-seed --demo").await.assert_successful();

            assert_only_own_folder("user1", 2, ALL).await.unwrap();
            assert_only_own_folder("user2", 3, (true, true, true, false))
                .await
                .unwrap();
            assert_only_own_folder("user3", 4, (false, true, false, false))
                .await
                .unwrap();
        }));
}
