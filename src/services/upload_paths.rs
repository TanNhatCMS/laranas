//! Upload thu muc voi duong dan tuong doi (Req 11.8, 11.9).
//!
//! Client gui `relative_path` (vd `photos/2024/a.jpg`) cho moi file. Server
//! kiem tra duong dan, tao cac thu muc con con thieu duoi folder dich, roi
//! phien upload tro vao folder la cua duong dan. Quy tac duy nhat
//! `(name, folder_id)` cua `files` va ghi de co phien ban (Req 7, 11.9) do
//! `UploadSessionService::complete` dam bao nhu upload thuong.
use laravel::model::create;

use crate::models::{Folder, User};
use crate::services::upload_sessions::UploadError;

pub const MAX_DEPTH: usize = 32;
pub const MAX_SEGMENT_LEN: usize = 255;
pub const MAX_PATH_LEN: usize = 1024;

/// Duong dan da tach: cac thu muc con (theo thu tu) va ten file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelativePath {
    pub folders: Vec<String>,
    pub file_name: String,
}

/// Kiem tra `relative_path`: khong rong, khong tuyet doi (`/x`, `\x`, `C:`),
/// khong `..` / `.`, khong doan rong (`a//b`, `a/`), khong dau `\`, khong
/// ky tu dieu khien. Dung `/` lam dau phan cach.
pub fn parse_relative_path(path: &str) -> Result<RelativePath, String> {
    if path.trim().is_empty() {
        return Err("relative_path must not be empty".into());
    }
    if path.len() > MAX_PATH_LEN {
        return Err("relative_path is too long".into());
    }
    if path.starts_with('/') || path.starts_with('\\') {
        return Err("relative_path must not be absolute".into());
    }
    if path.contains('\\') {
        return Err("relative_path must use '/' as separator".into());
    }
    let mut segments: Vec<&str> = path.split('/').collect();
    if segments.first().is_some_and(|first| {
        first.len() >= 2 && first.as_bytes()[1] == b':' && first.as_bytes()[0].is_ascii_alphabetic()
    }) {
        return Err("relative_path must not be absolute".into());
    }
    for segment in &segments {
        if segment.is_empty() {
            return Err("relative_path must not contain empty segments".into());
        }
        if *segment == ".." || *segment == "." {
            return Err("relative_path must not contain '.' or '..' segments".into());
        }
        if segment.trim().is_empty() || segment.len() > MAX_SEGMENT_LEN || segment.chars().any(char::is_control) {
            return Err("relative_path contains an invalid segment".into());
        }
        if segment.trim() != *segment {
            return Err("relative_path segments must not start or end with whitespace".into());
        }
    }
    if segments.len() > MAX_DEPTH {
        return Err("relative_path is too deep".into());
    }
    let file_name = segments.pop().unwrap_or_default().to_string();
    Ok(RelativePath {
        folders: segments.into_iter().map(str::to_string).collect(),
        file_name,
    })
}

/// Tao (neu thieu) chuoi thu muc con duoi `parent_id`, tra id thu muc cuoi.
/// Thu muc moi: user la admin, `permission` ke thua cua cha (tru admin toan
/// cuc), role cua member cha duoc ke thua — giong `folders/create`.
/// Thu muc da co (chua xoa mem, cung ten, cung cha) duoc dung lai.
pub async fn ensure_subfolders(user: &User, parent_id: i64, folders: &[String]) -> Result<i64, UploadError> {
    let mut current = Folder::find_alive(parent_id)
        .await?
        .ok_or(UploadError::FolderNotFound)?;
    let is_admin = user.has_role("admin").await?;
    for name in folders {
        let existing = Folder::query()
            .filter(Folder::deleted_at.is_null() & Folder::name.eq(name.as_str()) & Folder::folder_id.eq(current.id))
            .first()
            .await?;
        current = match existing {
            Some(folder) => folder,
            None => {
                let permission = if is_admin {
                    "create,read,update,delete".to_string()
                } else {
                    current.permission.clone()
                };
                let folder: Folder = create!(Folder {
                    name: name.clone(),
                    folder_id: current.id,
                    permission: permission,
                })
                .await?;
                folder.init_authored_folder().await?;
                user.assign_role(&format!("Folder.{}.admin", folder.id)).await?;
                folder.assign_role_after_create(&current).await?;
                folder
            }
        };
    }
    Ok(current.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_folders_and_file_name() {
        let parsed = parse_relative_path("a/b/c.txt").unwrap();
        assert_eq!(parsed.folders, vec!["a", "b"]);
        assert_eq!(parsed.file_name, "c.txt");
        let flat = parse_relative_path("c.txt").unwrap();
        assert!(flat.folders.is_empty());
    }

    #[test]
    fn rejects_unsafe_paths() {
        for bad in [
            "", "  ", "/a/b", "\\a", "C:/x", "c:", "../a", "a/../b", "a/..", "./a", "a/./b", "a//b", "a/", "a\\b",
            "a/\0b", " a/b", "a/ b",
        ] {
            assert!(parse_relative_path(bad).is_err(), "should reject {bad:?}");
        }
        assert!(parse_relative_path(&"a/".repeat(MAX_DEPTH + 1)).is_err());
    }
}
