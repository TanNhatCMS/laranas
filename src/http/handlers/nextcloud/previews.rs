use laravel::http::{Request, Response, StatusCode};
use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::files::thumbnail_response;
use crate::models::{File, User};
use crate::services::nextcloud::dav::access::Access;
use crate::services::thumbnails::ThumbnailService;

/// `GET /index.php/avatar/{user}/{size}` (NC-15): LaraNAS không có ảnh đại diện. 404 với
/// thân `[]` như Nextcloud, client tự vẽ chữ cái đầu của tên.
pub async fn avatar() -> Response {
    Json(json!([])).with_status(StatusCode::NOT_FOUND)
}

/// `GET /index.php/core/preview?fileId=&x=&y=&forceIcon=0` (NC-15): trả đúng thumbnail
/// PNG của file (client tự co theo `x × y`). 404 khi file không tồn tại, không đọc được
/// hoặc chưa có thumbnail — `forceIcon=0` nghĩa là không nhận icon thay thế.
pub async fn preview(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Response> {
    let id = request
        .uri()
        .query()
        .and_then(|query| {
            url::form_urlencoded::parse(query.as_bytes())
                .find(|(name, _)| name == "fileId")
                .and_then(|(_, value)| value.parse::<u64>().ok())
        });
    let Some(id) = id else {
        return Ok(not_found());
    };
    let Some(file) = File::find_alive(id).await? else {
        return Ok(not_found());
    };
    // Mục không đọc được: 404, không lộ sự tồn tại.
    let access = Access::load(&user).await?;
    if !access.may(file.folder_id, |perms| perms.read) {
        return Ok(not_found());
    }
    let image = ThumbnailService::load_or_placeholder(&file).await;
    if image.placeholder {
        return Ok(not_found());
    }
    Ok(thumbnail_response(image))
}

fn not_found() -> Response {
    Json(json!([])).with_status(StatusCode::NOT_FOUND)
}
