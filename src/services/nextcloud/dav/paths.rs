//! Giải path của `files/{user}/…` thành mục của LaraNAS.

use super::access::Access;
use crate::models::{File, Folder};
use crate::services::nextcloud::errors::CompatError;

/// Mục mà một path chỉ tới.
#[derive(Debug)]
#[expect(
    clippy::large_enum_variant,
    reason = "File/Folder được giữ thoáng qua mỗi request; boxing sẽ lan vào mọi match của module"
)]
pub enum Target {
    /// `/files/{user}/`
    Root,
    Folder(Folder),
    File(File),
}

/// Thư mục cha của một mục chưa tồn tại (đích của `PUT`, `MKCOL`, `MOVE`, `COPY`).
#[derive(Debug)]
pub enum Parent {
    /// Mục mới nằm ở gốc DAV.
    Root,
    Folder(Folder),
}

pub fn not_found() -> CompatError {
    CompatError::NotFound("Không tìm thấy mục.".to_string())
}

/// Giải percent-encoding một đoạn path header client tự gửi (header `Destination` không
/// đi qua router nên chưa được giải mã); `None` khi mã hóa sai.
pub fn percent_decode(segment: &str) -> Option<String> {
    let bytes = segment.as_bytes();
    if !bytes.contains(&b'%') {
        return Some(segment.to_string());
    }
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = (*bytes.get(index + 1)? as char).to_digit(16)?;
            let low = (*bytes.get(index + 2)? as char).to_digit(16)?;
            out.push((high * 16 + low) as u8);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Mã hóa một đoạn path cho href: chỉ giữ ký tự không cần encode của RFC 3986.
pub fn percent_encode(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Tên hợp lệ cho một mục mới: không rỗng, không phải `.`/`..`, không chứa `/` hay ký tự
/// điều khiển, không dài quá 255 byte.
pub fn is_valid_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name.len() <= 255
        && !name.chars().any(|character| character == '/' || character.is_control())
}

/// Thư mục con đang sống của `parent` theo tên.
pub async fn child_folder(parent: &Folder, name: &str) -> laravel::Result<Option<Folder>> {
    Folder::query()
        .filter(Folder::deleted_at.is_null() & Folder::folder_id.eq(parent.id) & Folder::name.eq(name))
        .first()
        .await
}

/// File đang sống của `parent` theo tên; file `link` không hiện trong DAV nên bị bỏ qua.
pub async fn child_file(parent: &Folder, name: &str) -> laravel::Result<Option<File>> {
    File::query()
        .filter(
            File::deleted_at.is_null()
                & File::folder_id.eq(parent.id)
                & File::name.eq(name)
                & File::file_type.ne("link"),
        )
        .first()
        .await
}

/// Giải các đoạn path (đã giải mã) thành mục hiện có. Mục không tồn tại hoặc user không
/// đọc được đều ra 404, để không lộ sự tồn tại.
pub async fn resolve(access: &Access, segments: &[String]) -> laravel::Result<Target> {
    let Some((first, rest)) = segments.split_first() else {
        return Ok(Target::Root);
    };
    let Some(entry) = access
        .root_entries()
        .await?
        .into_iter()
        .find(|entry| entry.name == *first)
    else {
        let shared = access
            .root_files()
            .await?
            .into_iter()
            .find(|entry| entry.name == *first);
        return match shared {
            Some(entry) if rest.is_empty() => Ok(Target::File(entry.file)),
            _ => Err(not_found().into()),
        };
    };
    let mut folder = entry.folder;
    let (parents, last) = rest.split_at(rest.len().saturating_sub(1));
    for name in parents {
        folder = match child_folder(&folder, name).await? {
            Some(child) if access.can_enter(&child) => child,
            _ => return Err(not_found().into()),
        };
    }
    if let Some(name) = last.first() {
        return match child_folder(&folder, name).await? {
            Some(child) if access.can_enter(&child) => Ok(Target::Folder(child)),
            Some(_) => Err(not_found().into()),
            None => child_file(&folder, name)
                .await?
                .map(Target::File)
                .ok_or_else(|| not_found().into()),
        };
    }
    Ok(Target::Folder(folder))
}

/// Như [resolve] nhưng đoạn cuối là tên của mục chưa có, không cần tồn tại.
pub async fn resolve_parent(access: &Access, segments: &[String]) -> laravel::Result<(Parent, String)> {
    let Some((name, parents)) = segments.split_last() else {
        return Err(CompatError::BadRequest("Thiếu tên của mục.".to_string()).into());
    };
    if !is_valid_name(name) {
        return Err(CompatError::BadRequest("Tên mục không hợp lệ.".to_string()).into());
    }
    let parent = match resolve(access, parents).await? {
        Target::Root => Parent::Root,
        Target::Folder(folder) => Parent::Folder(folder),
        // WebDAV: 409 khi một đoạn giữa path không phải là thư mục.
        Target::File(_) => return Err(CompatError::Conflict("Thư mục cha không tồn tại.".to_string()).into()),
    };
    Ok((parent, name.clone()))
}

/// `Home` — thư mục thật đứng sau gốc DAV của admin; member không được tạo mục ở gốc.
pub async fn home(access: &Access) -> laravel::Result<Folder> {
    if !access.is_admin {
        return Err(CompatError::Forbidden("Bạn không thể tạo mục ở đây.".to_string()).into());
    }
    Folder::home().await?.ok_or_else(|| not_found().into())
}
