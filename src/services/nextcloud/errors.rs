use laravel::errors::Status;
use laravel::http::{Request, Response, StatusCode, header};
use laravel::prelude::*;

use super::app_tokens::REALM;
use crate::http::middleware::is_dav_path;

/// Lỗi của lớp tương thích Nextcloud. Client chỉ đọc mã HTTP; `src/app.rs` vẽ thân bằng
/// [render]: XML `d:error` dưới `/remote.php/dav`, envelope OCS `failure` ở những nơi khác.
#[derive(Debug, thiserror::Error, Status)]
pub enum CompatError {
    #[error("{0}")]
    #[status(400)]
    BadRequest(String),
    #[error("Yêu cầu chưa được xác thực.")]
    #[status(401)]
    Unauthorized,
    #[error("{0}")]
    #[status(403)]
    Forbidden(String),
    #[error("{0}")]
    #[status(404)]
    NotFound(String),
    #[error("Method không được hỗ trợ ở địa chỉ này.")]
    #[status(405)]
    MethodNotAllowed,
    #[error("{0}")]
    #[status(409)]
    Conflict(String),
    #[error("Mục đã bị thay đổi ở nơi khác.")]
    #[status(412)]
    PreconditionFailed,
    #[error("{0}")]
    #[status(413)]
    TooLarge(String),
    #[error("Mục đang bị khóa.")]
    #[status(423)]
    Locked,
    #[error("Quá nhiều lần đăng nhập sai. Vui lòng thử lại sau.")]
    #[status(429)]
    TooManyRequests,
    #[error("Ổ lưu trữ tạm thời không truy cập được.")]
    #[status(503)]
    ServiceUnavailable,
    #[error("Không đủ dung lượng lưu trữ.")]
    #[status(507)]
    InsufficientStorage,
}

/// Giá trị header `WWW-Authenticate` của lỗi 401.
pub fn basic_challenge() -> String {
    format!("Basic realm=\"{REALM}\"")
}

/// Thân phản hồi của [CompatError] theo nơi request đến.
pub fn render(error: &CompatError, request: &Request, status: StatusCode) -> Response {
    let mut response = if is_dav_path(request.path()) {
        // `d:error` của Sabre/DAV: client desktop hiện `s:message` cho người dùng.
        format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
             <d:error xmlns:d=\"DAV:\" xmlns:s=\"http://sabredav.org/ns\">\n\
             <s:message>{}</s:message>\n\
             </d:error>\n",
            quick_xml::escape::escape(error.to_string())
        )
        .with_status(status)
        .with_header(header::CONTENT_TYPE, "application/xml; charset=utf-8")
    } else {
        ocs::failure(status.as_u16(), error.to_string())
    };
    if status == StatusCode::UNAUTHORIZED {
        response = response.with_header(header::WWW_AUTHENTICATE, basic_challenge());
    }
    response
}

pub mod ocs {
    use laravel::prelude::*;
    use serde_json::{Value, json};

    /// Envelope OCS v2 thành công: `ocs.meta` luôn `ok`/200, dữ liệu nằm trong `ocs.data`.
    pub fn ok(data: Value) -> Response {
        Json(envelope(data)).into_response()
    }

    /// Envelope dạng `Value`, cho những nơi cần tự serialize (kèm ETag).
    pub fn envelope(data: Value) -> Value {
        json!({ "ocs": { "meta": meta("ok", 200, "OK"), "data": data } })
    }

    /// Envelope OCS v2 thất bại: `meta.statuscode` bằng mã HTTP của phản hồi.
    pub fn failure(status: u16, message: impl Into<String>) -> Response {
        Json(json!({ "ocs": { "meta": meta("failure", status, message.into()), "data": [] } })).with_status(status)
    }

    fn meta(status: &str, statuscode: u16, message: impl Into<String>) -> Value {
        json!({ "status": status, "statuscode": statuscode, "message": message.into() })
    }
}
