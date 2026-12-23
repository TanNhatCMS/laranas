//! Index what is already on a disk and give it to a user: nothing is copied, folders are mirrored,
//! the files open through LaraNAS, and running it again only adds what is new.
use app::models::{DiskIndex, File, Folder, StorageDisk, User};
use app::services::default_disk_seed::ensure_default_disk;
use app::services::disk_index::{self, StartInput, is_system_object, normalize_path};
use app::services::quota::QuotaService;
use app::services::{file_disk, remote_disk};
use laravel::db;
use laravel::storage;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use std::path::PathBuf;

mod support;
use support::{local_disk, root_folder, user_with_role};

const API: &str = "/api/v1/admin/disks";

struct Nas {
    admin: User,
    owner: User,
    disk: StorageDisk,
    root: PathBuf,
}

/// A local disk holding `files` (path, content), an admin and a member who gets the files.
async fn nas(files: &[(&str, &str)]) -> laravel::Result<Nas> {
    ensure_default_disk().await?;
    root_folder().await?;
    let disk = local_disk().await?;
    let root = PathBuf::from(disk.config["mount_path"].as_str().expect("mount_path"));
    let nas = Nas {
        admin: user_with_role("admin").await?,
        owner: user_with_role("member").await?,
        disk,
        root,
    };
    for (path, content) in files {
        nas.write(path, content);
    }
    Ok(nas)
}

impl Nas {
    fn write(&self, path: &str, content: &str) {
        let target = self.root.join(path);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(target, content).unwrap();
    }

    async fn index(&self, app: &Application, body: Value) -> TestResponse {
        let mut payload = json!({ "disk_id": self.disk.id, "user_id": self.owner.id });
        payload
            .as_object_mut()
            .unwrap()
            .extend(body.as_object().unwrap().clone());
        app.post(format!("{API}/indexes/create"))
            .acting_as(&self.admin)
            .json(payload)
            .await
    }

    async fn file(&self, path: &str) -> laravel::Result<Option<File>> {
        File::query()
            .filter(File::disk_id.eq(self.disk.id) & File::path.eq(path))
            .first()
            .await
    }

    async fn set_read_only(&self) -> laravel::Result<()> {
        let id = self.disk.id;
        db::query!("UPDATE storage_disks SET read_only = true WHERE id = {id}")
            .update()
            .await?;
        Ok(())
    }
}

fn run_of(res: &TestResponse) -> Value {
    res.json()["data"]["index"].clone()
}

#[laravel::test]
async fn files_already_on_a_disk_become_the_users_files(app: Application) -> laravel::Result<()> {
    let nas = nas(&[
        ("Ảnh/2024/hè.png", "png"),
        ("Ảnh/readme.txt", "hello"),
        ("Ảnh/@eaDir/readme.txt@Syno", "x"),
        ("Ảnh/.hidden", "x"),
        ("Ảnh/Thumbs.db", "x"),
        ("other/secret.txt", "x"),
    ])
    .await?;

    let res = nas.index(&app, json!({ "path": "Ảnh" })).await;
    res.assert_created();
    let run = run_of(&res);
    assert_eq!(run["status"], "completed", "{run}");
    assert_eq!(run["indexed_files"], 2);
    assert_eq!(run["failed_files"], 0);
    assert_eq!(run["folder"]["name"], "Ảnh");

    let deep = nas.file("Ảnh/2024/hè.png").await?.expect("indexed");
    assert_eq!(deep.name.as_deref(), Some("hè.png"));
    assert_eq!(
        (deep.user_id, deep.size.as_str(), deep.file_type.as_str()),
        (nas.owner.id, "3", "image")
    );
    let year = Folder::find_alive(deep.folder_id).await?.expect("mirrored folder");
    assert_eq!(
        (year.name.as_str(), year.folder_id),
        ("2024", run["folder"]["id"].as_u64())
    );
    assert!(
        nas.file("other/secret.txt").await?.is_none(),
        "only the chosen directory"
    );
    assert_eq!(QuotaService::usage(nas.owner.id).await?.used_bytes, 8);

    // The user opens the file although it is neither under `files/` nor directly in a directory.
    let url = app
        .post("/api/v1/getfile")
        .acting_as(&nas.owner)
        .json(json!({ "id": deep.id }))
        .await
        .json()["data"]["url"]
        .as_str()
        .expect("signed url")
        .to_string();
    let res = app.get(&url[url.find("/view/file/").expect("id route")..]).await;
    res.assert_ok();
    assert_eq!(res.text(), "png");

    let stranger = user_with_role("member").await?;
    let refused = app
        .post("/api/v1/getfile")
        .acting_as(&stranger)
        .json(json!({ "id": deep.id }))
        .await;
    refused.assert_forbidden();
    app.get(format!("/view/file/{}", deep.id)).await.assert_status(401);
    Ok(())
}

#[laravel::test]
async fn indexing_again_only_adds_new_files_and_can_change_the_owner(app: Application) -> laravel::Result<()> {
    let mut nas = nas(&[("docs/a.txt", "aaaa")]).await?;
    let first = run_of(&nas.index(&app, json!({ "path": "docs" })).await);
    let previous = nas.owner.id;
    nas.write("docs/sub/b.txt", "bb");

    nas.owner = user_with_role("member").await?;
    let second = run_of(&nas.index(&app, json!({ "path": "/docs/" })).await);
    assert_eq!(
        second["folder"]["id"], first["folder"]["id"],
        "the same folder is reused"
    );
    assert_eq!(
        (&second["indexed_files"], &second["known_files"]),
        (&json!(1), &json!(1))
    );
    assert_eq!(nas.file("docs/a.txt").await?.unwrap().user_id, previous);

    let third = run_of(&nas.index(&app, json!({ "path": "docs", "reassign": true })).await);
    assert_eq!(
        (&third["indexed_files"], &third["reassigned_files"]),
        (&json!(0), &json!(1))
    );
    assert_eq!(nas.file("docs/a.txt").await?.unwrap().user_id, nas.owner.id);
    assert_eq!(QuotaService::usage(previous).await?.used_bytes, 0);
    assert_eq!(QuotaService::usage(nas.owner.id).await?.used_bytes, 6);
    Ok(())
}

#[laravel::test]
async fn a_remote_disk_is_indexed_without_downloading_it(app: Application) -> laravel::Result<()> {
    let _cache = storage::fake("local")?;
    ensure_default_disk().await?;
    root_folder().await?;
    let (admin, owner) = (user_with_role("admin").await?, user_with_role("member").await?);
    let disk = StorageDisk::factory().sftp().create().await?;
    let remote = remote_disk::fake(disk.id).await?;
    remote.write("media/films/one.mp4", "movie").await?;
    remote.write("notes.txt", "note").await?;
    remote.write("versions/12/3", "old").await?;

    let res = app
        .post(format!("{API}/browse"))
        .acting_as(&admin)
        .json(json!({ "disk_id": disk.id }))
        .await;
    res.assert_ok();
    assert_eq!(res.json()["data"]["directories"], json!(["media", "versions"]));
    assert_eq!(res.json()["data"]["files"], 1);

    let input = StartInput {
        disk_id: disk.id,
        path: "",
        user_id: owner.id,
        role: "viewer",
        name: Some("NAS"),
        reassign: false,
    };
    let run = disk_index::start(input, &admin)
        .await
        .map_err(|err| laravel::Error::msg(err.to_string()))?;
    assert_eq!(
        (run.status.as_str(), run.indexed_files),
        ("completed", 2),
        "{:?}",
        run.error
    );
    assert!(
        !storage::exists(&format!("remote/{}/read/notes.txt", disk.id)).await?,
        "nothing downloaded"
    );

    let film = File::query()
        .filter(File::path.eq("media/films/one.mp4"))
        .first()
        .await?
        .unwrap();
    assert_eq!((film.size.as_str(), film.disk_id), ("5", Some(disk.id)));
    let bytes = file_disk::get(film.disk_id, "media/films/one.mp4").await.unwrap();
    assert_eq!(bytes, "movie");
    // A viewer stays a viewer in the mirrored subfolders.
    let members = Folder::find_alive(film.folder_id).await?.unwrap().members().await?;
    assert_eq!(
        members.viewers.iter().map(|user| user.id).collect::<Vec<_>>(),
        [owner.id]
    );
    assert!(members.admin.is_empty());
    Ok(())
}

#[laravel::test]
async fn a_read_only_disk_keeps_its_originals(app: Application) -> laravel::Result<()> {
    let nas = nas(&[("docs/a.txt", "original"), ("docs/b.txt", "second")]).await?;
    nas.set_read_only().await?;
    let run = run_of(&nas.index(&app, json!({ "path": "docs" })).await);
    assert_eq!(run["status"], "completed", "{run}");
    let file = nas.file("docs/a.txt").await?.unwrap();

    assert!(
        Box::pin(support::file_version(&file, b"changed")).await.is_err(),
        "content cannot be replaced"
    );
    let folder_id = run["folder"]["id"].as_u64().unwrap();
    app.post("/api/v1/folders/delete-permanently")
        .acting_as(&nas.admin)
        .json(json!({ "id": folder_id }))
        .await
        .assert_ok();
    assert!(nas.file("docs/a.txt").await?.is_none(), "gone from LaraNAS");
    assert_eq!(std::fs::read_to_string(nas.root.join("docs/a.txt"))?, "original");
    Ok(())
}

#[laravel::test]
async fn deleting_a_folder_for_good_deletes_on_the_files_own_disk(app: Application) -> laravel::Result<()> {
    let _default = storage::fake("local")?;
    let nas = nas(&[("docs/a.txt", "on the nas")]).await?;
    storage::put("docs/a.txt", "on the default disk").await?;
    let run = run_of(&nas.index(&app, json!({ "path": "docs" })).await);

    app.post("/api/v1/folders/delete-permanently")
        .acting_as(&nas.admin)
        .json(json!({ "id": run["folder"]["id"] }))
        .await
        .assert_ok();
    assert!(!nas.root.join("docs/a.txt").exists());
    assert!(storage::exists("docs/a.txt").await?, "the other disk is untouched");
    Ok(())
}

#[laravel::test]
async fn requests_that_cannot_work_are_refused(app: Application) -> laravel::Result<()> {
    let nas = nas(&[("docs/sub/a.txt", "a")]).await?;
    for path in ["../etc", "docs/../..", "docs//sub", "docs\\sub", "missing"] {
        nas.index(&app, json!({ "path": path })).await.assert_status(400);
    }
    nas.index(&app, json!({ "path": "docs", "role": "owner" }))
        .await
        .assert_status(400);
    nas.index(&app, json!({ "path": "docs", "user_id": 999_999_999 }))
        .await
        .assert_not_found();

    let run = run_of(&nas.index(&app, json!({ "path": "docs" })).await);
    nas.index(&app, json!({ "path": "docs/sub" })).await.assert_status(409);
    let folder_id = run["folder"]["id"].as_u64().unwrap();
    Folder::find_alive(folder_id).await?.unwrap().soft_delete().await?;
    nas.index(&app, json!({ "path": "docs" })).await.assert_status(409);

    // One run at a time per disk, until it ends or is cancelled.
    let id = run["id"].as_u64().unwrap();
    db::query!("UPDATE disk_indexes SET status = 'running', folder_id = NULL WHERE id = {id}")
        .update()
        .await?;
    nas.index(&app, json!({ "path": "docs", "name": "Again" }))
        .await
        .assert_status(409);
    let cancel = || {
        app.post(format!("{API}/indexes/cancel"))
            .acting_as(&nas.admin)
            .json(json!({ "index_id": id }))
    };
    cancel().await.assert_ok();
    assert_eq!(DiskIndex::find(id).await?.unwrap().status, "cancelled");
    cancel().await.assert_status(409);

    for route in ["browse", "indexes", "indexes/create", "indexes/cancel"] {
        let res = app
            .post(format!("{API}/{route}"))
            .acting_as(&nas.owner)
            .json(json!({ "disk_id": nas.disk.id, "user_id": nas.owner.id, "index_id": id }))
            .await;
        res.assert_forbidden();
    }
    Ok(())
}

#[test]
fn only_paths_with_the_exact_laranas_shape_are_system_objects() {
    let hash = "a".repeat(64);
    for path in [
        format!("chunks/aa/bb/{hash}"),
        "versions/4/2".to_string(),
        "uploads/9/assembled".to_string(),
        "remote/3/read/files/a.txt".to_string(),
        "thumbnails/7.png".to_string(),
    ] {
        assert!(is_system_object(&path), "{path}");
    }
    for path in [
        "versions/v1/notes.txt",
        "remote/desktop/a.txt",
        "uploads/me.png",
        "thumbnails/cat.png",
        "files/a",
    ] {
        assert!(!is_system_object(path), "{path}");
    }
    assert_eq!(normalize_path("/a/b/").unwrap(), "a/b");
    assert_eq!(normalize_path("/").unwrap(), "");
}
