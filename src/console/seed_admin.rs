use laravel::console::{Console, command};
use laravel::db::{self, values};
use laravel::model::create;

use crate::models::{Folder, User};
use crate::services::permissions;

/// Tao user admin mac dinh + folder goc (id=1, ten `Home`) neu chua co.
///
/// Mat khau lay tu env `SEED_ADMIN_PASSWORD` (bat buoc; xem `.env.example`).
/// Username lay tu `SEED_ADMIN_USERNAME` (mac dinh `admin`).
/// Chay: `laravel laranas:seed-admin` (sau `laravel migrate`).
#[command("laranas:seed-admin")]
async fn seed_admin(console: &mut Console) {
    let password = match std::env::var("SEED_ADMIN_PASSWORD") {
        Ok(password) if !password.is_empty() => password,
        _ => {
            console.error("SEED_ADMIN_PASSWORD chua dat (xem .env.example).");
            return;
        }
    };
    let username = std::env::var("SEED_ADMIN_USERNAME").unwrap_or_else(|_| "admin".to_string());

    if let Err(error) = run(console, &username, &password).await {
        console.error(format!("Seed admin that bai: {error}"));
    }
}

async fn run(console: &mut Console, username: &str, password: &str) -> laravel::Result<()> {
    let admin = match User::query().filter(User::username.eq(username)).first().await? {
        Some(user) => {
            console.info(format!("User `{username}` da ton tai (id={}).", user.id));
            user
        }
        None => {
            let user = create!(User {
                name: "Administrator",
                username: username,
                password: password,
            })
            .await?;
            console.info(format!("Da tao user admin `{username}` (id={}).", user.id));
            user
        }
    };

    // Role `admin` toan cuc (guard api, giong ban PHP: role 'admin').
    permissions::ensure_role("admin").await?;
    admin.assign_role("admin").await?;

    // Folder goc id=1. Insert truc tiep voi id co dinh (DB moi thi day
    // cung la id dau tien); dong bo lai sequence de insert sau khong
    // trung id.
    let root = match Folder::find(1).await? {
        Some(folder) => {
            console.info(format!("Folder goc da ton tai (id=1, `{}`).", folder.name));
            folder
        }
        None => {
            // `db::table().insert()` KHONG tu set timestamps nhu `create!`
            // (cot `timestamps()` khong co default) — phai truyen tay,
            // neu khong `Folder::find(1)` sau do loi decode `created_at`
            // NULL vao `Timestamp` (khong phai Option).
            let now: laravel::time::Timestamp = laravel::now().into();
            db::table("folders")
                .insert(values! {
                    id: 1,
                    name: "Home",
                    permission: "create,read,update,delete",
                    created_at: now,
                    updated_at: now,
                })
                .await?;
            db::query!("SELECT setval(pg_get_serial_sequence('folders', 'id'), (SELECT MAX(id) FROM folders))")
                .scalar::<i64>()
                .await?;
            let folder = Folder::find(1).await?.expect("folder goc vua insert");
            console.info("Da tao folder goc `Home` (id=1).");
            folder
        }
    };

    // 4 permission + 3 role cua folder goc, gan admin cho user admin.
    root.init_authored_folder().await?;
    root.assign_roles_to_user(&admin, "admin").await?;
    console.info("Da gan quyen admin tren folder goc cho user admin.");
    Ok(())
}
