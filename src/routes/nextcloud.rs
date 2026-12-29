//! Lớp API tương thích Nextcloud (docs/spec-nextcloud-compat.md).
//!
//! Đăng ký bằng `routing.routes` — không nhóm nào, nghĩa là không session, không CSRF;
//! client Nextcloud xác thực bằng Basic trên từng route. Route chỉ tồn tại khi
//! `NEXTCLOUD_COMPAT` bật (xem `src/app.rs`).

use laravel::auth::Authenticate;
use laravel::http::middleware::{LimitBody, Timeout};
use laravel::prelude::*;

use crate::http::guards::AppPasswordGuard;
use crate::http::handlers::nextcloud::{account, activity, dav, login_flow, ocs, previews, search, shares, status};

/// Mảnh tải lên của client tối đa 15 MiB; 32 MiB chừa chỗ cho body PROPFIND lớn.
const DAV_BODY_MB: usize = 32;

pub fn routes(route: &mut Router) {
    route.get("/status.php", status::status);

    // Login Flow v2 và dọn tài khoản: ẩn danh, client chưa có app password.
    route.post("/index.php/login/v2", login_flow::init);
    route.post("/index.php/login/v2/poll", login_flow::poll);
    route.post("/index.php/core/wipe/check", account::wipe_check);
    route.post("/index.php/core/wipe/success", account::wipe_success);

    route
        .middleware(Authenticate::via::<AppPasswordGuard>())
        .group(|route| {
            route.get("/ocs/v2.php/cloud/user", ocs::user);
            route.get("/ocs/v2.php/cloud/capabilities", ocs::capabilities);
            // Thông báo (NC-18): GET base/`{id}`, DELETE `{id}` = đóng, DELETE base = đọc tất cả.
            route.get(
                "/ocs/v2.php/apps/notifications/api/v2/notifications",
                ocs::notifications,
            );
            route.get(
                "/ocs/v2.php/apps/notifications/api/v2/notifications/{id}",
                ocs::notification,
            );
            route.delete("/ocs/v2.php/apps/notifications/api/v2/notifications/{id}", ocs::dismiss);
            route.delete("/ocs/v2.php/apps/notifications/api/v2/notifications", ocs::clear);
            route.delete("/ocs/v2.php/core/apppassword", account::app_password);
            route.get("/index.php/avatar/{user}/{size}", previews::avatar);
            route.get("/index.php/avatar/{user}", previews::avatar);
            route.get("/index.php/core/preview", previews::preview);

            // Tìm kiếm thống nhất (NC-12).
            route.get("/ocs/v2.php/search/providers", search::providers);
            route.get("/ocs/v2.php/search/providers/files/search", search::search);

            // Chia sẻ (NC-16): shares + sharees.
            const SHARING: &str = "/ocs/v2.php/apps/files_sharing/api/v1";
            route.get(&format!("{SHARING}/shares"), shares::index);
            route.post(&format!("{SHARING}/shares"), shares::store);
            route.get(&format!("{SHARING}/shares/{{id}}"), shares::show);
            route.put(&format!("{SHARING}/shares/{{id}}"), shares::update);
            route.delete(&format!("{SHARING}/shares/{{id}}"), shares::destroy);
            route.get(&format!("{SHARING}/sharees"), shares::sharees);

            // Hoạt động của chính user (NC-20).
            route.get("/ocs/v2.php/apps/activity/api/v2/activity", activity::activity);

            // Trạng thái người dùng rỗng (NC-19) và gợi ý rỗng (NC-21) — client bỏ qua.
            route.get("/ocs/v2.php/apps/user_status/api/v1/statuses/{user}", ocs::user_status);
            route.get(
                "/ocs/v2.php/apps/user_status/api/v1/predefined_statuses",
                ocs::predefined_statuses,
            );
            route.get(
                "/ocs/v2.php/apps/recommendations/api/v1/recommendations",
                ocs::recommendations,
            );

            // WebDAV: body tới `DAV_BODY_MB`, và không bị timeout 30 giây mặc định khi
            // truyền mảnh chậm. Gốc và path con là hai route vì router cắt `/` cuối trước khi so.
            route
                .middleware((LimitBody::megabytes(DAV_BODY_MB), Timeout::after(10.minutes())))
                .group(|route| {
                    route.any("/remote.php/dav", dav::root);
                    route.any("/remote.php/dav/{*path}", dav::nested);
                });
        });
}
