use laravel::prelude::*;
use serde_json::{Value, json};

use crate::services::messages;
use crate::services::quota::MoveRefused;

/// Envelope JSON goc: `{success, message?, data?}`. Loi validation -> 400,
/// khong tim thay -> 404, khong quyen -> 403, chua dang nhap -> 401.
/// 401 o tang guard cung la envelope `{success:false, message:...}`
/// (renderer `AuthFailure` o `src/app.rs`, vong 401-envelope), khong
/// con la body mac dinh `{"message": "Unauthenticated."}` cua framework
/// tren `/api/v1/*`; 401 do handler tu tra thi qua `fail` o day nhu cu.
///
/// Tat ca helper tra `Response` (khong phai `Json`) de `.with_status()`
/// dung duoc: `Json::with_status` tra `Response`, khong tra lai `Json`.
pub type ApiResult = laravel::Result<Response>;

pub fn ok(data: Value) -> Response {
    Json(json!({ "success": true, "data": data })).into_response()
}

pub fn ok_msg(message: impl Into<String>, data: Value) -> Response {
    Json(json!({ "success": true, "message": message.into(), "data": data })).into_response()
}

pub fn message_only(message: impl Into<String>) -> Response {
    Json(json!({ "message": message.into() })).into_response()
}

pub fn message_with_data(message: impl Into<String>, data: Value) -> Response {
    Json(json!({ "message": message.into(), "data": data })).into_response()
}

pub fn fail(status: u16, message: impl Into<String>) -> Response {
    Json(json!({ "success": false, "message": message.into() })).with_status(status)
}

/// HTTP 413 khi upload vuot quota (Req 8.3): tra used va quota bytes.
pub fn quota_exceeded(used_bytes: i64, quota_bytes: i64) -> Response {
    Json(json!({
        "success": false,
        "message": "Dung lượng lưu trữ vượt quá hạn mức.",
        "data": { "used_bytes": used_bytes, "quota_bytes": quota_bytes },
    }))
    .with_status(413)
}

/// HTTP 413 khi tai khoan nhan khong du cho cho file/folder dang chuyen.
pub fn move_refused(refused: MoveRefused) -> Response {
    match refused {
        MoveRefused::DriveFull(full) => quota_exceeded(full.used_bytes, full.quota_bytes),
        MoveRefused::UploaderFull => fail(413, messages::uploader_quota_full()),
    }
}

/// HTTP 409 khi `base_version` cua client khong con khop `files.version`
/// (optimistic lock, `services::changes`).
pub fn version_conflict(current_version: i64) -> Response {
    Json(json!({
        "success": false,
        "message": "Tập tin đã bị thay đổi ở nơi khác. Hãy tải lại rồi thử lại.",
        "data": { "current_version": current_version },
    }))
    .with_status(409)
}

pub fn bad_request(message: impl Into<String>) -> Response {
    fail(400, message)
}

pub fn not_found(message: impl Into<String>) -> Response {
    fail(404, message)
}

pub fn forbidden(message: impl Into<String>) -> Response {
    fail(403, message)
}
