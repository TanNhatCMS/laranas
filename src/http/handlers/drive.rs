//! Star, Starred, Recent, Shared with me (Req 9.1 - 9.4, 9.10).
use laravel::auth::Authenticated;
use laravel::pagination::{self, Paginator};
use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::common::{check_file_permission, check_folder_permission};
use crate::http::{respond, validate};
use crate::models::{File, User};
use crate::services::drive_views::{DriveViews, RECENT_PAGE_SIZE};
use crate::services::messages;
use crate::services::share_links::ShareableKind;

/// POST /api/v1/stars/set — `{starrable_type: "file"|"folder", starrable_id,
/// starred}`. Idempotent: lap lai cung yeu cau khong doi trang thai (Req 9.1).
/// Gan sao can quyen `read` tren muc; bo sao khong can (chi xoa dong cua
/// chinh user).
pub async fn set_star(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(kind) = validate::as_str(&body, "starrable_type").and_then(ShareableKind::parse) else {
        return Ok(respond::bad_request(messages::in_list("starrable_type")));
    };
    let Some(id) = validate::as_u64(&body, "starrable_id") else {
        return Ok(respond::bad_request(messages::required("starrable_id")));
    };
    let Some(starred) = validate::as_bool(&body, "starred") else {
        return Ok(respond::bad_request(messages::required("starred")));
    };

    if starred {
        let denied = match kind {
            ShareableKind::File => match File::find_alive(id).await? {
                Some(file) => check_file_permission(&user, &file, "read").await?,
                None => return Ok(respond::not_found(messages::not_found("Tập tin"))),
            },
            ShareableKind::Folder => check_folder_permission(&user, id, "read", false).await?,
        };
        if let Some(err) = denied {
            return Ok(err);
        }
        DriveViews::star(user.id, kind, id).await?;
    } else {
        DriveViews::unstar(user.id, kind, id).await?;
    }

    Ok(respond::ok(json!({
        "starrable_type": kind.as_str(),
        "starrable_id": id,
        "starred": starred,
    })))
}

/// POST /api/v1/starred — muc user da gan sao va con truy cap duoc (Req 9.2).
pub async fn starred(Authenticated(user): Authenticated<User>) -> respond::ApiResult {
    let items = DriveViews::starred(&user).await?;
    Ok(respond::ok(json!({ "items": items })))
}

/// POST /api/v1/recent — muc truy cap duoc, `updated_at` giam dan, 50 muc moi
/// trang (Req 9.3, 9.10).
pub async fn recent(Authenticated(user): Authenticated<User>) -> respond::ApiResult {
    let page = pagination::current_page();
    let (total, items) = DriveViews::recent(&user, page).await?;
    let paginator = Paginator::new(items, total, RECENT_PAGE_SIZE, page);
    Ok(respond::ok(json!({ "items": paginator })))
}

/// POST /api/v1/shared-with-me — muc truy cap duoc qua role folder hoac
/// Share_Link cua nguoi khac (Req 9.4).
pub async fn shared_with_me(Authenticated(user): Authenticated<User>) -> respond::ApiResult {
    let items = DriveViews::shared_with_me(&user).await?;
    Ok(respond::ok(json!({ "items": items })))
}
