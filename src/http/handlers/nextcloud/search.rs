//! Tìm kiếm thống nhất của client Nextcloud (docs/spec-nextcloud-compat.md NC-12).
//! LaraNAS chỉ có provider `files`: tìm file theo tên (bỏ dấu với member), chỉ những
//! mục user đọc được.

use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::http::{Request, Response};
use serde_json::json;

use crate::models::{File, Folder, User};
use crate::services::accents;
use crate::services::nextcloud::dav::access::Access;
use crate::services::nextcloud::errors::ocs;

/// Số kết quả tối đa khi client không gửi `limit`.
const DEFAULT_LIMIT: usize = 25;

/// `GET /ocs/v2.php/search/providers` (NC-12): chỉ có provider `files`.
pub async fn providers() -> Response {
    ocs::ok(json!([{ "id": "files", "appId": "files", "name": "Tệp", "order": 0 }]))
}

/// `GET /ocs/v2.php/search/providers/files/search?term=&limit=` (NC-12).
pub async fn search(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    let query = request.uri().query().unwrap_or_default();
    let param = |name: &str| {
        url::form_urlencoded::parse(query.as_bytes())
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
    };
    let term = param("term").unwrap_or_default();
    let limit = param("limit")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(DEFAULT_LIMIT)
        .clamp(1, 100);
    if term.trim().is_empty() {
        return Ok(payload(json!([])));
    }
    let access = Access::load(&user).await?;
    let wanted = accents::search_key(&term);
    let files = if access.is_admin {
        // Như tìm kiếm của web: LIKE theo từ gốc, chặn số dòng bằng limit.
        File::query()
            .filter(
                File::deleted_at.is_null()
                    & File::file_type.ne("link")
                    & (File::name.contains(term.as_str()) | File::path.contains(term.as_str())),
            )
            .order_by(File::id)
            .limit(limit as u64)
            .get()
            .await?
    } else {
        // Member: file trong các folder mình vào được và file được chia sẻ thẳng; lọc bỏ dấu sau
        // khi tải (tập folder chia sẻ là có hạn nên không cần LIKE hoàn hảo).
        let folder_ids: Vec<u64> = access.folders.keys().copied().collect();
        let file_ids: Vec<u64> = access.files.keys().copied().collect();
        if folder_ids.is_empty() && file_ids.is_empty() {
            Vec::new()
        } else {
            File::query()
                .filter(
                    File::deleted_at.is_null()
                        & (File::folder_id.is_in(&folder_ids) | File::id.is_in(&file_ids))
                        & File::file_type.ne("link"),
                )
                .order_by(File::id)
                .limit(2000)
                .get()
                .await?
                .into_iter()
                .filter(|file| {
                    file.name
                        .as_deref()
                        .is_some_and(|name| accents::search_key(name).contains(&wanted))
                })
                .take(limit)
                .collect()
        }
    };
    let mut parents = parent_names(&files).await?;
    if !access.is_admin {
        // File chia sẻ thẳng nằm ở gốc: không lộ tên folder chứa nó.
        parents.retain(|id, _| access.folders.contains_key(id));
    }
    let entries = files
        .iter()
        .map(|file| {
            let parent = parents.get(&file.folder_id).cloned().unwrap_or_default();
            let path = if parent.is_empty() {
                format!("/{}", file.name.clone().unwrap_or_default())
            } else {
                format!("/{parent}/{}", file.name.clone().unwrap_or_default())
            };
            json!({
                "title": file.name,
                "subline": parent,
                "resourceUrl": format!("/apps/files/?fileId={}", file.id),
                "icon": "icon-files",
                "rounded": false,
                "attributes": { "fileId": file.id.to_string(), "path": path },
            })
        })
        .collect();
    Ok(payload(entries))
}

fn payload(entries: serde_json::Value) -> Response {
    ocs::ok(json!({ "name": "Tệp", "paginated": false, "entries": entries, "cursor": null }))
}

/// Tên thư mục cha của các kết quả, một truy vấn cho tất cả.
async fn parent_names(files: &[File]) -> laravel::Result<HashMap<u64, String>> {
    let ids: Vec<u64> = files.iter().map(|file| file.folder_id).collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = Folder::query()
        .filter(Folder::id.is_in(&ids))
        .get()
        .await?
        .into_iter()
        .map(|folder| (folder.id, folder.name))
        .collect();
    Ok(rows)
}
