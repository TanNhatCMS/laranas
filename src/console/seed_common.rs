//! Logic seed dung chung cho `laranas:seed-admin` va `laranas:db-seed`.
//!
//! `seed_base` la body cu cua `seed_admin.rs` doi nguyen sang day (chi bo
//! phan doc env — env doc o lenh goi); `seed_demo` them phan demo cua
//! `DatabaseSeeder.php` goc. Ca hai deu idempotent: chay lai khong doi so
//! luong, khong doi mat khau user da ton tai.
use laravel::console::Console;
use laravel::db::{self, values};
use laravel::model::create;

use crate::models::{Folder, User};
use crate::services::permissions;

/// Seed base: role `admin` + user admin + folder goc id=1 + quyen tren
/// folder goc. Tra ve `(admin, root)` de lenh goi dung tiep (vd seed demo).
pub async fn seed_base(console: &mut Console, username: &str, password: &str) -> laravel::Result<(User, Folder)> {
    let admin = ensure_user(console, username, "Administrator", password).await?;

    // Role `admin` toan cuc (guard api, giong ban PHP: role 'admin').
    permissions::ensure_role("admin").await?;
    permissions::ensure_role("manager").await?;
    admin.assign_role("admin").await?;

    // Folder goc id=1. Insert truc tiep voi id co dinh (DB moi thi day
    // cung la id dau tien); dong bo lai sequence de insert sau khong
    // trung id.
    // Neu da co Home (tim theo ten + khong cha) thi dung lai, khong gia dinh id.
    let root = match Folder::home().await? {
        Some(home) => {
            console.info(format!("Folder goc da ton tai (id={}, `{}`).", home.id, home.name));
            home
        }
        None => create_folder_with_id(console, 1, Folder::HOME_NAME, None).await?,
    };

    // 4 permission + 3 role cua folder goc, gan admin cho user admin.
    root.init_authored_folder().await?;
    root.assign_roles_to_user(&admin, "admin").await?;
    console.info("Da gan quyen admin tren folder goc cho user admin.");
    Ok((admin, root))
}

/// Seed demo (chi khi `--demo`): 10 folder con id 2..11 + user1/2/3.
/// Yeu cau `seed_base` da chay truoc (nhan `admin` + `root` tu do).
pub async fn seed_demo(console: &mut Console, password: &str, admin: &User, root: &Folder) -> laravel::Result<()> {
    for i in 0..10 {
        let id = 2 + i;
        let name = format!("Demo {}", i + 1);
        let folder = create_folder_with_id(console, id, &name, Some(root.id)).await?;
        // Folder vua insert hay tai dung deu can du `Folder.{id}.*`.
        folder.init_authored_folder().await?;
    }

    // Goi lai SAU khi folder demo da ton tai: `assign_roles_to_user`
    // de quy xuong cac folder con dang ton tai luc goi, nen chi goi
    // trong `seed_base` thi admin se thieu `Folder.2..11.admin`.
    // Goi lai an toan vi `assign_role` bo qua role da co.
    root.assign_roles_to_user(admin, "admin").await?;
    console.info("Da gan quyen admin tren cac folder demo cho user admin.");

    // user1 -> Folder.2.admin, user2 -> Folder.3.editor,
    // user3 -> Folder.4.viewer (theo DatabaseSeeder.php goc).
    for (username, name, role) in [
        ("user1", "Demo User 1", "Folder.2.admin"),
        ("user2", "Demo User 2", "Folder.3.editor"),
        ("user3", "Demo User 3", "Folder.4.viewer"),
    ] {
        let user = ensure_user(console, username, name, password).await?;
        user.assign_role(role).await?;
        console.info(format!("Da gan role `{role}` cho user `{username}` (id={}).", user.id));
    }
    Ok(())
}

/// Dem that so user/folder/role/permission hien co, in tom tat cuoi lenh.
pub async fn print_summary(console: &mut Console) -> laravel::Result<()> {
    let users = User::query().count().await?;
    let folders = Folder::query().count().await?;
    let roles = crate::models::Role::query().count().await?;
    let permissions = crate::models::Permission::query().count().await?;
    console.info(format!(
        "Seed xong: {users} user, {folders} folder, {roles} role, {permissions} permission."
    ));
    Ok(())
}

/// Tim user theo username; chua co thi tao moi. User da ton tai duoc giu
/// nguyen — khong doi mat khau, khong doi ten.
async fn ensure_user(console: &mut Console, username: &str, name: &str, password: &str) -> laravel::Result<User> {
    match User::query().filter(User::username.eq(username)).first().await? {
        Some(user) => {
            console.info(format!("User `{username}` da ton tai (id={}).", user.id));
            Ok(user)
        }
        None => {
            let user = create!(User {
                name: name,
                username: username,
                password: password,
            })
            .await?;
            console.info(format!("Da tao user `{username}` (id={}).", user.id));
            Ok(user)
        }
    }
}

/// Tim folder theo id co dinh; chua co thi insert truc tiep + dong bo
/// sequence. Folder da ton tai duoc tai dung nguyen trang (khong doi
/// ten/`folder_id`/`permission`), chi in canh bao.
async fn create_folder_with_id(
    console: &mut Console,
    id: u64,
    name: &str,
    parent_id: Option<u64>,
) -> laravel::Result<Folder> {
    match Folder::find(id).await? {
        Some(folder) => {
            if id == 1 {
                console.info(format!("Folder goc da ton tai (id=1, `{}`).", folder.name));
            } else {
                console.info(format!(
                    "Folder id={id} da ton tai, giu nguyen (`{}`, folder_id={:?}).",
                    folder.name, folder.folder_id
                ));
            }
            Ok(folder)
        }
        None => {
            // `db::table().insert()` KHONG tu set timestamps nhu `create!`
            // (cot `timestamps()` khong co default) — phai truyen tay,
            // neu khong `Folder::find(id)` sau do loi decode `created_at`
            // NULL vao `Timestamp` (khong phai Option).
            let now: laravel::time::Timestamp = laravel::now().into();
            db::table("folders")
                .insert(values! {
                    id: id,
                    name: name,
                    folder_id: parent_id,
                    permission: "create,read,update,delete",
                    created_at: now,
                    updated_at: now,
                })
                .await?;
            db::query!("SELECT setval(pg_get_serial_sequence('folders', 'id'), (SELECT MAX(id) FROM folders))")
                .scalar::<i64>()
                .await?;
            let folder = Folder::find(id).await?.expect("folder vua insert");
            if id == 1 {
                console.info("Da tao folder goc `Home` (id=1).");
            } else {
                console.info(format!("Da tao folder `{name}` (id={id})."));
            }
            Ok(folder)
        }
    }
}
