use laravel::config::filesystems::{Filesystems, S3Disk};
use laravel::config::{self, Env};

/// Disk cho LaraNAS: `local` / `public` mac dinh tu `Filesystems::from_env`;
/// disk `s3` dang ky lai tuong minh khi co `AWS_ENDPOINT` (MinIO/RustFS) de
/// chac chan bat path-style. Khong co endpoint thi giu disk `s3` mac dinh
/// cua framework (doc tu bien `AWS_*`).
#[config::section]
fn filesystems(env: &Env) -> Filesystems {
    let mut filesystems = Filesystems::from_env(env);

    if let (Some(endpoint), Some(bucket), Some(region)) = (
        env.get::<String>("AWS_ENDPOINT"),
        env.get::<String>("AWS_BUCKET"),
        env.get::<String>("AWS_DEFAULT_REGION"),
    ) {
        let mut disk = S3Disk::new(bucket, region).endpoint(endpoint);
        if env.get::<String>("AWS_USE_PATH_STYLE_ENDPOINT").as_deref() == Some("true") {
            disk = disk.path_style();
        }
        if let (Some(key), Some(secret)) = (
            env.get::<String>("AWS_ACCESS_KEY_ID"),
            env.get::<String>("AWS_SECRET_ACCESS_KEY"),
        ) {
            disk = disk.credentials(key, secret);
        }
        if let Some(url) = env.get::<String>("AWS_URL") {
            disk = disk.public_url(url);
        }
        filesystems.add_disk("s3", disk);
    }

    filesystems
}
