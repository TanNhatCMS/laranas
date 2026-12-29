//! Phiên bản qua WebDAV: `/remote.php/dav/versions/{fileId}` (docs/spec-nextcloud-compat.md
//! NC-14). Mục gốc của PROPFIND là file hiện tại; các con là các phiên bản, tên là số phiên
//! bản. Đọc được khi user đọc được file; tải nội dung phiên bản qua `FileVersionService`;
//! `MOVE` một phiên bản khôi phục nó thành nội dung hiện tại như `restore_version` của web.

use laravel::http::{Method, Request, Response, StatusCode};
use laravel::prelude::*;

use super::access::Access;
use super::files::{Depth, multistatus_response};
use super::paths;
use super::props::{self, Item, Listing};
use super::xml::{DavResponse, NS_OC, PropName, PropValue, Requested, multistatus};
use crate::config::UploadConfig;
use crate::models::{File, Folder, User};
use crate::services::activity_log::{ACTION_DOWNLOADED, ActivityLogService};
use crate::services::changes::{ChangeAction, Changes};
use crate::services::file_versions::{FileVersion, FileVersionService, VersionError};
use crate::services::messages;
use crate::services::nextcloud::errors::CompatError;
use crate::services::storage::StorageError;

/// Điểm vào của collection `versions`. `file_id_segment` là đoạn đầu sau `versions/` — theo
/// NC-14 đó là `{fileId}` (không phải `{user}` như trashbin); `rest` là các đoạn sau nó
/// (rỗng cho PROPFIND gốc, `[số phiên bản]` cho `GET`/`MOVE`). Method không hỗ trợ ở địa chỉ
/// hợp lệ là 405; địa chỉ lạ là 404.
pub async fn handle(
    user: &User,
    file_id_segment: &str,
    rest: &[String],
    method: &Method,
    request: &Request,
) -> laravel::Result<Response> {
    let access = Access::load(user).await?;
    // Id lớn hơn i64::MAX không thể là hàng `files` (BIGINT): chặn 404 thay vì lỗi binding DB.
    let Ok(file_id) = file_id_segment.parse::<u64>() else {
        return Err(paths::not_found().into());
    };
    if file_id > i64::MAX as u64 {
        return Err(paths::not_found().into());
    }
    let Some(file) = File::find_alive(file_id).await? else {
        return Err(paths::not_found().into());
    };
    // Đọc được phiên bản ⇔ đọc được file ⇔ đi vào được thư mục chứa nó (§6: role + read).
    let Some(parent) = Folder::find_alive(file.folder_id).await? else {
        return Err(paths::not_found().into());
    };
    if !access.can_enter(&parent) {
        return Err(paths::not_found().into());
    }

    let segments: Vec<&str> = rest.iter().map(String::as_str).collect();
    match (method.as_str(), segments.as_slice()) {
        ("PROPFIND", []) => propfind(access, &file, request).await,
        ("PROPFIND", [number]) => {
            let number = version_number(number)?;
            let Some(version) = FileVersionService::find(file.id, number).await? else {
                return Err(paths::not_found().into());
            };
            let origin = request.origin();
            let mut response = DavResponse {
                href: format!("{origin}/remote.php/dav/versions/{}/{}", file.id, number),
                ..Default::default()
            };
            let requested = super::xml::parse_propfind(request.content().map_or(&[], |bytes| bytes.as_ref()))?;
            fill_from_available(&mut response, &version_props(&file, &version), &requested);
            Ok(multistatus_response(multistatus(&[response])))
        }
        ("GET" | "HEAD", [number]) => {
            let number = version_number(number)?;
            let Some(version) = FileVersionService::find(file.id, number).await? else {
                return Err(paths::not_found().into());
            };
            content(&access, &file, &version, *method == Method::HEAD).await
        }
        ("MOVE", [number]) => {
            let number = version_number(number)?;
            restore(&access, &file, number).await
        }
        (_, []) | (_, [_]) => Err(CompatError::MethodNotAllowed.into()),
        _ => Err(paths::not_found().into()),
    }
}

/// Số phiên bản trong URL: không phải số nguyên không âm thì mục không tồn tại.
fn version_number(raw: &str) -> laravel::Result<i64> {
    raw.parse::<i64>()
        .ok()
        .filter(|number| *number >= 0)
        .ok_or_else(|| CompatError::NotFound("Không tìm thấy mục.".to_string()).into())
}

// ----------------------------------------------------------------- PROPFIND

/// `PROPFIND` (NC-14): 207 multistatus — mục gốc là file hiện tại, depth 1 kèm các phiên bản
/// (mới nhất trước, tên là số phiên bản).
async fn propfind(access: Access, file: &File, request: &Request) -> laravel::Result<Response> {
    let requested = super::xml::parse_propfind(request.content().map_or(&[], |bytes| bytes.as_ref()))?;
    let depth_one = Depth::parse(request.header("depth")) == Depth::One;
    let origin = request.origin();
    let base = format!("{origin}/remote.php/dav/versions/{}", file.id);

    // Mục gốc dùng đúng bộ dựng property của PROPFIND thường để etag/size khớp nhau.
    let mut root = DavResponse {
        href: base.clone(),
        ..Default::default()
    };
    let item = Item::File(file.clone());
    let listing = Listing::load(access, [&item]).await?;
    listing.fill(&mut root, &item, &requested);
    let mut responses = vec![root];

    if depth_one {
        for version in FileVersionService::list(file.id).await? {
            let mut response = DavResponse {
                href: format!("{base}/{}", version.version_number),
                ..Default::default()
            };
            fill_from_available(&mut response, &version_props(file, &version), &requested);
            responses.push(response);
        }
    }
    Ok(multistatus_response(multistatus(&responses)))
}

/// Bộ property có sẵn của một phiên bản: bản chụp bất biến của nội dung tại mốc đó.
fn version_props(file: &File, version: &FileVersion) -> Vec<(PropName, PropValue)> {
    use PropValue::{Empty, Text};
    let name = file.name.clone().unwrap_or_default();
    vec![
        (PropName::dav("displayname"), Text(version.version_number.to_string())),
        (PropName::dav("resourcetype"), Empty),
        (PropName::dav("getcontentlength"), Text(version.size.to_string())),
        (PropName::dav("getcontenttype"), Text(props::mime_type(&name))),
        (
            PropName::dav("getlastmodified"),
            Text(props::http_date(Some(version.created_at))),
        ),
        (
            PropName::dav("getetag"),
            Text(format!("\"{}v{}\"", file.id, version.version_number)),
        ),
        (
            PropName {
                ns: NS_OC.to_string(),
                name: "fileid".to_string(),
            },
            Text(file.id.to_string()),
        ),
        (
            PropName {
                ns: NS_OC.to_string(),
                name: "permissions".to_string(),
            },
            Text("G".to_string()),
        ),
        (
            PropName {
                ns: NS_OC.to_string(),
                name: "size".to_string(),
            },
            Text(version.size.to_string()),
        ),
    ]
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

// ----------------------------------------------------------------- tải xuống

/// `GET`/`HEAD …/versions/{fileId}/{số}`: nội dung phiên bản (đọc qua
/// `FileVersionService::content`, gồm cả phiên bản đã vào chunk store) kèm header như tải
/// file thường; `HEAD` chỉ trả header với `content-length` từ `file_versions.size`.
async fn content(access: &Access, file: &File, version: &FileVersion, head: bool) -> laravel::Result<Response> {
    if !access.may(file.folder_id, |perms| perms.read) {
        return Err(CompatError::Forbidden(messages::permission_denied()).into());
    }
    let name = file.name.clone().unwrap_or_default();
    let etag = format!("\"{}v{}\"", file.id, version.version_number);
    let mut headers = vec![
        ("etag", etag.clone()),
        ("oc-etag", etag),
        ("oc-fileid", file.id.to_string()),
        ("last-modified", props::http_date(Some(version.created_at))),
        ("content-type", props::mime_type(&name)),
        ("content-disposition", attachment(&name)),
        ("content-length", version.size.to_string()),
    ];
    if head {
        return Ok(Response::new(()).with_headers(headers));
    }
    let bytes = FileVersionService::content(file.disk_id, version)
        .await
        .map_err(version_error)?;
    headers.push(("content-length", bytes.len().to_string()));
    ActivityLogService::record_file(&access.user, ACTION_DOWNLOADED, file.id, None).await;
    Ok(bytes.into_response().with_headers(headers))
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

// ----------------------------------------------------------------- khôi phục

/// `MOVE …/versions/{fileId}/{số}` → `…/restore/{fileId}` (NC-14): nội dung của phiên bản trở
/// thành nội dung hiện tại qua `FileVersionService::restore`, bản hiện tại thành phiên bản
/// mới — như `restore_version` của web (cần `update`). 201.
async fn restore(access: &Access, file: &File, number: i64) -> laravel::Result<Response> {
    let user = &access.user;
    if !access.may(file.folder_id, |perms| perms.update) {
        return Err(CompatError::Forbidden(messages::permission_denied()).into());
    }
    let _ = Changes::claim_file(file.id, None)
        .await?
        .map_err(|_| paths::not_found())?;
    let limit = laravel::config().section::<UploadConfig>().max_file_versions;
    let restored = FileVersionService::restore(file, number, user.id, limit)
        .await
        .map_err(version_error)?;
    Changes::record_file(
        Some(user.id),
        ChangeAction::Updated,
        restored.id,
        restored.folder_id,
        None,
    )
    .await?;
    let etag = format!("\"{}v{}\"", restored.id, restored.version);
    Ok(""
        .with_status(StatusCode::CREATED)
        .with_header("etag", etag.clone())
        .with_header("oc-etag", etag)
        .with_header("oc-fileid", restored.id.to_string()))
}

/// `VersionError` → lỗi DAV, cùng mã HTTP với đường API (`files::version_error_response`).
fn version_error(err: VersionError) -> laravel::Error {
    match err {
        VersionError::NotFound | VersionError::NoContent => paths::not_found().into(),
        VersionError::QuotaExceeded(_) => CompatError::InsufficientStorage.into(),
        VersionError::Storage(err) => match err {
            StorageError::Other(inner) => inner,
            _ => laravel::Error::new(503, CompatError::ServiceUnavailable),
        },
        VersionError::HashMismatch => laravel::Error::msg("bản ghi phiên bản không còn khớp nội dung"),
        VersionError::Db(err) => err,
    }
}
