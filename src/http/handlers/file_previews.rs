use laravel::auth::Authenticated;
use laravel::prelude::*;

use crate::http::handlers::files::content_access_denied;
use crate::http::{respond, validate};
use crate::models::{File, User};
use crate::services::office_preview::{self, MAX_PREVIEW_BYTES, PreviewError};
use crate::services::{messages, storage as storage_service};

const NOT_OFFICE: &str =
    "Chỉ xem trước được tập tin Word, Excel, PowerPoint (docx, xlsx, pptx), văn bản, CSV và Markdown.";
const TOO_LARGE: &str = "Tập tin quá lớn để xem trước. Vui lòng tải xuống để xem.";
const UNREADABLE: &str = "Không đọc được nội dung tập tin. Tập tin có thể bị hỏng hoặc được đặt mật khẩu.";
const STORAGE_FAILED: &str = "Không đọc được tập tin trên ổ lưu trữ.";

/// POST /api/v1/file/office-preview — noi dung xem truoc cua file docx/xlsx/pptx, txt/csv/md
/// (`services::office_preview`), doc ngay tren server, khong gui file ra ngoai.
/// Quyen nhu `getfile`. Tra `{success:true, data:{kind, ...}}`; file qua lon 413,
/// file hong/co mat khau 422, sai loai 400.
pub async fn show(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(id) = validate::as_u64(&body, "id") else {
        return Ok(respond::bad_request(messages::required("ID")));
    };
    let found = File::find_alive(id)
        .await?
        .filter(|file| file.file_type != "link" && file.path.is_some());
    let Some(file) = found else {
        return Ok(respond::not_found("Không tìm thấy tập tin"));
    };
    if let Some(err) = content_access_denied(&user, &file).await? {
        return Ok(err);
    }
    preview_response(&file).await
}

/// Ban xem truoc cua `file` (da kiem quyen o noi goi): dung chung cho nguoi dang nhap va link chia se.
pub async fn preview_response(file: &File) -> respond::ApiResult {
    let Some(kind) = office_preview::preview_kind(file) else {
        return Ok(respond::bad_request(NOT_OFFICE));
    };
    if file.file_type == "link" || file.path.is_none() {
        return Ok(respond::bad_request(NOT_OFFICE));
    }
    if file.size > MAX_PREVIEW_BYTES {
        return Ok(respond::fail(413, TOO_LARGE));
    }
    let bytes = match storage_service::read_object_for_file(file).await {
        Ok(bytes) => bytes,
        Err(err) => {
            tracing::warn!(file_id = file.id, error = %err, "cannot read file for office preview");
            return Ok(respond::fail(503, STORAGE_FAILED));
        }
    };
    let preview = tokio::task::spawn_blocking(move || office_preview::build_preview(kind, &bytes))
        .await
        .map_err(|err| laravel::Error::msg(format!("office preview task failed: {err}")))?;
    match preview {
        Ok(preview) => Ok(respond::ok(serde_json::to_value(preview)?)),
        Err(PreviewError::TooLarge) => Ok(respond::fail(413, TOO_LARGE)),
        Err(err @ PreviewError::Corrupt(_)) => {
            tracing::info!(file_id = file.id, error = %err, "office preview unavailable");
            Ok(respond::fail(422, UNREADABLE))
        }
    }
}
