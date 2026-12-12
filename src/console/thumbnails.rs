use laravel::console::{Console, command};

use crate::models::File;
use crate::services::thumbnails::{ThumbnailService, is_thumbnailable};

/// Tao lai thumbnail (collection `thumbnail`) cho moi file anh con song, chay
/// ngay trong lenh (khong qua queue). Dung khi file chua co thumbnail, vd sau
/// khi bo doc thumbnail kieu cu `thumbnails/{id}.png`.
/// Chay: `cargo run -- laranas:thumbnails:regenerate`.
#[command("laranas:thumbnails:regenerate")]
async fn regenerate(console: &mut Console) {
    let files = match File::query()
        .filter(File::deleted_at.is_null())
        .order_by(File::id)
        .get()
        .await
    {
        Ok(files) => files,
        Err(err) => {
            console.error(format!("Khong doc duoc danh sach file: {err}"));
            return;
        }
    };
    let (mut done, mut failed) = (0, 0);
    for file in files.iter().filter(|file| is_thumbnailable(file)) {
        // On a Tokio worker (2 MB stack): generate overflows the 1 MB main thread stack on Windows.
        let id = file.id;
        let result = laravel::task::spawn(async move { ThumbnailService::generate(id).await })
            .await
            .unwrap_or_else(|err| Err(laravel::Error::msg(format!("thumbnail task failed: {err}"))));
        match result {
            Ok(()) => done += 1,
            Err(err) => {
                failed += 1;
                console.error(format!("File {}: {err}", file.id));
            }
        }
    }
    console.info(format!("Da tao {done} thumbnail, {failed} loi."));
}
