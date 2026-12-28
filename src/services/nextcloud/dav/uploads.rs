//! Upload chia mảnh kiểu cũ của Nextcloud (NC-7): collection `uploads/{user}/{key}`.
//!
//! Client (`ChunkedFileUploadRemoteOperation` của app Android) làm việc như sau:
//! - `MKCOL uploads/{user}/{key}` với `Destination` = URL file cuối; `key` là md5 của file
//!   nên luôn an toàn; MKCOL không ghi gì vào DB;
//! - `PROPFIND uploads/{user}/{key}` depth 1 để biết mảnh nào đã tới nơi rồi tiếp tục;
//! - `PUT uploads/{user}/{key}/{tên mảnh}` — tên mảnh là **số thập phân không quá 6 chữ số
//!   (`%06d`), đánh số từ 1**; mỗi mảnh tối đa `CHUNKED_UPLOAD_MAX_SIZE` (15 MiB) và client
//!   luôn gửi đủ 15 MiB trừ mảnh cuối; header `OC-Total-Length` = tổng kích thước file;
//! - `MOVE uploads/{user}/{key}/.file` (`Destination`, `Overwrite: T`, `X-OC-Mtime`) để ghép;
//! - `DELETE uploads/{user}/{key}` để hủy giữa chừng.
//!
//! Server lưu mỗi mảnh thành các **phần 5 MiB** liên tiếp của `UploadSessionService`: mảnh
//! `i` (từ 1) bắt đầu ở byte `(i-1)·15 MiB` và chiếm các chỉ số phần `[⌊(i-1)·15 MiB /
//! 5 MiB⌋ …)`. Vì 15 MiB là bội của 5 MiB nên mảnh luôn khớp ranh giới phần; mảnh không đúng
//! kích thước này bị từ chối (400) — đó cũng là duy nhất mà client bản đích gửi.

use laravel::db::{self, col, values};
use laravel::http::{Method, Request, Response, StatusCode};
use laravel::prelude::*;
use laravel::time::Timestamp;

use super::access::Access;
use super::paths::{self, Parent};
use super::xml::{DavResponse, PropName, PropValue, multistatus};
use crate::config::UploadConfig;
use crate::jobs::{ContentIndexJob, ThumbnailJob};
use crate::models::{File, Folder, UploadSession, User};
use crate::services::activity_log::{ACTION_CREATED, ACTION_UPDATED, ActivityLogService};
use crate::services::changes::{ChangeAction, Changes};
use crate::services::nextcloud::INSTANCE_ID;
use crate::services::nextcloud::errors::CompatError;
use crate::services::nextcloud::ocs::CHUNKED_UPLOAD_MAX_SIZE;
use crate::services::storage::StorageError;
use crate::services::upload_sessions::{self, Completed, UploadError, UploadSessionService};

/// `uploads/{user}/{key}`: mỗi method một handler. `key` chưa kiểm tra ở đây — từng handler
/// tự kiểm theo ngữ nghĩa (MKCOL là 400, còn lại là 404 như một collection không tồn tại).
pub async fn handle(
    user: &User,
    key: &str,
    rest: &[String],
    method: &Method,
    request: &Request,
) -> laravel::Result<Response> {
    match method.as_str() {
        "MKCOL" if rest.is_empty() => mkcol(user, key, request).await,
        "PROPFIND" if rest.is_empty() => propfind(user, key, request).await,
        "PUT" if rest.first().map(String::as_str).is_some_and(|name| name != ".file") => {
            put_chunk(user, key, rest[0].as_str(), request).await
        }
        "MOVE" if rest.first().map(String::as_str) == Some(".file") => assemble(user, key, request).await,
        "DELETE" if rest.is_empty() => cancel(user, key).await,
        // Method của collection này nhưng path không dùng được (vd `uploads/{key}/a/b`) → 404;
        // method lạ → 405 như Sabre trả cho collection upload.
        "MKCOL" | "PROPFIND" | "PUT" | "MOVE" | "DELETE" => Err(paths::not_found().into()),
        _ => Err(CompatError::MethodNotAllowed.into()),
    }
}

// ----------------------------------------------------------------- từng method

/// `MKCOL` (NC-7): kiểm `key` an toàn và đích hợp lệ; 201; **chưa ghi DB** — phiên chỉ được
/// tạo ở mảnh PUT đầu tiên. MKCOL lặp lại trên key đang có phiên trả 201 luôn: client gọi
/// lại mỗi lần resume và bỏ qua mã trạng thái.
async fn mkcol(user: &User, key: &str, request: &Request) -> laravel::Result<Response> {
    if !valid_key(key) {
        return Err(CompatError::BadRequest(
            "Khóa upload chỉ gồm [A-Za-z0-9._-] và không dài quá 64 ký tự.".to_string(),
        )
        .into());
    }
    if request.header("destination").is_some() {
        let rest = destination(user, request)?;
        match rest.last() {
            Some(name) if paths::is_valid_name(name) => {}
            Some(_) => return Err(CompatError::BadRequest("Tên đích không hợp lệ.".to_string()).into()),
            None => return Err(CompatError::BadRequest("Destination không trỏ tới một file.".to_string()).into()),
        }
    }
    Ok("".with_status(StatusCode::CREATED))
}

/// `PROPFIND` (NC-7): 207 với thư mục upload trước, rồi các mảnh **đủ** (mọi phần của mảnh
/// đã nhận) kèm `getcontentlength` đúng từng mảnh. Client MKCOL xong là PROPFIND ngay cả khi
/// chưa có mảnh nào, nên chưa có phiên vẫn là 207 rỗng — 404 ở đây sẽ làm mọi lần tải mới
/// của client thất bại (`ChunkedFileUploadRemoteOperation.uploadAndAssemble`).
async fn propfind(user: &User, key: &str, request: &Request) -> laravel::Result<Response> {
    if !valid_key(key) {
        return Err(paths::not_found().into());
    }
    let depth = super::files::Depth::parse(request.header("depth"));
    let base = format!("{}/remote.php/dav/uploads/{}/{}", request.origin(), user.username, key);
    let mut responses = vec![DavResponse {
        href: format!("{base}/"),
        found: vec![(PropName::dav("resourcetype"), PropValue::Collection)],
        missing: Vec::new(),
    }];

    if depth == super::files::Depth::One
        && let Some(session) = active_session(user.id, key).await?
    {
        let received: std::collections::HashSet<i64> = UploadSessionService::received_indexes(session.id)
            .await?
            .into_iter()
            .collect();
        let chunks = upload_sessions::part_count(session.declared_size, CHUNKED_UPLOAD_MAX_SIZE);
        for index in 1..=chunks {
            let parts = chunk_parts(index, session.declared_size, session.part_size)?;
            if !parts.iter().all(|part| received.contains(part)) {
                continue;
            }
            responses.push(DavResponse {
                href: format!("{base}/{index:06}"),
                found: vec![
                    (
                        PropName::dav("getcontentlength"),
                        PropValue::Text(chunk_size(index, session.declared_size).to_string()),
                    ),
                    (
                        PropName::dav("getcontenttype"),
                        PropValue::Text("application/octet-stream".to_string()),
                    ),
                ],
                missing: Vec::new(),
            });
        }
    }
    Ok(super::files::multistatus_response(multistatus(&responses)))
}

/// `PUT` một mảnh (NC-7): mảnh đầu tạo phiên (gắn `dav_key`, dùng `Destination` làm đích
/// cuối), các mảnh sau bám vào phiên hiện có; mỗi mảnh được chia thành các phần 5 MiB liên
/// tiếp của `UploadSessionService` (ghi lại mảnh cũ là thay thế — `put_part` upsert).
async fn put_chunk(user: &User, key: &str, name: &str, request: &Request) -> laravel::Result<Response> {
    // Collection chỉ tồn tại sau một MKCOL hợp lệ nên key lạ coi như không tồn tại.
    if !valid_key(key) {
        return Err(paths::not_found().into());
    }
    let Some(index) = chunk_index(name) else {
        return Err(CompatError::BadRequest("Tên mảnh phải là số thập phân không quá 6 chữ số.".to_string()).into());
    };
    let body = request.content().cloned().unwrap_or_default();
    if body.is_empty() {
        return Err(CompatError::BadRequest("Mảnh tải lên rỗng.".to_string()).into());
    }
    let declared = oc_total_length(request)?;
    let existing = active_session(user.id, key).await?;
    if let Some(declared) = declared
        && let Some(session) = &existing
        && declared != session.declared_size
    {
        return Err(CompatError::BadRequest(format!(
            "OC-Total-Length ({declared}) khác với phiên hiện có ({} byte).",
            session.declared_size
        ))
        .into());
    }
    // Kiểm mảnh TRƯỚC khi tạo phiên: sai kích thước hay chỉ số không được để lại phiên dở.
    let total = existing
        .as_ref()
        .map(|session| session.declared_size)
        .or(declared)
        .ok_or_else(|| CompatError::BadRequest("OC-Total-Length là bắt buộc cho mảnh đầu tiên.".to_string()))?;
    let chunks = upload_sessions::part_count(total, CHUNKED_UPLOAD_MAX_SIZE);
    if index < 1 || index > chunks {
        return Err(CompatError::BadRequest(format!("Mảnh {index} ngoài khoảng 1..{chunks}.")).into());
    }
    let expected = chunk_size(index, total);
    if body.len() as i64 != expected {
        return Err(CompatError::BadRequest(format!(
            "Mảnh {index} phải {expected} byte, nhận được {} byte.",
            body.len()
        ))
        .into());
    }

    let session = match existing {
        Some(session) => session,
        // Mảnh đầu tiên: tạo phiên gắn `dav_key`, đích cuối lấy từ `Destination`.
        None => start_session(user, key, request, total).await?,
    };

    // Ghi từng phần 5 MiB mà mảnh này chiếm; gửi lại mảnh là thay thế (put_part upsert).
    let chunk_start = (index - 1) * CHUNKED_UPLOAD_MAX_SIZE;
    for part in chunk_parts(index, total, session.part_size)? {
        let start = (part * session.part_size - chunk_start) as usize;
        let end = (start + session.part_size as usize).min(expected as usize);
        UploadSessionService::put_part(session.id, user.id, part, body.slice(start..end))
            .await
            .map_err(upload_error)?;
    }
    Ok("".with_status(StatusCode::CREATED))
}

/// `MOVE uploads/{user}/{key}/.file` (NC-7): ghép các mảnh qua `UploadSessionService::complete`
/// (tự tạo file mới hay ghi đè có phiên bản), rồi hậu kỳ đúng như `PUT` của T1.8 — nhật ký,
/// `changes`, `ThumbnailJob`, `ContentIndexJob`, `X-OC-Mtime` → `accepted`. 201 file mới /
/// 204 ghi đè, kèm `ETag`/`OC-FileId`.
async fn assemble(user: &User, key: &str, request: &Request) -> laravel::Result<Response> {
    if !valid_key(key) {
        return Err(paths::not_found().into());
    }
    let access = Access::load(user).await?;
    let session = match active_session(user.id, key).await? {
        Some(session) => session,
        // Client chỉ MOVE sau khi đã gửi mảnh; chưa có phiên là chưa có gì để ghép.
        None => return Err(paths::not_found().into()),
    };
    // `OC-Total-Length` (nếu có) phải bằng tổng các mảnh đã nhận — tổng đó chính là kích
    // thước phiên (mọi mảnh đều được kiểm kích thước khi nhận).
    if let Some(declared) = oc_total_length(request)?
        && declared != session.declared_size
    {
        return Err(CompatError::BadRequest(format!(
            "OC-Total-Length ({declared}) khác tổng các mảnh đã nhận ({} byte).",
            session.declared_size
        ))
        .into());
    }
    // Sai mtime/ctime là 400, kiểm trước khi ghi bất cứ thứ gì (như `write::put`).
    let mtime = oc_time(request, "x-oc-mtime")?;
    let ctime = oc_time(request, "x-oc-ctime")?;

    let (folder, name, existing) = move_destination(request, &access).await?;
    let replaced = existing.is_some();
    if !access.may(folder.id, |perms| perms.create) || (replaced && !access.may(folder.id, |perms| perms.update)) {
        return Err(CompatError::Forbidden("Thiếu quyền tạo trong thư mục này.".to_string()).into());
    }
    if existing.is_some() && !overwrite(request) {
        return Err(CompatError::PreconditionFailed.into());
    }

    // Nguyên luồng ghép chạy trên task riêng: future gộp các phần quá lớn cho stack của
    // request — giống `store_bytes` của `write.rs` và `on_own_task` của `uploads::complete`.
    let session_id = session.id;
    let user_id = user.id;
    let completed = laravel::task::spawn(async move {
        UploadSessionService::complete(session_id, user_id, versions_limit())
            .await
            .map_err(upload_error)
    })
    .await
    .map_err(|err| laravel::Error::msg(format!("tác vụ trên task riêng bị panic: {err}")))??;
    let file = completed.file().clone();
    let replaced = matches!(completed, Completed::Replaced(_));

    apply_times(file.id, mtime, ctime).await?;
    record_write(user, &file, replaced).await?;
    let file = File::find_alive(file.id).await?.ok_or_else(paths::not_found)?;
    Ok(written_response(&file, replaced, mtime.is_some(), ctime.is_some()))
}

/// `DELETE` (NC-7): hủy phiên đang chạy — xóa phần tạm và đánh dấu `expired`. Chưa có phiên
/// đang chạy thì không có gì để hủy: 404.
async fn cancel(user: &User, key: &str) -> laravel::Result<Response> {
    let Some(session) = active_session(user.id, key).await? else {
        return Err(paths::not_found().into());
    };
    UploadSessionService::cancel(session.id, user.id)
        .await
        .map_err(upload_error)?;
    Ok("".with_status(StatusCode::NO_CONTENT))
}

// ----------------------------------------------------------------- phiên theo key

/// Phiên `in_progress` gắn với `key` của user (một key chỉ có một phiên tại một thời điểm).
async fn active_session(user_id: u64, key: &str) -> laravel::Result<Option<UploadSession>> {
    UploadSession::query()
        .filter(
            UploadSession::user_id.eq(user_id)
                & UploadSession::dav_key.eq(key)
                & UploadSession::status.eq(upload_sessions::STATUS_IN_PROGRESS),
        )
        .first()
        .await
}

/// Tạo phiên cho mảnh đầu tiên: đích lấy từ `Destination`, cần quyền `create`; key còn bị
/// một phiên đã xong giữ thì được giải phóng trước (client dùng lại key khi tải lại cùng
/// nội dung — md5 giống nhau).
async fn start_session(user: &User, key: &str, request: &Request, total: i64) -> laravel::Result<UploadSession> {
    let access = Access::load(user).await?;
    let rest = destination(user, request)?;
    let (parent, name) = match rest.split_last() {
        Some((name, parents)) if paths::is_valid_name(name) => match paths::resolve_parent(&access, parents).await {
            Ok(pair) => pair,
            Err(err) if err.status() == 404 => {
                return Err(CompatError::Conflict("Thư mục cha của đích không tồn tại.".to_string()).into());
            }
            Err(err) => return Err(err),
        },
        _ => return Err(CompatError::BadRequest("Destination không trỏ tới một file hợp lệ.".to_string()).into()),
    };
    let folder = match parent {
        Parent::Folder(folder) => folder,
        Parent::Root => paths::home(&access).await?,
    };
    if !access.may(folder.id, |perms| perms.create) {
        return Err(CompatError::Forbidden("Thiếu quyền tạo trong thư mục này.".to_string()).into());
    }
    // `dav_key` là duy nhất theo (user, key): phiên cũ đã xong nhường key cho lần này.
    let stale = UploadSession::query()
        .filter(
            UploadSession::user_id.eq(user.id)
                & UploadSession::dav_key.eq(key)
                & UploadSession::status.ne(upload_sessions::STATUS_IN_PROGRESS),
        )
        .get()
        .await?;
    let now = now_ts();
    for old in stale {
        db::table("upload_sessions")
            .filter(col("id").eq(old.id))
            .update(values! { dav_key: Option::<String>::None, updated_at: now })
            .await?;
    }
    let started = UploadSessionService::init(user.id, folder.id, name.as_str(), total, Some(key))
        .await
        .map_err(|error| duplicate_key(error, key))?;
    UploadSession::find(started.session_id)
        .await?
        .ok_or_else(|| laravel::Error::msg("phiên vừa tạo không tìm thấy được"))
}

/// Lỗi DB do unique `(user, dav_key)` (hai mảnh đầu đến cùng lúc) thành 409 rõ ràng.
fn duplicate_key(error: UploadError, key: &str) -> CompatError {
    match error {
        UploadError::Db(err) if err.to_string().contains("upload_sessions_user_dav_key_unique") => {
            CompatError::Conflict(format!("Một phiên khác đang dùng khóa {key}."))
        }
        other => upload_error(other),
    }
}

// ----------------------------------------------------------------- mảnh ↔ phần

/// Kích thước mảnh `index` (từ 1): 15 MiB, trừ mảnh cuối là phần còn lại của file.
fn chunk_size(index: i64, total: i64) -> i64 {
    (total - (index - 1) * CHUNKED_UPLOAD_MAX_SIZE).min(CHUNKED_UPLOAD_MAX_SIZE)
}

/// Chỉ số phần 5 MiB mà mảnh `index` chiếm. 15 MiB là bội của 5 MiB nên mảnh luôn bắt đầu
/// đúng ranh giới phần; lệch cấu hình này là lỗi lập trình, không phải lỗi client.
fn chunk_parts(index: i64, total: i64, part_size: i64) -> laravel::Result<Vec<i64>> {
    if CHUNKED_UPLOAD_MAX_SIZE % part_size != 0 {
        return Err(laravel::Error::msg(
            "CHUNKED_UPLOAD_MAX_SIZE phải là bội của kích thước phần của phiên upload",
        ));
    }
    let first = (index - 1) * CHUNKED_UPLOAD_MAX_SIZE / part_size;
    let count = upload_sessions::part_count(chunk_size(index, total), part_size);
    Ok((first..first + count).collect())
}

/// Tên mảnh client gửi: số thập phân không quá 6 chữ số (`%06d`), đánh số từ 1.
fn chunk_index(name: &str) -> Option<i64> {
    if name.is_empty() || name.len() > 6 || !name.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    name.parse::<i64>().ok().filter(|index| *index >= 1)
}

// ----------------------------------------------------------------- đích từ header

/// Các đoạn path sau `files/{owner}` của header `Destination` (URL tuyệt đối hoặc path
/// tuyệt đối, tự giải percent-encoding). Đích phải nằm dưới files của tài khoản đang gọi.
fn destination(user: &User, request: &Request) -> laravel::Result<Vec<String>> {
    let value = request
        .header("destination")
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| CompatError::BadRequest("Thiếu header Destination.".to_string()))?;
    let path = if let Some(rest) = value.strip_prefix('/') {
        rest.to_string()
    } else {
        url::Url::parse(value)
            .map_err(|_| CompatError::BadRequest("Header Destination không hợp lệ.".to_string()))?
            .path()
            .trim_start_matches('/')
            .to_string()
    };
    let segments: Vec<String> = path
        .split('/')
        .filter(|part| !part.is_empty())
        .map(paths::percent_decode)
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| CompatError::BadRequest("Header Destination mã hóa sai.".to_string()))?;
    if segments.len() < 4 || segments[..3] != ["remote.php", "dav", "files"] || segments[3] != user.username {
        return Err(CompatError::Forbidden("Đích phải nằm dưới files của tài khoản đang gọi.".to_string()).into());
    }
    Ok(segments[4..].to_vec())
}

/// Đích cuối của MOVE `.file`: thư mục cha, tên mới và file đang sống chiếm tên (nếu có).
/// Đi đúng quy tắc của `write::put`/`ops::destination`: cha thiếu → 409, cha ẩn → 404,
/// thư mục chiếm tên → 409, `link` giữ tên → 409, tên nằm trong thùng rác → 409.
async fn move_destination(request: &Request, access: &Access) -> laravel::Result<(Folder, String, Option<File>)> {
    let rest = destination(&access.user, request)?;
    let (parent, name) = match paths::resolve_parent(access, &rest).await {
        Ok(pair) => pair,
        Err(err) if err.status() == 404 => {
            return Err(CompatError::Conflict("Thư mục cha của đích không tồn tại.".to_string()).into());
        }
        Err(err) => return Err(err),
    };
    let folder = match parent {
        Parent::Folder(folder) => folder,
        Parent::Root => paths::home(access).await?,
    };
    if paths::child_folder(&folder, &name).await?.is_some() {
        return Err(CompatError::Conflict("Đích đã có thư mục cùng tên.".to_string()).into());
    }
    let existing = paths::child_file(&folder, &name).await?;
    if existing.is_none() {
        let holder = File::query()
            .filter(
                File::folder_id.eq(folder.id)
                    & File::name.eq(name.as_str())
                    & File::deleted_at.is_null()
                    & File::file_type.eq("link"),
            )
            .count()
            .await?;
        if holder > 0 {
            return Err(CompatError::Conflict("Tên này đang được giữ bởi một liên kết.".to_string()).into());
        }
        if trashed_file(folder.id, &name).await?.is_some() {
            return Err(CompatError::Conflict(
                "Tên này đã có trong thùng rác. Hãy khôi phục hoặc xóa vĩnh viễn mục cũ rồi thử lại.".to_string(),
            )
            .into());
        }
    }
    Ok((folder, name, existing))
}

fn overwrite(request: &Request) -> bool {
    !matches!(request.header("overwrite").map(str::trim), Some("F" | "f"))
}

// ----------------------------------------------------------------- header và hậu kỳ

/// Giây Unix của `X-OC-Mtime`/`X-OC-CTime`: sai dạng hay quá nhỏ là 400 (như `write::oc_time`).
fn oc_time(request: &Request, name: &str) -> laravel::Result<Option<Timestamp>> {
    let Some(raw) = request.header(name) else {
        return Ok(None);
    };
    let Ok(seconds) = raw.trim().parse::<i64>() else {
        return Err(CompatError::BadRequest(format!("{name} phải là số giây Unix, nhận được {raw:?}.")).into());
    };
    if seconds <= 24 * 60 * 60 {
        return Err(CompatError::BadRequest(format!(
            "{name} phải là số giây Unix lớn hơn một ngày, nhận được {seconds}."
        ))
        .into());
    }
    Timestamp::from_second(seconds)
        .map(Some)
        .map_err(|_| CompatError::BadRequest(format!("{name} nằm ngoài phạm vi thời gian hợp lệ.")).into())
}

/// `OC-Total-Length` (nếu có) phải là số byte không âm.
fn oc_total_length(request: &Request) -> laravel::Result<Option<i64>> {
    match request.header("oc-total-length").map(str::trim) {
        None => Ok(None),
        Some(raw) => match raw.parse::<i64>().ok().filter(|size| *size >= 0) {
            Some(size) => Ok(Some(size)),
            None => Err(CompatError::BadRequest(format!("OC-Total-Length ({raw}) không phải số byte hợp lệ.")).into()),
        },
    }
}

/// Hậu kỳ sau khi ghép xong: nhật ký, `changes` (tạo mới hay cập nhật kèm tăng `version`),
/// thumbnail cho ảnh và chỉ mục nội dung — đúng như `record_write` của `write.rs`.
async fn record_write(user: &User, file: &File, replaced: bool) -> laravel::Result<()> {
    let action = if replaced { ACTION_UPDATED } else { ACTION_CREATED };
    ActivityLogService::record_file(user, action, file.id, None).await;
    let change = if replaced {
        let _ = Changes::claim_file(file.id, None).await?;
        ChangeAction::Updated
    } else {
        ChangeAction::Created
    };
    Changes::record_file(Some(user.id), change, file.id, file.folder_id, None).await?;
    if file.file_type == "image" {
        ThumbnailJob::queue_for(file.id).await;
    }
    ContentIndexJob::queue_for(file.id).await;
    Ok(())
}

/// Đặt `updated_at`/`created_at` theo `X-OC-Mtime`/`X-OC-CTime` client gửi (như `write.rs`).
async fn apply_times(file_id: u64, mtime: Option<Timestamp>, ctime: Option<Timestamp>) -> laravel::Result<()> {
    if let Some(at) = mtime {
        db::table("files")
            .filter(col("id").eq(file_id))
            .update(values! { updated_at: at })
            .await?;
    }
    if let Some(at) = ctime {
        db::table("files")
            .filter(col("id").eq(file_id))
            .update(values! { created_at: at })
            .await?;
    }
    Ok(())
}

/// Phản hồi 201/204 kèm `ETag`, `OC-ETag`, `OC-FileId` và các mốc client gửi đã được nhận.
fn written_response(file: &File, replaced: bool, mtime: bool, ctime: bool) -> Response {
    let etag = format!("\"{}v{}\"", file.id, file.version);
    let mut response = if replaced {
        "".with_status(StatusCode::NO_CONTENT)
    } else {
        "".with_status(StatusCode::CREATED)
    }
    .with_header("etag", etag.clone())
    .with_header("oc-etag", etag)
    .with_header("oc-fileid", dav_file_id(file.id));
    if mtime {
        response = response.with_header("x-oc-mtime", "accepted");
    }
    if ctime {
        response = response.with_header("x-oc-ctime", "accepted");
    }
    response
}

/// `OC-FileId` của server Nextcloud: id đệm 8 chữ số kèm mã instance (như `write.rs`).
fn dav_file_id(id: u64) -> String {
    format!("{id:08}{INSTANCE_ID}")
}

/// Giới hạn phiên bản mỗi file (`FILE_VERSIONS_LIMIT`), như `write.rs` đọc.
fn versions_limit() -> usize {
    laravel::config().section::<UploadConfig>().max_file_versions
}

fn now_ts() -> Timestamp {
    laravel::now().into()
}

// ----------------------------------------------------------------- tra cứu và ánh xạ lỗi

/// Khóa của client (`uploads/{user}/{key}`): tối đa 64 ký tự `[A-Za-z0-9._-]` — client gửi
/// md5 của file nên luôn thỏa; khóa lạ bị chặn khỏi mọi thao tác.
fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 64
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

/// File đã xóa mềm cùng tên trong folder (unique `(folder_id, name)` tính cả hàng đã xóa).
async fn trashed_file(folder_id: u64, name: &str) -> laravel::Result<Option<File>> {
    File::query()
        .filter(File::deleted_at.is_not_null() & File::folder_id.eq(folder_id) & File::name.eq(name))
        .first()
        .await
}

/// `UploadError` → lỗi DAV, cùng mã HTTP với đường API (`write.rs` dùng cùng bảng ánh xạ).
fn upload_error(error: UploadError) -> laravel::Error {
    match error {
        UploadError::NotFound | UploadError::FolderNotFound => paths::not_found().into(),
        UploadError::Invalid(message) => CompatError::BadRequest(message).into(),
        UploadError::NotActive(message) => CompatError::Conflict(message).into(),
        UploadError::QuotaExceeded(_) => CompatError::InsufficientStorage.into(),
        UploadError::MissingParts(_) | UploadError::SizeMismatch { .. } => {
            CompatError::BadRequest("Các phần tải lên không đủ hoặc lệch kích thước.".to_string()).into()
        }
        UploadError::ReplaceTooLarge => {
            CompatError::TooLarge("Tập tin quá lớn để ghi đè tập tin đã có.".to_string()).into()
        }
        UploadError::Version(error) => version_error(error),
        UploadError::Storage(error) => storage_error(error),
        UploadError::Db(error) => error,
    }
}

/// `VersionError` → lỗi DAV (như `write.rs`).
fn version_error(error: crate::services::file_versions::VersionError) -> laravel::Error {
    use crate::services::file_versions::VersionError;
    match error {
        VersionError::NotFound => paths::not_found().into(),
        VersionError::NoContent => {
            CompatError::BadRequest("Tập tin này không có nội dung để lưu phiên bản.".to_string()).into()
        }
        VersionError::QuotaExceeded(_) => CompatError::InsufficientStorage.into(),
        VersionError::HashMismatch => {
            CompatError::Conflict("Nội dung phiên bản không còn khớp với mã băm đã lưu.".to_string()).into()
        }
        VersionError::Storage(error) => storage_error(error),
        VersionError::Db(error) => error,
    }
}

/// Lỗi disk của các thao tác DAV: 507 khi hết chỗ, 503 khi disk không ghi được (như `ops.rs`).
fn storage_error(error: StorageError) -> laravel::Error {
    match error {
        StorageError::Other(inner) => inner,
        _ => laravel::Error::new(503, CompatError::ServiceUnavailable),
    }
}
