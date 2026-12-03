use laravel::http::UploadedFile;
use laravel::storage::{self, Bytes};
use laravel::time::ToSpan;

/// Dat ten chong trung trong thu muc `files/` (giong goc: `basename(n).ext`).
pub async fn unique_name(original: &str) -> laravel::Result<String> {
    let (base, ext) = split_name(original);
    let mut name = original.to_string();
    let mut counter = 1;
    while storage::exists(&format!("files/{name}")).await? {
        name = match &ext {
            Some(ext) => format!("{base}({counter}).{ext}"),
            None => format!("{base}({counter})"),
        };
        counter += 1;
    }
    Ok(name)
}

fn split_name(name: &str) -> (String, Option<String>) {
    match name.rfind('.') {
        Some(idx) if idx > 0 => (name[..idx].to_string(), Some(name[idx + 1..].to_string())),
        _ => (name.to_string(), None),
    }
}

/// Ghi mot file upload len disk mac dinh (`FILESYSTEM_DISK`), tra duong dan
/// luu trong DB (vd `files/anh(1).png`).
pub async fn store_upload(file: &UploadedFile, name: &str) -> laravel::Result<String> {
    let path = format!("files/{name}");
    let bytes = file.bytes().await?;
    storage::put(&path, bytes).await?;
    Ok(path)
}

/// Xoa object khoi disk mac dinh (chi goi khi file khong phai `link` va co
/// `path`). Loi "khong co file" duoc bo qua — file co the da mat truoc do.
pub async fn delete_object(path: &str) -> laravel::Result<()> {
    match storage::delete(path).await {
        Ok(()) => Ok(()),
        Err(err) if is_not_found(&err) => Ok(()),
        Err(err) => Err(err),
    }
}

fn is_not_found(err: &laravel::Error) -> bool {
    // `storage::delete` tren file khong ton tai tra `storage::NotFound`;
    // nhan dien qua ten type de khong phu thuoc vao API render loi.
    err.type_name().ends_with("NotFound")
}

/// Doc toan bo object (gioi han 64 MiB — file lon hon doc qua `read_stream`
/// o handler `viewFile`).
pub async fn read_object(path: &str) -> laravel::Result<Bytes> {
    storage::get_with_limit(path, 64 * 1024 * 1024).await
}

/// URL ky tam thoi toi route `file.view` (mac dinh 3 phut, nhu goc).
pub fn temporary_file_url(encoded_path: &str, minutes: i64) -> laravel::Result<String> {
    laravel::url::temporary_signed_route(
        crate::http::handlers::files::view_file,
        minutes.minutes(),
        encoded_path.to_string(),
    )
}
