use laravel::http::Response;
use laravel::prelude::*;
use serde_json::json;

use crate::models::AppToken;
use crate::services::nextcloud::{
    app_tokens::AppTokenService,
    errors::{CompatError, ocs},
};

/// `DELETE /ocs/v2.php/core/apppassword` (NC-21): client gọi khi người dùng gỡ tài khoản
/// khỏi app. Thu hồi đúng app password của request này.
pub async fn app_password(request: Request) -> laravel::Result<Response> {
    let Some(token_id) = request.extension::<AppToken>().map(|token| token.id) else {
        return Err(laravel::Error::new(401, CompatError::Unauthorized));
    };
    AppTokenService::revoke(token_id).await?;
    Ok(ocs::ok(json!([])))
}

/// `POST /index.php/core/wipe/check` (NC-21): client hỏi khi bị 401, để biết admin có yêu
/// cầu xoá tài khoản trên máy không. LaraNAS không có cơ chế đó; công khai, không xác thực.
pub async fn wipe_check() -> Response {
    Json(json!({ "wipe": false })).into_response()
}

/// `POST /index.php/core/wipe/success`: client báo đã xoá dữ liệu máy; luôn nhận 200.
pub async fn wipe_success() -> Response {
    Json(json!({ "status": "success" })).into_response()
}
