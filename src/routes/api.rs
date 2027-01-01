use laravel::auth::Authenticate;
use laravel::prelude::*;

use crate::http::guards::JwtAuth;
use laravel::http::middleware::LimitBody;

use crate::http::handlers::{
    access, activity, admin_disk_folders, admin_disk_indexes, admin_disk_tiers, admin_disks, admin_permissions,
    admin_roles, auth, authorize, change_cursors, changes, chunk_negotiations, chunks, comments, dashboard, drive,
    file_commits, file_manifests, file_previews, file_requests, files, folders, maintenance, notifications, quota,
    share_links, shared_drives, uploads, user_access, user_locks, user_roles,
};
use crate::http::middleware::BearerSkipsForgery;
use crate::http::middleware::require_admin;
use crate::routes::areas;

/// Tat ca API goc deu POST, giu nguyen method + envelope
/// `{success, message?, data?}` (ke-hoach §5). JWT 2-token (vong 2-token):
/// login/register/refresh tra envelope cap token (`access_token` +
/// `refresh_token` / `token_type:"bearer"` / `expires_in` = 86.400);
/// logout tu xac thuc + blacklist access `jti` / thu hoi refresh theo
/// `sid` + xoa session.
///
/// LUU Y DANG KY: cac route nay duoc dang ky trong nhom `web` (co session)
/// — nhom `api` cua framework la stateless nen session guard khong chay
/// tren do. File nay chi dinh nghia route; `src/routes/web.rs` goi no
/// trong `prefix("/api/v1")`.
///
/// BAO VE: nhom protected dung `Authenticate::via::<JwtAuth>()` (dual
/// auth session OR Bearer, xem `src/http/guards.rs`). Rieng
/// `POST /api/v1/auth/refresh` va `POST /api/v1/auth/logout` dung NGOAI nhom
/// guard: guard thuong validate `exp` nen token het han se bi chan 401
/// truoc khi handler kip chay — handler tu decode voi `validate_exp =
/// false` (refresh: de doi cap moi; logout: de thu hoi refresh token
/// cua phien, finding F1 vong JWT).
///
/// CSRF: `login` + `refresh` mien han (client chua co token luc
/// bootstrap); cac route con lai co Bearer thi wrapper
/// `BearerSkipsForgery` (xem `src/app.rs`) cho qua, khong Bearer thi
/// van chiu CSRF nhu cu.
///
/// Mien tru phai nham dung type `BearerSkipsForgery` — middleware CSRF
/// trong nhom `web` hien la wrapper nay, khong con la
/// `PreventRequestForgery` (xem `src/app.rs`). `.without_middleware`
/// cua framework loai theo `TypeId` nen mien tru theo
/// `PreventRequestForgery` la mien tru chet: wrapper van chay va tra
/// 403 Token_Mismatch_Response (403 kem header
/// `X-CSRF-Error: token-mismatch`) cho login tran (vong test JWT,
/// `.bangiao/ket-qua-test-jwt.md` §1). Khong mien theo URI trong wrapper (phuong an (a)): danh sach
/// URI dang chuoi se la ban sao thu hai cua danh sach route, de lech
/// khi doi ten/duong dan, trong khi mien tru theo type gan ngay tren
/// dinh nghia route.
pub fn routes(route: &mut Router) {
    // Login public (rate-limit o app.rs neu can them sau).
    route
        .post("/auth/login", auth::login)
        .without_middleware::<BearerSkipsForgery>();
    // Refresh public-guard (Bearer) — ngoai nhom guard (xem ghi chu tren).
    route
        .post("/auth/refresh", auth::refresh)
        .without_middleware::<BearerSkipsForgery>();
    // Logout public-guard (tu xac thuc Bearer/session trong handler) —
    // ngoai nhom guard: guard validate `exp` nen Bearer het han se bi
    // chan 401 truoc khi handler kip thu hoi refresh token cua phien
    // (finding F1 vong JWT). KHONG mien CSRF: session logout van can
    // XSRF; co Bearer thi wrapper `BearerSkipsForgery` cho qua.
    route.post("/auth/logout", auth::logout);

    // Truy cap Share_Link bang token (Req 6.2): khong can tai khoan, nen
    // ngoai nhom guard va mien CSRF nhu login (khong co session/Bearer).
    route
        .post("/share/access", share_links::access)
        .without_middleware::<BearerSkipsForgery>();
    route
        .post("/share/content", share_links::content)
        .without_middleware::<BearerSkipsForgery>();

    route
        .post("/share/thumbnail", share_links::thumbnail)
        .without_middleware::<BearerSkipsForgery>();
    route
        .post("/share/preview", share_links::preview)
        .without_middleware::<BearerSkipsForgery>();

    // File request (Req 14.4): upload cong khai bang token, ngoai nhom guard
    // va mien CSRF nhu cac route share.
    route
        .post("/file-requests/upload", file_requests::upload)
        .without_middleware::<BearerSkipsForgery>();

    route.middleware(Authenticate::via::<JwtAuth>()).group(|route| {
        route.post("/file-requests/create", file_requests::create);
        route.post("/auth/register", auth::register);
        route.post("/auth/profile", auth::profile);
        route.post("/auth/my-folder", auth::my_folders);
        route.post("/auth/my-shortcut", auth::my_shortcuts);

        route.post("/folders", folders::index);
        route.post("/folders/create", folders::store);
        route.post("/folders/update", folders::update);
        route.post("/folders/delete", folders::destroy);
        route.post("/folders/restore", folders::restore);
        route.post("/folders/delete-permanently", folders::delete_permanently);
        route.post("/folders/file-search", folders::search_file);
        route.post("/folders/set-shortcut", folders::set_shortcut);

        route.post("/file", files::index);
        route.post("/file/upload", files::store);
        route.post("/file/update", files::update);
        route.post("/file/delete", files::destroy);
        route.post("/trash", auth::trash);
        route.post("/file/restore", files::restore);
        route.post("/file/delete-permanently", files::delete_permanently);
        route.post("/file/thumbnail", files::thumbnail);
        route.post("/file/office-preview", file_previews::show);
        route.post("/file/versions", files::versions);
        route.post("/file/versions/restore", files::restore_version);
        route.post("/file/search", auth::search_file);
        route.post("/getfile", files::get_file_url);
        route.post("/file/set-shortcut", files::set_shortcut);
        route.post("/storage/usage", quota::usage);
        route.post("/stars/set", drive::set_star);
        route.post("/starred", drive::starred);
        route.post("/recent", drive::recent);
        route.post("/shared-with-me", drive::shared_with_me);
        route.post("/dashboard", dashboard::widgets);
        route.post("/notifications", notifications::index);
        route.post("/notifications/read", notifications::update);

        route.post("/upload/init", uploads::init);
        // Manh la byte tho, toi da `part_size` (5 MiB) > `LimitBody` mac dinh 2 MiB.
        route
            .post("/upload/part", uploads::part)
            .middleware(LimitBody::megabytes(8));
        route
            .put("/upload/part", uploads::part)
            .middleware(LimitBody::megabytes(8));
        route.post("/upload/complete", uploads::complete);
        route.post("/upload/status", uploads::status);

        route.post("/comments", comments::index);
        route.post("/comments/create", comments::store);
        route.post("/activity", activity::feed);
        route.post("/changes", changes::index);
        route.post("/changes/cursor", change_cursors::show);
        // Delta upload (P4). Chunk la byte tho, toi da 8 MiB > `LimitBody` 2 MiB.
        route.post("/chunk-negotiations", chunk_negotiations::store);
        route.put("/chunks", chunks::store).middleware(LimitBody::megabytes(9));
        route.post("/chunks", chunks::store).middleware(LimitBody::megabytes(9));
        route.post("/chunks/show", chunks::show);
        route.post("/file-commits", file_commits::store);
        route.post("/files/manifest", file_manifests::show);
        route.post("/access/show", access::show);
        route.post("/access/grant", access::store);
        route.post("/access/revoke", access::destroy);
        route.post("/access/restrict", access::restrict);
        route.post("/access/candidates", access::candidates);
        route.post("/share-links/create", share_links::create);
        route.post("/share-links/list", share_links::list);
        route.post("/share-links/revoke", share_links::revoke);
        areas::mount_api_member(route);
        areas::mount_api_manager(route);

        route.prefix("/admin").middleware(require_admin).group(|route| {
            route.post("/folder/add-user", authorize::add_user_to_folder);
            route.post("/folder/remove-user", authorize::remove_user_from_folder);
            route.post("/folder/list-user", authorize::list_user_in_folder);
            route.post("/folder/home", authorize::folders_home);
            route.post("/list-user", auth::list_users);
            route.post("/list-folder-of-user", authorize::list_folders_of_user);
            route.post("/edit-user", auth::edit_user);
            route.post("/delete-user", auth::delete_user);
            route.post("/users/set-role", user_roles::update);
            route.post("/users/access", user_access::show);
            route.post("/users/access/update", user_access::update);
            route.post("/users/lock", user_locks::update);
            route.post("/quota/show", quota::show);
            route.post("/quota/set", quota::set_quota);
            route.post("/quota/recalculate", quota::recalculate);
            route.post("/audit-log", activity::audit_log);
            route.post("/maintenance/runs", maintenance::index);
            route.post("/maintenance/runs/create", maintenance::store);
            route.post("/dashboard", dashboard::show);
            route.post("/shared-drives/create", shared_drives::create);
            route.post("/shared-drives/list", shared_drives::list);
            route.post("/shared-drives/members", shared_drives::members);
            route.post("/shared-drives/add-member", shared_drives::add_member);
            route.post("/shared-drives/change-role", shared_drives::change_role);
            route.post("/shared-drives/remove-member", shared_drives::remove_member);
            route.post("/shared-drives/quota/set", shared_drives::set_quota);
            route.post("/disks", admin_disks::index);
            route.post("/disks/create", admin_disks::store);
            route.post("/disks/update", admin_disks::update);
            route.post("/disks/tier", admin_disk_tiers::update);
            route.post("/disk-sources", admin_disks::sources);
            route.post("/disks/folders", admin_disk_folders::index);
            route.post("/disks/folders/create", admin_disk_folders::store);
            route.post("/disks/folders/members", admin_disk_folders::update);
            route.post("/disks/browse", admin_disk_indexes::browse);
            route.post("/disks/indexes", admin_disk_indexes::index);
            route.post("/disks/indexes/create", admin_disk_indexes::store);
            route.post("/disks/indexes/cancel", admin_disk_indexes::destroy);
            route.post("/disks/delete", admin_disks::destroy);
            route.post("/disks/default", admin_disks::set_default);
            route.post("/disks/rescan", admin_disks::rescan);
            route.post("/disks/usage", admin_disks::usage);
            route.post("/disks/migrate", admin_disks::migrate);
            route.post("/disks/migrations/list", admin_disks::migrations_show);
            route.post("/disks/migrations/cancel", admin_disks::migrations_cancel);
            route.post("/placement-rules", admin_disks::placement_rules_index);
            route.post("/placement-rules/create", admin_disks::placement_rules_store);
            route.post("/placement-rules/delete", admin_disks::placement_rules_destroy);
            route.post("/roles", admin_roles::index);
            route.post("/roles/create", admin_roles::store);
            route.post("/roles/update", admin_roles::update);
            route.post("/roles/sync-permissions", admin_roles::sync_permissions);
            route.post("/roles/delete", admin_roles::destroy);
            route.post("/permissions", admin_permissions::index);
            route.post("/permissions/delete", admin_permissions::destroy);
            areas::mount_api_admin(route);
        });
    });
}
