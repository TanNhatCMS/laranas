//! `ensure_role` / `ensure_permission` on the library backend (SQLite, Task 3.4):
//! creating is idempotent and returns the id of the row that already exists.
use app::services::permissions;

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/permissions-library");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "permissions-library-test-secret-0123456789"),
        ])
        .create()
}

#[test]
fn ensure_role_and_permission_are_idempotent() {
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let first = permissions::ensure_role("Folder.1.admin").await.expect("create role");
            let second = permissions::ensure_role("Folder.1.admin").await.expect("existing role");
            assert_eq!(first, second);
            assert_eq!(
                permissions::role_id_by_name("Folder.1.admin").await.unwrap(),
                Some(first)
            );

            let first = permissions::ensure_permission("Folder.1.read")
                .await
                .expect("create permission");
            let second = permissions::ensure_permission("Folder.1.read")
                .await
                .expect("existing permission");
            assert_eq!(first, second);
        }));
}
