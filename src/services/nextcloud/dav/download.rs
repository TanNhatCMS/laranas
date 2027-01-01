//! Tải xuống qua `GET`/`HEAD /remote.php/dav/files/{user}/{path}` (docs/spec-nextcloud-compat.md
//! NC-5): `GET` trả nội dung file dưới dạng stream kèm đủ header Nextcloud; `HEAD` trả đúng
//! các header đó với thân rỗng — app Android dùng `HEAD` để kiểm tra sự tồn tại của file lẫn
//! thư mục trước khi upload (`ExistenceCheckRemoteOperation`), nên thư mục/gốc cũng phải trả
//! lời `HEAD` bằng 200.

use laravel::http::{Method, Request, Response, Streamed};
use laravel::prelude::*;
use laravel::stream::TryStreamExt;

use super::access::Access;
use super::paths::{self, Target};
use super::props::{self, Item};
use super::xml::{DavResponse, PropName, PropValue};
use crate::models::{File, Folder};
use crate::services::activity_log::{ACTION_DOWNLOADED, ActivityLogService};
use crate::services::file_disk;
use crate::services::messages;
use crate::services::nextcloud::errors::CompatError;
use crate::services::storage::StorageError;

/// Điểm vào của `GET`/`HEAD` trên collection `files/{user}/{path}`. `access`/`target` là kết
/// quả của `Access::load` + `paths::resolve`: mục không tồn tại hoặc không nhìn thấy đã bị
/// `resolve` trả 404 trước khi tới đây.
pub async fn respond(request: &Request, access: &Access, target: Target) -> laravel::Result<Response> {
    let head = *request.method() == Method::HEAD;
    match target {
        Target::File(file) => file_response(access, file, head).await,
        // `GET` không tải được thư mục và gốc: WebDAV không định nghĩa nội dung cho
        // collection. 405 (method sai cho mục có thật) chứ không 404, để client phân biệt
        // được với mục không tồn tại.
        Target::Folder(_) | Target::Root if !head => Err(CompatError::MethodNotAllowed.into()),
        Target::Folder(folder) => collection_head(access, &Item::Folder(folder)).await,
        Target::Root => root_head(access).await,
    }
}

/// Nội dung file: đủ header NC-5, `GET` kèm stream, `HEAD` thân rỗng.
async fn file_response(access: &Access, file: File, head: bool) -> laravel::Result<Response> {
    // Link là lối tắt của web (`path` là URL, không có object): PROPFIND cũng không hiện
    // nên ở đây coi như không tồn tại.
    if file.file_type == "link" {
        return Err(paths::not_found().into());
    }
    let Some(path) = file.path.clone() else {
        return Err(paths::not_found().into());
    };
    // Quyền đọc của API hiện có (`content_access_denied`): mục nhìn thấy được mà thiếu
    // quyền `read` là 403; mục không nhìn thấy đã bị `resolve` trả 404 trước đó.
    if !access.may_file(&file, |perms| perms.read) {
        return Err(CompatError::Forbidden(messages::permission_denied()).into());
    }

    let disk = file_disk::disk_for(file.disk_id)
        .await
        .map_err(StorageError::into_laravel)?;
    match disk.exists(&path).await {
        Ok(true) => {}
        Ok(false) => return Err(paths::not_found().into()),
        Err(error) => return Err(unreachable(&path, error)),
    }

    let name = file.name.clone().unwrap_or_default();
    // Etag theo đúng format `d:getetag` mà PROPFIND trả (`props.rs`): `"{id}v{version}"`.
    let etag = format!("\"{}v{}\"", file.id, file.version);
    let mut headers = vec![
        ("etag", etag.clone()),
        ("oc-etag", etag),
        ("oc-fileid", file.id.to_string()),
        ("last-modified", props::http_date(Some(file.updated_at))),
        ("content-type", props::mime_type(&name)),
        ("content-disposition", attachment(&name)),
    ];

    if head {
        match disk.size(&path).await {
            Ok(size) => headers.push(("content-length", size.to_string())),
            Err(error) => return Err(unreachable(&path, error)),
        }
        return Ok(Response::new(()).with_headers(headers));
    }

    let mut opened = match disk.read_stream(&path).await {
        Ok(opened) => opened,
        Err(error) => return Err(unreachable(&path, error)),
    };
    headers.push(("content-length", opened.metadata.size.to_string()));
    ActivityLogService::record_file(&access.user, ACTION_DOWNLOADED, file.id, None).await;

    Ok(Streamed::channel(async move |sender| {
        while let Some(chunk) = opened.stream.try_next().await? {
            sender.send(chunk).await?;
        }
        Ok(())
    })
    .with_headers(headers)
    .into_response())
}

/// `HEAD` cho thư mục: client Android kiểm tra thư mục tồn tại bằng HEAD trước khi upload
/// (`ExistenceCheckRemoteOperation`: chỉ 200 là "có", 405 làm upload báo lỗi), nên phải trả
/// 200. Etag và mốc sửa lấy qua đúng bộ dựng property của PROPFIND để header luôn trùng với
/// `d:getetag`/`d:getlastmodified` mà client nhận được cho cùng mục.
async fn collection_head(access: &Access, item: &Item) -> laravel::Result<Response> {
    let mut values = DavResponse::default();
    let requested = Some(vec![PropName::dav("getetag"), PropName::dav("getlastmodified")]);
    // `Listing` giữ bản quyền của riêng nó, nên nạp lại của request này cho nhánh ít dùng.
    let listing = props::Listing::load(Access::load(&access.user).await?, [item]).await?;
    listing.fill(&mut values, item, &requested);

    let text = |name: &str| {
        values
            .found
            .iter()
            .find(|(prop, _)| prop.name == name)
            .map(|(_, value)| match value {
                PropValue::Text(text) => text.clone(),
                _ => String::new(),
            })
    };
    let etag = text("getetag").unwrap_or_default();
    let mut headers = vec![("etag", etag.clone()), ("oc-etag", etag)];
    // Gốc rỗng của member chưa có mục nào nên chưa có mốc: bỏ header thay vì gửi rỗng.
    if let Some(date) = text("getlastmodified").filter(|date| !date.is_empty()) {
        headers.push(("last-modified", date));
    }
    if let Some(id) = item_id(item) {
        headers.push(("oc-fileid", id.to_string()));
    }
    Ok(Response::new(()).with_headers(headers))
}

/// Gốc DAV: của admin là `Home` (kèm id), của member là tập các mục ở gốc — cùng hình dạng
/// `Item::Root` mà PROPFIND dựng, nên etag của hai đường dẫn là một.
async fn root_head(access: &Access) -> laravel::Result<Response> {
    let entries = access.root_entries().await?;
    let home_id = if access.is_admin {
        Folder::home().await?.map(|home| home.id)
    } else {
        None
    };
    let files = access.root_files().await?;
    collection_head(
        access,
        &Item::Root {
            home_id,
            entries,
            files,
        },
    )
    .await
}

fn item_id(item: &Item) -> Option<u64> {
    match item {
        Item::File(file) => Some(file.id),
        Item::Folder(folder) => Some(folder.id),
        Item::Root { home_id, .. } => *home_id,
    }
}

/// `Content-Disposition: attachment` với tên file: bản ASCII thay ký tự lạ, kèm `filename*`
/// UTF-8 (RFC 5987) khi tên gốc không thuần ASCII — như `view_file_by_id` của API hiện có.
fn attachment(name: &str) -> String {
    let ascii: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._-".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut value = format!("attachment; filename=\"{ascii}\"");
    if ascii != name {
        value.push_str("; filename*=UTF-8''");
        value.push_str(&name.bytes().map(|byte| format!("%{byte:02X}")).collect::<String>());
    }
    value
}

/// Ổ lưu trữ đọc không được: 503 như `getfile`/`/view` của API hiện có — client Nextcloud
/// hiểu 503 là "thử lại sau" và chỉ đọc mã, nên thân không cần là `d:error`.
#[derive(Debug, thiserror::Error)]
#[error("Ổ lưu trữ đang ngoại tuyến.")]
struct StorageOffline;

fn unreachable(path: &str, error: laravel::Error) -> laravel::Error {
    tracing::warn!(path, error = %error, "storage backend unreachable");
    laravel::Error::new(503, StorageOffline)
}
