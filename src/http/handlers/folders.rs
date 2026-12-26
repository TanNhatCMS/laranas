use laravel::auth::Authenticated;
use laravel::db::{self, Driver, col, values};
use laravel::model::create;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::handlers::common::{check_folder_permission, on_own_task, required_id};
use crate::http::{respond, serialize, validate};
use crate::models::{File, Folder, FolderShortcut, User};
use crate::services::activity_log::{
    ACTION_CREATED, ACTION_DELETED, ACTION_MOVED, ACTION_RENAMED, ACTION_RESTORED, ActivityLogService,
};
use crate::services::changes::{ChangeAction, Changes};
use crate::services::file_versions::FileVersionService;
use crate::services::messages;
use crate::services::quota::QuotaService;
use crate::services::shared_drives::SharedDriveService;
use crate::services::thumbnails::ThumbnailService;

/// POST /api/v1/folders — chi tiet mot folder: parent, files, children,
/// files_count, children_count, members. Quyen `read`.
pub async fn index(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(id) = required_id(&body) else {
        return Ok(respond::bad_request(messages::required("ID")));
    };
    if let Some(err) = check_folder_permission(&user, id, "read", false).await? {
        return Ok(err);
    }
    let Some(folder) = Folder::find_alive(id).await? else {
        return Ok(respond::not_found(messages::not_found("Thư mục")));
    };

    let role_ids = folder_role_ids(&user).await?;
    let mut value = folder_detail_json(&folder, &user).await?;
    // Non-admin: gan `role` cho folder, chuoi parent va children.
    if !user.has_role("admin").await? {
        if let Some(role) = role_ids.iter().find(|(fid, _)| *fid == folder.id) {
            value["role"] = json!(role.1);
        }
        if let Some(parent) = value.get_mut("parent")
            && !parent.is_null()
        {
            annotate_role(parent, &role_ids);
        }
        if let Some(children) = value.get_mut("children").and_then(|c| c.as_array_mut()) {
            for child in children.iter_mut() {
                annotate_role(child, &role_ids);
            }
        }
    }

    let members = folder.members().await?;
    Ok(respond::ok(json!({
        "folders": value,
        "members": serialize::members_json(&members),
    })))
}

/// `(folder_id, role)` cua user, bo role la (< 3 phan).
async fn folder_role_ids(user: &User) -> laravel::Result<Vec<(u64, String)>> {
    let mut out = Vec::new();
    for role in user.role_names().await? {
        let parts: Vec<&str> = role.split('.').collect();
        if parts.len() < 3 || parts[0] != "Folder" {
            continue;
        }
        if let Ok(id) = parts[1].parse::<u64>() {
            out.push((id, parts[2].to_string()));
        }
    }
    Ok(out)
}

fn annotate_role(value: &mut Value, role_ids: &[(u64, String)]) {
    if let Some(id) = value.get("id").and_then(|v| v.as_u64())
        && let Some((_, role)) = role_ids.iter().find(|(fid, _)| *fid == id)
    {
        value["role"] = json!(role);
    }
}

/// Folder day du: parent (to cao nhat — nhu goc), files, children, counts.
async fn folder_detail_json(folder: &Folder, user: &User) -> laravel::Result<Value> {
    let perms = folder.folder_permission(user).await?;
    let mut value = serialize::folder_json(folder, &perms);

    // Parent: goc di len toi to cao nhat roi gan vao `parent`.
    let mut top_parent: Option<Folder> = None;
    let mut current = folder.parent().await?;
    while let Some(parent) = current {
        top_parent = Some(parent.clone());
        current = parent.parent().await?;
    }
    value["parent"] = match top_parent {
        Some(parent) => {
            let parent_perms = parent.folder_permission(user).await?;
            serialize::folder_json(&parent, &parent_perms)
        }
        None => Value::Null,
    };

    let children = Folder::children_alive(folder.id).await?;
    let mut children_json = Vec::new();
    for child in &children {
        let child_perms = child.folder_permission(user).await?;
        children_json.push(serialize::folder_json(child, &child_perms));
    }
    value["children"] = json!(children_json);
    value["children_count"] = json!(children.len());

    let files = crate::models::File::alive_in_folder(folder.id).await?;
    let mut files_json = Vec::new();
    for file in &files {
        let file_perms = file.file_permissions(user).await?;
        let upload_by = file.upload_by_name().await?;
        files_json.push(serialize::file_json(file, &file_perms, &upload_by));
    }
    value["files"] = json!(files_json);
    value["files_count"] = json!(files.len());

    Ok(value)
}

/// POST /api/v1/folders/create — tao folder con. Body `{id: parent_id, name,
/// permission?}`.
pub async fn store(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(parent_id) = required_id(&body) else {
        return Ok(respond::bad_request(messages::required("ID")));
    };
    if let Some(err) = check_folder_permission(&user, parent_id, "create", false).await? {
        return Ok(err);
    }
    let Some(parent_folder) = Folder::find_alive(parent_id).await? else {
        return Ok(respond::not_found(messages::not_found("Thư mục")));
    };
    let Some(name) = validate::as_str(&body, "name") else {
        return Ok(respond::bad_request(messages::required("tên")));
    };
    if name.trim().is_empty() {
        return Ok(respond::bad_request(messages::required("tên")));
    }
    if let Some(permission_csv) = validate::as_csv(&body, "permission")
        && let Err(message) = validate::check_csv_values(&permission_csv, &crate::models::PERMISSIONS, "Permission")
    {
        return Ok(respond::bad_request(message));
    }
    // Ten duy nhat trong cung parent.
    if Folder::query()
        .filter(Folder::deleted_at.is_null() & Folder::name.eq(name) & Folder::folder_id.eq(parent_id))
        .count()
        .await?
        > 0
    {
        return Ok(respond::bad_request(messages::unique("Tên")));
    }

    let mut permissions =
        validate::as_csv(&body, "permission").unwrap_or_else(|| "create,read,update,delete".to_string());
    if !user.has_role("admin").await? {
        permissions = parent_folder.permission.clone();
    }

    let folder: Folder = create!(Folder {
        name: name.to_string(),
        folder_id: parent_id,
        permission: permissions,
    })
    .await?;

    folder.init_authored_folder().await?;
    user.assign_role(&format!("Folder.{}.admin", folder.id)).await?;
    folder.assign_role_after_create(&parent_folder).await?;
    ActivityLogService::record_folder(&user, ACTION_CREATED, folder.id, None).await;
    Changes::record_folder(Some(user.id), ChangeAction::Created, &folder, None).await?;

    let perms = folder.folder_permission(&user).await?;
    let folder_json = serialize::folder_json(&folder, &perms);
    let members = parent_folder.members().await?;
    Ok(respond::message_with_data(
        "Folder created!",
        json!({ "folder": folder_json, "m": serialize::members_json(&members) }),
    ))
}

/// POST /api/v1/folders/update — doi ten / doi parent / doi permission (chi
/// admin duoc doi permission, kem `updateChildrenPermission` de quy).
pub async fn update(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(id) = required_id(&body) else {
        return Ok(respond::bad_request(messages::required("ID")));
    };
    let Some(folder) = Folder::find_alive(id).await? else {
        return Ok(respond::bad_request(messages::exists("Thư mục")));
    };
    let Some(name) = validate::as_str(&body, "name") else {
        return Ok(respond::bad_request(messages::required("tên")));
    };
    if let Some(err) = check_folder_permission(&user, id, "update", false).await? {
        return Ok(err);
    }
    // Chuyen sang cha khac: cha moi phai con song va user co quyen `update` tren do (nhu `files::update`).
    let new_parent = match validate::as_u64(&body, "folder_id") {
        Some(target) if Some(target) != folder.folder_id => {
            let Some(parent) = Folder::find_alive(target).await? else {
                return Ok(respond::not_found(messages::not_found("Thư mục")));
            };
            if let Some(err) = check_folder_permission(&user, target, "update", false).await? {
                return Ok(err);
            }
            Some(parent)
        }
        _ => None,
    };
    let permissions = if user.has_role("admin").await? {
        validate::as_csv(&body, "permission")
    } else {
        None
    };
    if let Some(csv) = &permissions
        && let Err(message) = validate::check_csv_values(csv, &crate::models::PERMISSIONS, "Permission")
    {
        return Ok(respond::bad_request(message));
    }
    if let Err(refused) = Box::pin(apply_update(
        &user,
        &folder,
        name,
        new_parent.as_ref(),
        permissions.as_deref(),
    ))
    .await?
    {
        return Ok(refused);
    }

    let old_name = folder.name.clone();
    let old_parent = folder.folder_id;
    let folder = Folder::find_alive(id).await?.unwrap();
    if folder.name != old_name {
        let props = json!({ "old_name": old_name, "new_name": folder.name });
        ActivityLogService::record_folder(&user, ACTION_RENAMED, id, Some(props)).await;
    }
    if folder.folder_id != old_parent {
        let props = json!({ "from_folder_id": old_parent, "to_folder_id": folder.folder_id });
        ActivityLogService::record_folder(&user, ACTION_MOVED, id, Some(props)).await;
    }
    let (action, previous_parent) = if folder.folder_id != old_parent {
        (ChangeAction::Moved, old_parent)
    } else if folder.name != old_name {
        (ChangeAction::Renamed, None)
    } else {
        (ChangeAction::Updated, None)
    };
    Changes::record_folder(Some(user.id), action, &folder, previous_parent).await?;
    let perms = folder.folder_permission(&user).await?;
    Ok(respond::message_with_data(
        "Đã chỉnh sửa thư mục!",
        json!({ "folder": serialize::folder_json(&folder, &perms) }),
    ))
}

/// Ghi ten / cha moi / permission trong mot transaction. `Err(response)`: bi tu choi, chua ghi gi.
async fn apply_update(
    user: &User,
    folder: &Folder,
    name: &str,
    new_parent: Option<&Folder>,
    permissions: Option<&str>,
) -> laravel::Result<Result<(), Response>> {
    let id = folder.id;
    // Chay lai khi deadlock voi mot lan chuyen file, tai len hay xoa dang giu cac hang quota nay.
    db::transaction_with_attempts(3, async |tx| {
        if let Some(parent) = new_parent {
            // Tuan tu hoa viec chuyen thu muc: hai lan chuyen cheo nhau co the tao vong.
            if tx.driver() == Driver::Postgres {
                db::query!("SELECT pg_advisory_xact_lock(5494490482400085326)")
                    .select()
                    .await?;
            }
            let tree = QuotaService::tree_folder_ids(id).await?;
            if tree.contains(&parent.id) {
                return Ok(Err(respond::bad_request(messages::folder_move_cycle())));
            }
            // Folder chuyen di ke thua thanh vien cua cha moi: chuyen folder goc cua drive la them
            // nguoi vao drive ma khong qua admin.
            if SharedDriveService::tree_holds_drive_root(id).await? {
                return Ok(Err(respond::bad_request(messages::drive_root_not_movable())));
            }
        }
        // Trung ten trong thu muc cha dich (tru chinh no), ke ca folder trong thung rac: unique
        // `(folder_id, name)` tinh ca chung. So sanh `folder_id` o phia Rust vi `eq(NULL)`
        // trong SQL khong bao gio dung (folder goc co `folder_id = NULL`).
        let parent_id = new_parent.map(|parent| parent.id).or(folder.folder_id);
        let same_name = Folder::query()
            .filter(Folder::name.eq(name) & Folder::id.ne(id))
            .get()
            .await?;
        if same_name.iter().any(|f| f.folder_id == parent_id) {
            return Ok(Err(respond::bad_request(messages::unique("Tên thư mục"))));
        }

        if let Some(parent) = new_parent {
            if let Some(refused) = QuotaService::move_folder_tree(id, parent.id, name).await? {
                return Ok(Err(respond::move_refused(refused)));
            }
            if let Some(old_id) = folder.folder_id
                && let Some(old_parent) = Folder::find_with_trashed(old_id).await?
            {
                folder.drop_inherited_roles(&old_parent, user).await?;
            }
            folder.assign_role_after_create(parent).await?;
        } else {
            db::table("folders")
                .filter(col("id").eq(id))
                .update(values! { name: name.to_string() })
                .await?;
        }
        if let Some(permissions) = permissions {
            folder.update_children_permission(permissions).await?;
        }
        Ok(Ok(()))
    })
    .await
}

/// POST /api/v1/folders/delete — 2 tang: chua xoa mem -> soft-delete +
/// `deleteChildren`; da xoa mem -> xoa file storage + forceDelete.
pub async fn destroy(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(id) = required_id(&body) else {
        return Ok(respond::bad_request(messages::required("ID")));
    };
    if let Some(err) = check_folder_permission(&user, id, "delete", true).await? {
        return Ok(err);
    }
    let Some(mut folder) = Folder::find_with_trashed(id).await? else {
        return Ok(respond::not_found(messages::not_found("Folder")));
    };

    let message = if folder.is_trashed() {
        if let Some(err) = refuse_drive_purge(&user, id).await? {
            return Ok(err);
        }
        purge(&folder).await?;
        ActivityLogService::record_folder(&user, ACTION_DELETED, folder.id, Some(json!({ "permanent": true }))).await;
        Changes::record_folder(Some(user.id), ChangeAction::Deleted, &folder, None).await?;
        messages::deleted_permanently("Thư mục")
    } else {
        folder.soft_delete().await?;
        folder.delete_children().await?;
        ActivityLogService::record_folder(&user, ACTION_DELETED, folder.id, None).await;
        Changes::record_folder(Some(user.id), ChangeAction::Trashed, &folder, None).await?;
        messages::deleted("Thư mục")
    };

    Ok(respond::message_with_data(
        message,
        json!({ "folder": { "id": folder.id, "name": folder.name } }),
    ))
}

/// 403 khi nguoi khong phai admin toan cuc xoa vinh vien folder goc cua drive (hoac folder chua no).
async fn refuse_drive_purge(user: &User, folder_id: u64) -> laravel::Result<Option<Response>> {
    if user.has_role("admin").await? || !SharedDriveService::tree_holds_drive_root(folder_id).await? {
        return Ok(None);
    }
    Ok(Some(respond::forbidden(messages::drive_purge_admin_only())))
}

/// Xoa object cua moi file trong cay roi xoa hang DB. Chay tren task rieng: mo o dia cua tung
/// file long trong request lam tran stack 2 MiB.
async fn purge(folder: &Folder) -> laravel::Result<()> {
    let folder = folder.clone();
    on_own_task(move || async move {
        folder.delete_files_in_storage().await?;
        force_delete_with_quota(&folder).await
    })
    .await?
}

/// Xoa vinh vien folder va giai phong quota cua moi file trong cay, cung
/// mot transaction (Req 8.4).
async fn force_delete_with_quota(folder: &Folder) -> laravel::Result<()> {
    let (version_paths, file_ids) = db::transaction(async |_tx| {
        QuotaService::release_folder_tree(folder.id).await?;
        // Go phien ban cua moi file trong cay (Req 7.7); object xoa sau commit.
        let mut paths = Vec::new();
        let mut file_ids = Vec::new();
        let mut stack = vec![folder.id];
        while let Some(folder_id) = stack.pop() {
            for file in File::all_in_folder(folder_id).await? {
                paths.extend(FileVersionService::detach_all_on(&file).await?);
                file_ids.push(file.id);
            }
            for child in Folder::children_with_trashed(folder_id).await? {
                stack.push(child.id);
            }
        }
        ThumbnailService::forget_media(&file_ids).await?;
        folder.force_delete().await?;
        Ok((paths, file_ids))
    })
    .await?;
    FileVersionService::delete_objects_of(&version_paths).await;
    // Thumbnail cua file trong cay (Req 10.5), xoa sau commit.
    ThumbnailService::delete_many(&file_ids).await;
    Ok(())
}

/// POST /api/v1/folders/restore — khoi phuc folder + con (de quy). Quyen
/// `delete` (nhu goc).
pub async fn restore(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(id) = required_id(&body) else {
        return Ok(respond::bad_request(messages::required("ID")));
    };
    let Some(mut folder) = Folder::find_with_trashed(id).await? else {
        return Ok(respond::not_found(messages::not_found("Thư mục")));
    };
    if let Some(err) = check_folder_permission(&user, id, "delete", true).await? {
        return Ok(err);
    }
    folder.restore().await?;
    folder.restore_children().await?;
    ActivityLogService::record_folder(&user, ACTION_RESTORED, folder.id, None).await;
    Changes::record_folder(Some(user.id), ChangeAction::Restored, &folder, None).await?;

    Ok(respond::ok_msg(
        "Thư mục đã được khôi phục!",
        json!({ "folder": serialize::folder_json(&folder, &folder.folder_permission(&user).await?) }),
    ))
}

/// POST /api/v1/folders/delete-permanently — xoa file storage + forceDelete.
pub async fn delete_permanently(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(id) = required_id(&body) else {
        return Ok(respond::bad_request(messages::required("ID")));
    };
    if let Some(err) = check_folder_permission(&user, id, "delete", false).await? {
        return Ok(err);
    }
    let Some(folder) = Folder::find_with_trashed(id).await? else {
        return Ok(respond::not_found(messages::not_found("Thư mục")));
    };
    if let Some(err) = refuse_drive_purge(&user, id).await? {
        return Ok(err);
    }
    purge(&folder).await?;
    ActivityLogService::record_folder(&user, ACTION_DELETED, folder.id, Some(json!({ "permanent": true }))).await;
    Changes::record_folder(Some(user.id), ChangeAction::Deleted, &folder, None).await?;
    Ok(respond::message_with_data(
        messages::deleted_permanently("Thư mục"),
        json!({ "folder": { "id": folder.id, "name": folder.name } }),
    ))
}

/// POST /api/v1/folders/file-search — tim file trong folder theo `name`/`path`.
pub async fn search_file(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(id) = required_id(&body) else {
        return Ok(respond::bad_request(messages::required("ID")));
    };
    if let Some(err) = check_folder_permission(&user, id, "read", false).await? {
        return Ok(err);
    }
    let Some(folder) = Folder::find_alive(id).await? else {
        return Ok(respond::not_found(messages::not_found("Thư mục")));
    };
    let name = validate::as_str(&body, "name").unwrap_or("");
    let files = crate::models::File::query()
        .filter(
            crate::models::File::deleted_at.is_null()
                & crate::models::File::folder_id.eq(folder.id)
                & (crate::models::File::name.contains(name) | crate::models::File::path.contains(name)),
        )
        .order_by(crate::models::File::id)
        .get()
        .await?;
    let mut files_json = Vec::new();
    for file in &files {
        let perms = file.file_permissions(&user).await?;
        let upload_by = file.upload_by_name().await?;
        files_json.push(serialize::file_json(file, &perms, &upload_by));
    }
    Ok(respond::ok(json!({ "files": files_json })))
}

/// POST /api/v1/folders/set-shortcut — them/xoa folder khoi shortcut.
pub async fn set_shortcut(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(folder_id) = validate::as_u64(&body, "folder_id") else {
        return Ok(respond::bad_request(messages::required("folder id")));
    };
    let Some(shortcut) = validate::as_bool(&body, "shortcut") else {
        return Ok(respond::bad_request(messages::required("shortcut")));
    };
    let Some(folder) = Folder::find_alive(folder_id).await? else {
        return Ok(respond::not_found(messages::not_found("Thư mục")));
    };

    if shortcut {
        let exists = FolderShortcut::query()
            .filter(FolderShortcut::folder_id.eq(folder.id) & FolderShortcut::user_id.eq(user.id))
            .count()
            .await?
            > 0;
        if exists {
            return Ok(respond::fail(400, messages::unique("Folder shortcut")));
        }
        let _: FolderShortcut = create!(FolderShortcut {
            folder_id: folder.id,
            user_id: user.id,
        })
        .await?;
    } else {
        let exists = FolderShortcut::query()
            .filter(FolderShortcut::folder_id.eq(folder.id) & FolderShortcut::user_id.eq(user.id))
            .count()
            .await?
            > 0;
        if !exists {
            return Ok(respond::not_found(messages::not_found("Folder shortcut")));
        }
        db::table("folder_shortcuts")
            .filter(col("folder_id").eq(folder.id) & col("user_id").eq(user.id))
            .delete()
            .await?;
    }

    let message = if shortcut {
        messages::set_to_shortcut("thư mục")
    } else {
        messages::set_to_not_shortcut("thư mục")
    };
    Ok(Json(json!({ "message": message, "success": true })).into_response())
}
