//! Drive-style home: `/` and `/my-drive` pages, and the `location` the home tables show.

use app::models::{File, Folder, User};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

#[laravel::test]
async fn home_and_my_drive_render_their_pages(app: Application) -> laravel::Result<()> {
    let member = User::factory().member().create().await?;
    app.get("/")
        .acting_as(&member)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Home");
    app.get("/my-drive")
        .acting_as(&member)
        .await
        .assert_ok()
        .assert_inertia()
        .component("MyDrive");
    app.get("/my-drive").await.assert_redirect_to("/login");
    Ok(())
}

#[laravel::test]
async fn recent_items_carry_their_parent_folder_name(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let root = Folder::factory().root().create().await?;
    let reports = Folder::factory()
        .child_of(&root)
        .state(|f, _| f.name("Báo cáo"))
        .create()
        .await?;
    let file = File::factory()
        .for_(File::folder, &reports)
        .for_(File::user, &admin)
        .create()
        .await?;

    let response = app.post("/api/v1/recent").acting_as(&admin).json(json!({})).await;
    response.assert_ok();
    let body = response.json();
    let items = body["data"]["items"]["data"].as_array().expect("paginated items");
    let find = |kind: &str, id: u64| -> &Value {
        items
            .iter()
            .find(|i| i["item_type"] == kind && i["id"] == id)
            .unwrap_or_else(|| panic!("{kind} {id} missing from {items:?}"))
    };

    assert_eq!(find("file", file.id)["location"], "Báo cáo");
    assert_eq!(find("folder", reports.id)["location"], root.name.as_str());
    assert_eq!(find("folder", root.id)["location"], Value::Null);
    Ok(())
}

#[laravel::test]
async fn search_type_filter_recognises_extension_categories(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let folder = Folder::factory().root().create().await?;
    for (name, kind) in [
        ("bang-luong.xlsx", "document"),
        ("slide.pptx", "document"),
        ("hop-dong.pdf", "document"),
        ("backup.zip", "file"),
    ] {
        File::factory()
            .for_(File::folder, &folder)
            .for_(File::user, &admin)
            .state(move |f, _| f.name(Some(name.to_string())).file_type(kind))
            .create()
            .await?;
    }

    for (kind, expected) in [
        ("spreadsheet", "bang-luong.xlsx"),
        ("presentation", "slide.pptx"),
        ("pdf", "hop-dong.pdf"),
        ("archive", "backup.zip"),
    ] {
        let response = app
            .post("/api/v1/file/search")
            .acting_as(&admin)
            .json(json!({ "name": "", "type": kind }))
            .await;
        response.assert_ok();
        let body = response.json();
        let names: Vec<&str> = body["data"]["files"]
            .as_array()
            .expect("files")
            .iter()
            .filter_map(|f| f["name"].as_str())
            .collect();
        assert_eq!(names, vec![expected], "type {kind}");
    }
    Ok(())
}
