//! `POST /api/v1/file/office-preview`: noi dung xem truoc cua file docx/xlsx/pptx.
use std::io::{Cursor, Write};

use app::models::{File, Folder, User};
use app::services::office_preview::MAX_PREVIEW_BYTES;
use app::services::permissions;
use app::services::share_links::{ShareLinkService, ShareableKind};
use laravel::model::create;
use laravel::storage::{self, Bytes};
use laravel::testing::prelude::*;
use zip::write::SimpleFileOptions;

fn docx(text: &str) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    writer
        .start_file("word/document.xml", SimpleFileOptions::default())
        .unwrap();
    write!(
        writer,
        r#"<w:document xmlns:w="w"><w:body><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:body></w:document>"#
    )
    .unwrap();
    writer.finish().unwrap().into_inner()
}

async fn make_user(username: &str, admin: bool) -> laravel::Result<User> {
    let user = create!(User {
        name: username,
        username: username,
        password: "password",
    })
    .await?;
    if admin {
        permissions::assign_role(user.id, "admin").await?;
    }
    Ok(user)
}

async fn make_root() -> laravel::Result<Folder> {
    create!(Folder {
        name: "Home",
        folder_id: None::<u64>,
    })
    .await
}

async fn store_file(folder_id: u64, user_id: u64, name: &str, bytes: Vec<u8>) -> laravel::Result<File> {
    let path = format!("files/{name}");
    let size = i64::try_from(bytes.len()).unwrap();
    storage::put(&path, Bytes::from(bytes)).await?;
    create!(File {
        name: Some(name.to_string()),
        path: Some(path),
        file_type: "document".to_string(),
        size: size,
        folder_id: folder_id,
        user_id: user_id,
    })
    .await
}

#[laravel::test]
async fn admin_gets_the_text_of_a_word_file(app: Application) -> laravel::Result<()> {
    storage::fake("local")?;
    let admin = make_user("admin", true).await?;
    let root = make_root().await?;
    let file = store_file(root.id, admin.id, "bao-cao.docx", docx("Xin chào")).await?;

    let res = app
        .post("/api/v1/file/office-preview")
        .acting_as(&admin)
        .json(json!({ "id": file.id }))
        .await;
    res.assert_ok();
    res.assert_json(json!({
        "success": true,
        "data": {
            "kind": "document",
            "truncated": false,
            "blocks": [{ "type": "paragraph", "runs": [{ "text": "Xin chào" }] }],
        },
    }));
    Ok(())
}

#[laravel::test]
async fn a_user_without_access_to_the_folder_is_refused(app: Application) -> laravel::Result<()> {
    storage::fake("local")?;
    let admin = make_user("admin", true).await?;
    let stranger = make_user("stranger", false).await?;
    let root = make_root().await?;
    let file = store_file(root.id, admin.id, "bi-mat.docx", docx("Bí mật")).await?;

    let res = app
        .post("/api/v1/file/office-preview")
        .acting_as(&stranger)
        .json(json!({ "id": file.id }))
        .await;
    res.assert_status(403);
    assert!(!res.text().contains("Bí mật"));
    Ok(())
}

#[laravel::test]
async fn only_office_files_have_a_preview(app: Application) -> laravel::Result<()> {
    storage::fake("local")?;
    let admin = make_user("admin", true).await?;
    let root = make_root().await?;
    let pdf = store_file(root.id, admin.id, "tai-lieu.pdf", b"%PDF-1.4".to_vec()).await?;

    let res = app
        .post("/api/v1/file/office-preview")
        .acting_as(&admin)
        .json(json!({ "id": pdf.id }))
        .await;
    res.assert_status(400);
    res.assert_json(json!({ "success": false }));

    let missing = app
        .post("/api/v1/file/office-preview")
        .acting_as(&admin)
        .json(json!({ "id": pdf.id + 1000 }))
        .await;
    missing.assert_status(404);
    Ok(())
}

#[laravel::test]
async fn large_and_broken_files_return_an_error_message(app: Application) -> laravel::Result<()> {
    storage::fake("local")?;
    let admin = make_user("admin", true).await?;
    let root = make_root().await?;
    let broken = store_file(root.id, admin.id, "hong.xlsx", b"not a zip".to_vec()).await?;
    let large = create!(File {
        name: Some("lon.pptx".to_string()),
        path: Some("files/lon.pptx".to_string()),
        file_type: "document".to_string(),
        size: MAX_PREVIEW_BYTES + 1,
        folder_id: root.id,
        user_id: admin.id,
    })
    .await?;

    let res = app
        .post("/api/v1/file/office-preview")
        .acting_as(&admin)
        .json(json!({ "id": broken.id }))
        .await;
    res.assert_status(422);
    res.assert_json(json!({ "success": false }));

    let res = app
        .post("/api/v1/file/office-preview")
        .acting_as(&admin)
        .json(json!({ "id": large.id }))
        .await;
    res.assert_status(413);
    Ok(())
}

#[laravel::test]
async fn a_share_link_previews_its_file_even_when_downloads_are_blocked(app: Application) -> laravel::Result<()> {
    storage::fake("local")?;
    let admin = make_user("admin", true).await?;
    let root = make_root().await?;
    let file = store_file(root.id, admin.id, "ghi-chu.md", b"# Chia se\n\nNoi dung".to_vec()).await?;
    let created = ShareLinkService::create(admin.id, ShareableKind::File, file.id, "viewer", None, true)
        .await
        .map_err(|err| laravel::Error::msg(format!("{err:?}")))?;

    let res = app
        .post("/api/v1/share/preview")
        .json(json!({ "token": created.token }))
        .await;
    res.assert_ok();
    res.assert_json(json!({
        "success": true,
        "data": { "kind": "document", "blocks": [{ "type": "paragraph", "heading": 1, "runs": [{ "text": "Chia se" }] }] },
    }));

    let bad = app
        .post("/api/v1/share/preview")
        .json(json!({ "token": "not-a-token" }))
        .await;
    bad.assert_status(404);
    assert!(!bad.text().contains("Chia se"));
    Ok(())
}

#[laravel::test]
async fn a_folder_share_link_only_previews_files_inside_it(app: Application) -> laravel::Result<()> {
    storage::fake("local")?;
    let admin = make_user("admin", true).await?;
    let root = make_root().await?;
    let shared = create!(Folder {
        name: "Chia se",
        folder_id: Some(root.id),
    })
    .await?;
    let inside = store_file(shared.id, admin.id, "trong.txt", b"ben trong".to_vec()).await?;
    let outside = store_file(root.id, admin.id, "ngoai.txt", b"ben ngoai".to_vec()).await?;
    let created = ShareLinkService::create(admin.id, ShareableKind::Folder, shared.id, "viewer", None, false)
        .await
        .map_err(|err| laravel::Error::msg(format!("{err:?}")))?;

    let res = app
        .post("/api/v1/share/preview")
        .json(json!({ "token": created.token, "file_id": inside.id }))
        .await;
    res.assert_ok();
    res.assert_json(json!({ "data": { "kind": "text", "text": "ben trong" } }));

    let res = app
        .post("/api/v1/share/preview")
        .json(json!({ "token": created.token, "file_id": outside.id }))
        .await;
    res.assert_status(404);
    assert!(!res.text().contains("ben ngoai"));
    Ok(())
}

#[laravel::test]
async fn the_share_page_opens_without_signing_in(app: Application) -> laravel::Result<()> {
    app.get("/s/any-token").await.assert_inertia().component("Share");
    Ok(())
}
