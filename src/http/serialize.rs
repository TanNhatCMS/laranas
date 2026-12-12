use serde_json::{Value, json};

use crate::models::{File, Folder, Members, ShareLink, User};
use crate::services::permissions::FolderPermissions;

/// User serialize goc: `id, name, username, created_at, updated_at`
/// (an `password`/`remember_token`).
pub fn user_json(user: &User) -> Value {
    json!({
        "id": user.id,
        "name": user.name,
        "username": user.username,
        "created_at": user.created_at,
        "updated_at": user.updated_at,
    })
}

fn permissions_json(perms: &FolderPermissions) -> Value {
    json!({
        "create": perms.create,
        "read": perms.read,
        "update": perms.update,
        "delete": perms.delete,
    })
}

/// Folder serialize: `permission` o day la OBJECT bool (nhu hau het handler
/// goc ghi de), `permissions` luon la object bool, `_display: true`.
/// Dung `folder_json_raw` khi can giu `permission` la chuoi CSV goc
/// (vd cay `foldersHome`).
pub fn folder_json(folder: &Folder, perms: &FolderPermissions) -> Value {
    let mut value = folder_json_raw(folder, perms);
    value["permission"] = permissions_json(perms);
    value
}

pub fn folder_json_raw(folder: &Folder, perms: &FolderPermissions) -> Value {
    json!({
        "id": folder.id,
        "name": folder.name,
        "permission": folder.permission,
        "folder_id": folder.folder_id,
        "deleted_at": folder.deleted_at,
        "created_at": folder.created_at,
        "updated_at": folder.updated_at,
        "_display": true,
        "permissions": permissions_json(perms),
    })
}

/// File serialize: `size` ra so khi parse duoc (DB luu string — xem
/// ke-hoach §5.4), `permissions` object bool, `_display: true`,
/// `upload_by` la ten nguoi upload (thay cho object `user`).
pub fn file_json(file: &File, perms: &FolderPermissions, upload_by: &str) -> Value {
    let size: Value = match file.size.parse::<i64>() {
        Ok(n) => json!(n),
        Err(_) => json!(file.size),
    };
    json!({
        "id": file.id,
        "name": file.name,
        "path": file.path,
        "type": file.file_type,
        "size": size,
        "folder_id": file.folder_id,
        "user_id": file.user_id,
        "version": file.version,
        "deleted_at": file.deleted_at,
        "created_at": file.created_at,
        "updated_at": file.updated_at,
        "_display": true,
        "permissions": permissions_json(perms),
        "upload_by": upload_by,
    })
}

/// Share link serialize. Never exposes `token_hash`.
pub fn share_link_json(link: &ShareLink) -> Value {
    json!({
        "id": link.id,
        "shareable_type": link.shareable_type,
        "shareable_id": link.shareable_id,
        "role": link.role,
        "expires_at": link.expires_at,
        "block_download": link.block_download,
        "created_by": link.created_by,
        "revoked_at": link.revoked_at,
        "created_at": link.created_at,
        "updated_at": link.updated_at,
    })
}

pub fn members_json(members: &Members) -> Value {
    json!({
        "admin": members.admin.iter().map(user_json).collect::<Vec<_>>(),
        "editors": members.editors.iter().map(user_json).collect::<Vec<_>>(),
        "viewers": members.viewers.iter().map(user_json).collect::<Vec<_>>(),
    })
}
