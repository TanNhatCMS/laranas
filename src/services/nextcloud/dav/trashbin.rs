//! Thùng rác qua WebDAV: `/remote.php/dav/trashbin/{user}` (docs/spec-nextcloud-compat.md
//! NC-13). Liệt kê, khôi phục và xóa vĩnh viễn đi qua đúng dịch vụ của LaraNAS (khôi phục như
//! `files::restore`/`folders::restore`, xóa vĩnh viễn như `delete_permanently`) để nhật ký,
//! `changes`, quota, phiên bản và thumbnail không lệch với đường web/API.
//!
//! Tên mục trong thùng rác là `{tên}.d{giây xóa}` (thêm `-{id}` khi (tên, giây) trùng); client
//! gọi lại đúng tên đó trong URL của `MOVE`/`DELETE`, nên tra cứu là so khớp chuỗi.
//!
//! Vì unique `(folder_id, name)` của DB tính cả hàng đã xóa mềm, một tên chỉ có đúng một hàng
//! trong một thư mục: khôi phục **tại chỗ** không bao giờ đụng tên; chỉ khôi phục về `Home`
//! (khi cha đã vào thùng rác) mới cần tìm tên trống, và phép chuyển nhà phải chạy **trong khi
//! hàng còn ở thùng rác** — nếu không, UPDATE `deleted_at = NULL` sẽ vấp constraint.

use std::collections::HashMap;

use laravel::db;
use laravel::http::{Method, Request, Response, StatusCode};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;

use super::access::Access;
use super::files::{Depth, multistatus_response};
use super::paths;
use super::props;
use super::xml::{DavResponse, NS_NC, NS_OC, PropName, PropValue, Requested, multistatus};
use crate::models::{File, Folder, User};
use crate::services::activity_log::{
    ACTION_DELETED, ACTION_MOVED, ACTION_RENAMED, ACTION_RESTORED, ActivityLogService,
};
use crate::services::changes::{ChangeAction, Changes};
use crate::services::file_disk;
use crate::services::file_versions::FileVersionService;
use crate::services::messages;
use crate::services::nextcloud::{INSTANCE_ID, errors::CompatError};
use crate::services::quota::QuotaService;
use crate::services::shared_drives::SharedDriveService;
use crate::services::storage as storage_service;
use crate::services::storage::StorageError;
use crate::services::thumbnails::ThumbnailService;

/// Điểm vào của collection `trashbin/{user}`. `owner` là đoạn `{user}` client đã gọi (được
/// giữ nguyên trong href); `rest` là các đoạn sau nó. Method không hỗ trợ ở một địa chỉ hợp
/// lệ là 405; địa chỉ lạ là 404.
pub async fn handle(
    user: &User,
    owner: &str,
    rest: &[String],
    method: &Method,
    request: &Request,
) -> laravel::Result<Response> {
    let access = Access::load(user).await?;
    let segments: Vec<&str> = rest.iter().map(String::as_str).collect();
    match (method.as_str(), segments.as_slice()) {
        ("PROPFIND", []) | ("PROPFIND", ["trash"]) => propfind(&access, owner, rest, request).await,
        ("DELETE", ["trash"]) => empty_trash(&access).await,
        ("PROPFIND", ["trash", name]) => {
            let (item, href_name) = lookup(&access, name, Listed).await?;
            propfind_item(owner, &item, &href_name, request).await
        }
        ("MOVE", ["trash", name]) => {
            let (item, _) = lookup(&access, name, Reachable).await?;
            restore(&access, item).await
        }
        ("DELETE", ["trash", name]) => {
            let (item, _) = lookup(&access, name, Reachable).await?;
            purge(&access, item).await.map(|_| no_content())
        }
        (_, []) | (_, ["trash"]) | (_, ["trash", _]) => Err(CompatError::MethodNotAllowed.into()),
        _ => Err(paths::not_found().into()),
    }
}

// ----------------------------------------------------------------- liệt kê

/// Một mục trong thùng rác mà user nhìn thấy.
#[expect(
    clippy::large_enum_variant,
    reason = "File/Folder được giữ thoáng qua mỗi request; boxing sẽ lan vào mọi match của module"
)]
enum Trashed {
    File(File),
    Folder(Folder),
}

impl Trashed {
    fn id(&self) -> u64 {
        match self {
            Self::File(file) => file.id,
            Self::Folder(folder) => folder.id,
        }
    }

    fn name(&self) -> &str {
        match self {
            Self::File(file) => file.name.as_deref().unwrap_or_default(),
            Self::Folder(folder) => folder.name.as_str(),
        }
    }

    fn deleted_at(&self) -> Timestamp {
        match self {
            Self::File(file) => file.deleted_at.expect("mục thùng rác có deleted_at"),
            Self::Folder(folder) => folder.deleted_at.expect("mục thùng rác có deleted_at"),
        }
    }
}

/// Tập mục thùng rác mà một request chạm tới.
///
/// - [Listed]: mục xuất hiện trong PROPFIND — cha **còn sống** (con của một thư mục đã vào
///   thùng rác không liệt kê riêng; khôi phục cha là khôi phục cả cây).
/// - [Reachable]: mục client vẫn gọi được bằng `MOVE`/`DELETE` trên danh sách nó cache từ
///   trước — cha còn tồn tại (kể cả đã vào thùng rác), đúng kịch bản "khôi phục về `Home`"
///   của NC-13 sau khi cha bị xóa mềm.
#[derive(Clone, Copy)]
enum Scope {
    Listed,
    Reachable,
}
use Scope::{Listed, Reachable};
/// Thùng rác mà `user` chạm tới (NC-13): folder và file đã xóa mềm mà cha tồn tại và user có
/// quyền `delete` trên cha (admin toàn cục: tất cả). File `link` không hiện trong DAV cũng
/// không chạm được.
async fn visible_trash(access: &Access, scope: Scope) -> laravel::Result<Vec<Trashed>> {
    let mut items = Vec::new();
    let folders = Folder::query()
        .filter(Folder::deleted_at.is_not_null())
        .order_by(Folder::id)
        .get()
        .await?;
    for folder in folders {
        if parent_deletable(access, folder.folder_id, scope).await? {
            items.push(Trashed::Folder(folder));
        }
    }
    let files = File::query()
        .filter(File::deleted_at.is_not_null() & File::file_type.ne("link"))
        .order_by(File::id)
        .get()
        .await?;
    for file in files {
        if parent_deletable(access, Some(file.folder_id), scope).await? {
            items.push(Trashed::File(file));
        }
    }
    // Mới xóa trước; cùng lúc thì id lớn trước — như thùng rác trên web.
    items.sort_by(|a, b| b.deleted_at().cmp(&a.deleted_at()).then(b.id().cmp(&a.id())));
    Ok(items)
}

/// Cha tồn tại (theo [Scope]) và user có quyền `delete` trên cha.
async fn parent_deletable(access: &Access, parent_id: Option<u64>, scope: Scope) -> laravel::Result<bool> {
    let Some(parent_id) = parent_id else {
        return Ok(false);
    };
    let parent = match scope {
        Listed => Folder::find_alive(parent_id).await?,
        Reachable => Folder::find_with_trashed(parent_id).await?,
    };
    let Some(parent) = parent else {
        return Ok(false);
    };
    Ok(access.may(parent.id, |perms| perms.delete))
}

/// Tên href của từng mục: `{tên}.d{giây xóa}`; khi (tên, giây) trùng nhau thì mọi mục của
/// nhóm đều mang `-{id}` để client gọi lại được đúng mục mình muốn.
fn href_names(items: &[Trashed]) -> Vec<String> {
    let mut counts: HashMap<(String, i64), usize> = HashMap::new();
    for item in items {
        *counts
            .entry((item.name().to_string(), item.deleted_at().as_second()))
            .or_default() += 1;
    }
    items
        .iter()
        .map(|item| {
            let seconds = item.deleted_at().as_second();
            let base = format!("{}.d{seconds}", item.name());
            if counts[&(item.name().to_string(), seconds)] > 1 {
                format!("{base}-{}", item.id())
            } else {
                base
            }
        })
        .collect()
}

/// Tìm mục thùng rác theo tên href (đã percent-decode), trong đúng tập [Scope]: mục của
/// người khác và tên lạ đều là 404, không lộ sự tồn tại.
async fn lookup(access: &Access, raw: &str, scope: Scope) -> laravel::Result<(Trashed, String)> {
    let items = visible_trash(access, scope).await?;
    let names = href_names(&items);
    for (item, href_name) in items.into_iter().zip(names) {
        if href_name == raw {
            return Ok((item, href_name));
        }
    }
    Err(paths::not_found().into())
}

// ----------------------------------------------------------------- PROPFIND

/// `PROPFIND` (NC-13): 207 multistatus, mục được yêu cầu đứng đầu. `rest` rỗng là gốc
/// trashbin (depth 1 kèm collection `trash`); `["trash"]` là thùng rác (depth 1 kèm các mục);
/// `["trash", tên]` là một mục.
async fn propfind(access: &Access, owner: &str, rest: &[String], request: &Request) -> laravel::Result<Response> {
    let requested = super::xml::parse_propfind(request.content().map_or(&[], |bytes| bytes.as_ref()))?;
    let depth_one = Depth::parse(request.header("depth")) == Depth::One;
    let origin = request.origin();
    let mut href = format!("{origin}/remote.php/dav/trashbin/{}", paths::percent_encode(owner));
    for segment in rest {
        href.push('/');
        href.push_str(&paths::percent_encode(segment));
    }

    let (items, names, locations) = if rest.is_empty() {
        (Vec::new(), Vec::new(), Vec::new())
    } else {
        let items = visible_trash(access, Listed).await?;
        let names = href_names(&items);
        let locations = original_locations(&items).await?;
        (items, names, locations)
    };

    // Collection được yêu cầu đứng đầu: gốc trashbin hoặc `trash` — đều là collection nên
    // href kết thúc bằng `/`.
    let mut responses = vec![collection_response(format!("{href}/"))];
    if depth_one {
        if rest.is_empty() {
            responses.push(collection_response(format!("{href}/trash/")));
        } else {
            for ((item, name), location) in items.iter().zip(&names).zip(&locations) {
                responses.push(item_response(&origin, owner, item, name, location, &requested));
            }
        }
    }
    Ok(multistatus_response(multistatus(&responses)))
}

/// `PROPFIND` cho đúng một mục (mục thùng rác không có con được liệt kê riêng).
async fn propfind_item(owner: &str, item: &Trashed, href_name: &str, request: &Request) -> laravel::Result<Response> {
    let requested = super::xml::parse_propfind(request.content().map_or(&[], |bytes| bytes.as_ref()))?;
    let location = original_location(item).await?;
    let response = item_response(&request.origin(), owner, item, href_name, &location, &requested);
    Ok(multistatus_response(multistatus(&[response])))
}

fn collection_response(href: String) -> DavResponse {
    DavResponse {
        href,
        found: vec![
            (PropName::dav("resourcetype"), PropValue::Collection),
            (PropName::dav("displayname"), PropValue::Empty),
        ],
        missing: Vec::new(),
    }
}

fn item_response(
    origin: &str,
    owner: &str,
    item: &Trashed,
    href_name: &str,
    location: &str,
    requested: &Requested,
) -> DavResponse {
    let is_folder = matches!(item, Trashed::Folder(_));
    let mut response = DavResponse {
        href: format!(
            "{origin}/remote.php/dav/trashbin/{}/trash/{}{}",
            paths::percent_encode(owner),
            paths::percent_encode(href_name),
            if is_folder { "/" } else { "" }
        ),
        ..Default::default()
    };
    fill_from_available(&mut response, &item_props(item, href_name, location), requested);
    response
}

/// Đường dẫn gốc của từng mục (nơi nó từng nằm): breadcrumb của cha — cha luôn còn sống theo
/// luật liệt kê. Bỏ qua tên gốc `Home` như `full_path` của model.
async fn original_locations(items: &[Trashed]) -> laravel::Result<Vec<String>> {
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        out.push(original_location(item).await?);
    }
    Ok(out)
}

async fn original_location(item: &Trashed) -> laravel::Result<String> {
    let parent_id = match item {
        Trashed::File(file) => Some(file.folder_id),
        Trashed::Folder(folder) => folder.folder_id,
    };
    let Some(parent_id) = parent_id else {
        return Ok(String::new());
    };
    Ok(match Folder::find_alive(parent_id).await? {
        Some(parent) => parent.full_path().await?,
        None => String::new(),
    })
}

/// Bộ property có sẵn của một mục thùng rác; `oc:permissions` luôn `GD` (NC-13). Số liệu của
/// thư mục không dựng lại cả cây nên không có `oc:size`/`getcontentlength` (rơi vào propstat
/// 404 khi client xin) — client chỉ hiện số=size với file.
fn item_props(item: &Trashed, href_name: &str, location: &str) -> Vec<(PropName, PropValue)> {
    use PropValue::{Collection, Empty, Text};
    let seconds = item.deleted_at().as_second();
    let name = item.name();
    let mut props = vec![
        (PropName::dav("displayname"), Text(href_name.to_string())),
        (
            PropName::dav("resourcetype"),
            match item {
                Trashed::Folder(_) => Collection,
                Trashed::File(_) => Empty,
            },
        ),
        (
            PropName::dav("getlastmodified"),
            Text(props::http_date(Some(item.deleted_at()))),
        ),
        (PropName::dav("getetag"), Text(trash_etag(item))),
        oc("id", format!("{:08}{INSTANCE_ID}", item.id())),
        oc("fileid", item.id().to_string()),
        oc("permissions", "GD".to_string()),
        oc("favorite", "0".to_string()),
        nc("trashbin-filename", name.to_string()),
        nc("trashbin-original-location", location.to_string()),
        nc("trashbin-deletion-time", seconds.to_string()),
        nc("is-encrypted", "false".to_string()),
        nc("mount-type", String::new()),
        nc("hidden", "false".to_string()),
    ];
    if let Trashed::File(file) = item {
        props.push((PropName::dav("getcontentlength"), Text(file.size.to_string())));
        props.push((PropName::dav("getcontenttype"), Text(props::mime_type(name))));
        props.push(oc("size", file.size.to_string()));
    }
    props
}

/// Chọn từ `available` theo `requested` (`None` = allprop) rồi đẩy vào found/missing; property
/// lạ rơi vào propstat 404 như PROPFIND thường.
fn fill_from_available(response: &mut DavResponse, available: &[(PropName, PropValue)], requested: &Requested) {
    match requested {
        None => response.found.extend(available.iter().cloned()),
        Some(names) => {
            for name in names {
                match available.iter().find(|(prop, _)| prop == name) {
                    Some((prop, value)) => response.found.push((prop.clone(), value.clone())),
                    None => response.missing.push(name.clone()),
                }
            }
        }
    }
}

/// Etag của mục thùng rác: ổn định theo (id, giây xóa) — nội dung không thể đổi khi đã xóa.
fn trash_etag(item: &Trashed) -> String {
    format!("\"{}d{}\"", item.id(), item.deleted_at().as_second())
}

fn oc(name: &str, value: impl Into<String>) -> (PropName, PropValue) {
    (
        PropName {
            ns: NS_OC.to_string(),
            name: name.to_string(),
        },
        PropValue::Text(value.into()),
    )
}

fn nc(name: &str, value: impl Into<String>) -> (PropName, PropValue) {
    (
        PropName {
            ns: NS_NC.to_string(),
            name: name.to_string(),
        },
        PropValue::Text(value.into()),
    )
}

// ----------------------------------------------------------------- khôi phục

/// `MOVE …/trash/{mục}` → `…/restore/{tên}` (NC-13): khôi phục tại chỗ nếu cha còn sống; cha
/// đã vào thùng rác (hoặc mất) thì chuyển về gốc `Home` với tên không trùng. 201.
async fn restore(access: &Access, item: Trashed) -> laravel::Result<Response> {
    match item {
        Trashed::File(file) => {
            let file_id = file.id;
            restore_file(access, file).await?;
            let file = File::find_alive(file_id).await?.ok_or_else(paths::not_found)?;
            let etag = format!("\"{}v{}\"", file.id, file.version);
            Ok(""
                .with_status(StatusCode::CREATED)
                .with_header("etag", etag.clone())
                .with_header("oc-etag", etag)
                .with_header("oc-fileid", file.id.to_string()))
        }
        Trashed::Folder(folder) => {
            restore_folder(access, folder).await?;
            Ok("".with_status(StatusCode::CREATED))
        }
    }
}

/// Khôi phục file: chuyển nhà/đổi tên **trong khi hàng còn ở thùng rác** (unique
/// `(folder_id, name)` tính cả thùng rác, nên UPDATE `deleted_at = NULL` sẽ vấp constraint nếu
/// tên đích bị chiếm), rồi tăng `version` và ghi nhật ký/`changes` như `files::restore`.
async fn restore_file(access: &Access, mut file: File) -> laravel::Result<()> {
    let user = &access.user;
    let old_folder = file.folder_id;
    let name = file.name.clone().unwrap_or_default();

    let (dest_folder, dest_name) = match Folder::find_alive(old_folder).await? {
        Some(_) => (old_folder, name.clone()),
        None => {
            let home = Folder::home().await?.ok_or_else(paths::not_found)?;
            (home.id, free_file_name(home.id, &name).await?)
        }
    };
    // Chuyển nhà/đổi tên chạy TRONG KHI hàng còn ở thùng rác (unique `(folder_id, name)`
    // tính cả thùng rác — xem đầu module); đích từ chối vì hết chỗ thì 507, chưa ghi gì.
    let changed = dest_folder != old_folder || dest_name != name;
    if changed && QuotaService::move_file(&file, dest_folder, &dest_name).await?.is_some() {
        return Err(CompatError::InsufficientStorage.into());
    }

    let _ = Changes::claim_file(file.id, None)
        .await?
        .map_err(|_| paths::not_found())?;
    file.restore().await?;
    ActivityLogService::record_file(user, ACTION_RESTORED, file.id, None).await;
    Changes::record_file(Some(user.id), ChangeAction::Restored, file.id, dest_folder, None).await?;
    if dest_folder != old_folder {
        ActivityLogService::record_file(
            user,
            ACTION_MOVED,
            file.id,
            Some(json!({ "from_folder_id": old_folder, "to_folder_id": dest_folder })),
        )
        .await;
        Changes::record_file(
            Some(user.id),
            ChangeAction::Moved,
            file.id,
            dest_folder,
            Some(old_folder),
        )
        .await?;
    }
    if dest_name != name {
        ActivityLogService::record_file(
            user,
            ACTION_RENAMED,
            file.id,
            Some(json!({ "old_name": name, "new_name": dest_name })),
        )
        .await;
        Changes::record_file(Some(user.id), ChangeAction::Renamed, file.id, dest_folder, None).await?;
    }
    Ok(())
}

/// Khôi phục folder (+ cả cây con, như `folders::restore` của web); cha đã vào thùng rác thì
/// chuyển cả cây về `Home` với tên không trùng qua `QuotaService::move_folder_tree` — chạy
/// trước khi khôi phục, cùng lý do unique với [restore_file]. Gốc của drive dùng chung không
/// chuyển nhà được (shared_drives trỏ vào nó): khôi phục tại chỗ, hiện lại khi cha sống lại.
async fn restore_folder(access: &Access, folder: Folder) -> laravel::Result<()> {
    let user = &access.user;
    let old_parent = folder.folder_id;
    let name = folder.name.clone();
    let parent_alive = match old_parent {
        Some(id) => Folder::find_alive(id).await?.is_some(),
        None => false,
    };

    let (dest_parent, dest_name) = if parent_alive
        // Gốc của drive dùng chung không chuyển nhà được (shared_drives trỏ vào nó): khôi
        // phục tại chỗ, hiện lại khi cha được khôi phục.
        || SharedDriveService::tree_holds_drive_root(folder.id).await?
    {
        (old_parent, name.clone())
    } else {
        let home = Folder::home().await?.ok_or_else(paths::not_found)?;
        (Some(home.id), free_folder_name(home.id, &name).await?)
    };
    if dest_parent != old_parent || dest_name != name {
        let parent_id = dest_parent.ok_or_else(paths::not_found)?;
        if QuotaService::move_folder_tree(folder.id, parent_id, &dest_name)
            .await?
            .is_some()
        {
            return Err(CompatError::InsufficientStorage.into());
        }
    }
    // Đọc lại sau khi chuyển nhà để `record_folder` mang đúng cha mới.
    let mut folder = Folder::find_with_trashed(folder.id)
        .await?
        .ok_or_else(paths::not_found)?;
    folder.restore().await?;
    folder.restore_children().await?;
    ActivityLogService::record_folder(user, ACTION_RESTORED, folder.id, None).await;
    Changes::record_folder(Some(user.id), ChangeAction::Restored, &folder, None).await?;
    if dest_parent != old_parent {
        if let Some(old_id) = old_parent
            && let Some(old) = Folder::find_with_trashed(old_id).await?
        {
            folder.drop_inherited_roles(&old, user).await?;
        }
        ActivityLogService::record_folder(user, ACTION_MOVED, folder.id, None).await;
        Changes::record_folder(Some(user.id), ChangeAction::Moved, &folder, old_parent).await?;
    }
    if dest_name != name {
        ActivityLogService::record_folder(
            user,
            ACTION_RENAMED,
            folder.id,
            Some(json!({ "old_name": name, "new_name": dest_name })),
        )
        .await;
    }
    Ok(())
}

// ----------------------------------------------------------------- xóa vĩnh viễn

/// `DELETE …/trash/{mục}` (NC-13): xóa vĩnh viễn đúng logic `delete-permanently` của web
/// (dọn object + phiên bản + thumbnail + quota). 204.
async fn purge(access: &Access, item: Trashed) -> laravel::Result<()> {
    let user = &access.user;
    match item {
        Trashed::File(file) => {
            ensure_deletable(access, file.folder_id).await?;
            if file.file_type != "link"
                && let Err(err) = file_disk::ensure_online(&file).await
            {
                return Err(unavailable(err));
            }
            let version_paths = db::transaction(async |_tx| {
                QuotaService::release_file(&file).await?;
                let paths = FileVersionService::detach_all_on(&file).await?;
                ThumbnailService::forget_media(&[file.id]).await?;
                file.force_delete().await?;
                Ok(paths)
            })
            .await?;
            FileVersionService::delete_objects_of(&version_paths).await;
            ThumbnailService::delete(file.id).await;
            if file.file_type != "link" && file.path.is_some() {
                storage_service::delete_object_for_file(&file).await?;
            }
            ActivityLogService::record_file(user, ACTION_DELETED, file.id, Some(json!({ "permanent": true }))).await;
            Changes::record_file(Some(user.id), ChangeAction::Deleted, file.id, file.folder_id, None).await?;
            Ok(())
        }
        Trashed::Folder(folder) => {
            let Some(parent_id) = folder.folder_id else {
                return Err(paths::not_found().into());
            };
            ensure_deletable(access, parent_id).await?;
            if !access.is_admin && SharedDriveService::tree_holds_drive_root(folder.id).await? {
                return Err(CompatError::Forbidden(messages::drive_purge_admin_only()).into());
            }
            let folder_id = folder.id;
            // `purge_folder` cần ownership để chạy trên task riêng: giữ một bản cho nhật ký.
            let record = folder.clone();
            purge_folder(folder).await?;
            ActivityLogService::record_folder(user, ACTION_DELETED, folder_id, Some(json!({ "permanent": true })))
                .await;
            Changes::record_folder(Some(user.id), ChangeAction::Deleted, &record, None).await?;
            Ok(())
        }
    }
}

/// `DELETE …/trash` (NC-13): xóa vĩnh viễn toàn bộ thùng rác mà user nhìn thấy. 204; mục
/// vướng (gốc drive với non-admin, ổ đĩa offline) được bỏ qua và ghi log để không chặn các
/// mục còn lại.
async fn empty_trash(access: &Access) -> laravel::Result<Response> {
    for item in visible_trash(access, Reachable).await? {
        let id = item.id();
        if let Err(err) = purge(access, item).await {
            tracing::warn!(item = id, error = %err, "could not purge one trash item");
        }
    }
    Ok(no_content())
}

/// Quyền xóa vĩnh viễn: `delete` trên cha của mục (cùng luật với liệt kê).
async fn ensure_deletable(access: &Access, parent_id: u64) -> laravel::Result<()> {
    if !access.may(parent_id, |perms| perms.delete) {
        return Err(CompatError::Forbidden(messages::permission_denied()).into());
    }
    Ok(())
}

/// Xóa vĩnh viễn một folder: dọn object cả cây rồi force-delete kèm giải phóng quota, phiên
/// bản và thumbnail trong cùng transaction — như `purge` của `folders::delete_permanently`.
/// Chạy trên task riêng vì mở ổ của từng file trong cây làm future quá lớn cho stack request.
async fn purge_folder(folder: Folder) -> laravel::Result<()> {
    laravel::task::spawn(async move {
        folder.delete_files_in_storage().await?;
        let (version_paths, file_ids) = db::transaction(async |_tx| {
            QuotaService::release_folder_tree(folder.id).await?;
            let mut paths = Vec::new();
            let mut file_ids = Vec::new();
            let mut stack = vec![folder.id];
            while let Some(current) = stack.pop() {
                for file in File::all_in_folder(current).await? {
                    paths.extend(FileVersionService::detach_all_on(&file).await?);
                    file_ids.push(file.id);
                }
                for child in Folder::children_with_trashed(current).await? {
                    stack.push(child.id);
                }
            }
            ThumbnailService::forget_media(&file_ids).await?;
            folder.force_delete().await?;
            Ok((paths, file_ids))
        })
        .await?;
        FileVersionService::delete_objects_of(&version_paths).await;
        ThumbnailService::delete_many(&file_ids).await;
        Ok(())
    })
    .await
    .map_err(|err| laravel::Error::msg(format!("tác vụ trên task riêng bị panic: {err}")))?
}

// ----------------------------------------------------------------- helpers

/// Tên chưa bị chiếm trong `folder_id` cho một FILE — tính cả hàng thùng rác vì unique
/// `(folder_id, name)` của DB: `name`, `name (2)`, `name (3)`…
async fn free_file_name(folder_id: u64, base: &str) -> laravel::Result<String> {
    // Chừa chỗ cho hậu số để không vượt VARCHAR(255) của cột.
    let base: String = base.chars().take(240).collect();
    let mut name = base.clone();
    let mut counter = 1;
    while File::query()
        .filter(File::folder_id.eq(folder_id) & File::name.eq(name.as_str()))
        .count()
        .await?
        > 0
    {
        counter += 1;
        name = format!("{base} ({counter})");
    }
    Ok(name)
}

/// Như [free_file_name] cho FOLDER.
async fn free_folder_name(folder_id: u64, base: &str) -> laravel::Result<String> {
    let base: String = base.chars().take(240).collect();
    let mut name = base.clone();
    let mut counter = 1;
    while Folder::query()
        .filter(Folder::folder_id.eq(folder_id) & Folder::name.eq(name.as_str()))
        .count()
        .await?
        > 0
    {
        counter += 1;
        name = format!("{base} ({counter})");
    }
    Ok(name)
}

fn no_content() -> Response {
    "".with_status(StatusCode::NO_CONTENT)
}

/// Ổ lưu trữ đọc không được khi xóa vĩnh viễn: 503 như `getfile`/`/view` của API hiện có.
fn unavailable(err: StorageError) -> laravel::Error {
    match err {
        StorageError::Other(inner) => inner,
        _ => laravel::Error::new(503, CompatError::ServiceUnavailable),
    }
}
