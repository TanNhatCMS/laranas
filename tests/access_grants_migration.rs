//! Migration chuyển vai trò `Folder.{id}.*` cũ sang `access_grants`: không ai được thêm quyền, không ai
//! mất quyền, và các dòng cũ còn nguyên.
mod support;

use app::models::{File, Folder, User};
use app::services::access_grants::{self, Object, Relation};
use app::services::permissions;
use laravel::db;
use laravel::testing::prelude::*;

#[path = "../database/migrations/2026_12_30_000200_convert_folder_roles_to_access_grants.rs"]
mod convert;

async fn hold(user: &User, folder: &Folder, role: &str) -> laravel::Result<()> {
    permissions::assign_role(user.id, &format!("Folder.{}.{role}", folder.id)).await
}

async fn relation(user: &User, folder: &Folder) -> laravel::Result<Option<Relation>> {
    access_grants::folder_relation(user.id, folder.id).await
}

#[laravel::test]
async fn old_folder_roles_become_grants_without_widening_access(_app: Application) -> laravel::Result<()> {
    let home = support::root_folder().await?;
    let open = Folder::factory().child_of(&home).create().await?;
    let copied = Folder::factory().child_of(&open).create().await?;
    let private = Folder::factory().child_of(&open).create().await?;
    let (admin, editor, raised, home_only) = (
        User::factory().create().await?,
        User::factory().create().await?,
        User::factory().create().await?,
        User::factory().create().await?,
    );
    // `copied`: vai trò chép xuống như app cũ vẫn làm; `raised` có quyền cao hơn ở đó.
    for folder in [&open, &copied] {
        hold(&admin, folder, "admin").await?;
        hold(&editor, folder, "editor").await?;
    }
    hold(&raised, &open, "viewer").await?;
    hold(&raised, &copied, "admin").await?;
    // `private`: `editor` và `raised` đã bị gỡ khỏi thư mục con này.
    hold(&admin, &private, "admin").await?;
    hold(&home_only, &home, "viewer").await?;

    // Quyền lẻ trên một tệp, ngoài các vai trò thư mục.
    let file = File::factory()
        .for_(File::folder, &private)
        .for_(File::user, &admin)
        .create()
        .await?;
    let role = permissions::ensure_role("one-file").await?;
    let read = permissions::ensure_permission(&format!("File.{}.read", file.id)).await?;
    permissions::give_permission_to_role(role, read).await?;
    permissions::assign_role(home_only.id, "one-file").await?;

    db::transaction(async |tx| convert::migrate(tx).await).await?;

    assert_eq!(relation(&admin, &private).await?, Some(Relation::Admin));
    assert_eq!(relation(&editor, &copied).await?, Some(Relation::Editor));
    assert_eq!(relation(&raised, &open).await?, Some(Relation::Viewer));
    assert_eq!(relation(&raised, &copied).await?, Some(Relation::Admin));
    assert_eq!(relation(&editor, &private).await?, None);
    assert_eq!(relation(&raised, &private).await?, None);
    assert_eq!(relation(&home_only, &open).await?, None);

    let restricted = async |folder: &Folder| -> laravel::Result<bool> {
        Ok(Folder::find(folder.id).await?.expect("folder").is_restricted)
    };
    assert!(restricted(&private).await?);
    assert!(!restricted(&copied).await?);
    // Vai trò chép xuống bằng đúng phần kế thừa thì không thành dòng riêng.
    assert!(
        access_grants::grant_of(Object::Folder(copied.id), editor.id)
            .await?
            .is_none()
    );
    assert_eq!(
        access_grants::file_relation(home_only.id, &file).await?,
        Some(Relation::Viewer)
    );
    assert!(permissions::has_role(editor.id, &format!("Folder.{}.editor", open.id)).await?);
    Ok(())
}
