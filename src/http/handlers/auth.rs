use laravel::auth::{Auth, Authenticated};
use laravel::config::Section;
use laravel::container::Inject;
use laravel::model::create;
use laravel::pagination::{self, Paginator};
use laravel::prelude::*;
use serde_json::{Value, json};
use std::collections::HashSet;

use crate::config::JwtConfig;
use crate::http::handlers::common::required_id;
use crate::http::{respond, serialize, validate};
use crate::models::{File, Folder, User};
use crate::modules::suspicious_login::{self, LoginFailure, Monitor};
use crate::services::access_grants;
use crate::services::role_policy::{GlobalRole, RolePolicy};
use crate::services::search::{ContentIndex, SearchFilters};
use crate::services::system_permissions::{self as sys, SystemAccess};
use crate::services::{accents, drive_views, jwt, messages, permissions};

/// POST /api/v1/auth/register — can quyen `users.manage`. Tra 201 envelope
/// `respondWithToken` (co `access_token`/`token_type`/`expires_in`).
pub async fn register(
    Authenticated(admin): Authenticated<User>,
    jwt_config: Section<JwtConfig>,
    request: Request,
) -> respond::ApiResult {
    if !sys::allows(admin.id, sys::USERS_MANAGE).await? {
        return Ok(respond::forbidden(messages::permission_denied()));
    }
    let body = validate::body(&request).await;

    let Some(name) = validate::as_str(&body, "name") else {
        return Ok(respond::bad_request(messages::required("Họ và tên")));
    };
    if let Err(message) = validate::check_name(name) {
        return Ok(respond::bad_request(message));
    }
    let Some(username) = validate::as_str(&body, "username") else {
        return Ok(respond::bad_request(messages::required("Tài khoản")));
    };
    if let Err(message) = validate::check_username(username) {
        return Ok(respond::bad_request(message));
    }
    let Some(password) = validate::as_str(&body, "password") else {
        return Ok(respond::bad_request(messages::required("Mật khẩu")));
    };
    if let Err(message) = validate::check_password(password) {
        return Ok(respond::bad_request(message));
    }
    let Some(password_confirmation) = validate::as_str(&body, "password_confirmation") else {
        return Ok(respond::bad_request(messages::required("Xác nhận mật khẩu")));
    };
    if password != password_confirmation {
        return Ok(respond::bad_request(messages::confirmed("Xác nhận mật khẩu")));
    }
    if User::query().filter(User::name.eq(name)).count().await? > 0 {
        return Ok(respond::bad_request(messages::unique("Họ và tên")));
    }
    if User::query().filter(User::username.eq(username)).count().await? > 0 {
        return Ok(respond::bad_request(messages::unique("Tài khoản")));
    }

    let user: User = create!(User {
        name: name.to_string(),
        username: username.to_string(),
        password: password.to_string(),
    })
    .await?;

    let (access, refresh, sid) = match jwt::issue_pair(&jwt_config, &user) {
        Ok(pair) => pair,
        Err(_) => return Ok(respond::fail(500, "Không tạo được mã token.")),
    };
    if store_issued_refresh(&jwt_config, &user, &refresh, &sid).await.is_err() {
        return Ok(respond::fail(500, "Không tạo được mã token."));
    }
    Ok(jwt::respond_with_token_pair(
        &user,
        access,
        refresh,
        &jwt_config,
        GlobalRole::Member,
        201,
    ))
}

/// POST /api/v1/auth/login — public. Sai credentials -> 401. Dung -> tao
/// session (cookie) + tra 200 envelope `respondWithToken` (co
/// `access_token`/`token_type`/`expires_in`).
pub async fn login(
    auth: Auth<User>,
    monitor: Inject<Monitor>,
    jwt_config: Section<JwtConfig>,
    request: Request,
) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let username = validate::as_str(&body, "username").unwrap_or("");
    let password = validate::as_str(&body, "password").unwrap_or("");
    let remember = validate::as_bool(&body, "remember").unwrap_or(false);

    let user = match suspicious_login::authenticate(&monitor, &auth, &request, username, password, remember).await {
        Ok(user) => user,
        Err(LoginFailure::Rejected) => return Ok(respond::fail(401, messages::credentials())),
        Err(LoginFailure::Blocked) => return Ok(respond::fail(403, messages::login_blocked())),
        Err(LoginFailure::TooManyAttempts(_) | LoginFailure::Throttled) => {
            return Ok(respond::fail(429, messages::too_many_login_attempts()));
        }
        Err(LoginFailure::Other(error)) => return Err(error),
    };
    // Kiem tra sau khi mat khau dung: sai mat khau van 401 nhu cu, khong lo tai khoan nao bi khoa.
    if user.is_disabled() {
        auth.logout().await?;
        return Ok(respond::fail(403, messages::account_disabled()));
    }

    let (access, refresh, sid) = match jwt::issue_pair(&jwt_config, &user) {
        Ok(pair) => pair,
        Err(_) => return Ok(respond::fail(500, "Không tạo được mã token.")),
    };
    if store_issued_refresh(&jwt_config, &user, &refresh, &sid).await.is_err() {
        return Ok(respond::fail(500, "Không tạo được mã token."));
    }
    let role = RolePolicy::role_of(user.id).await?;
    Ok(jwt::respond_with_token_pair(
        &user,
        access,
        refresh,
        &jwt_config,
        role,
        200,
    ))
}

/// Luu row refresh token vua cap. Decode lai refresh token vua ky de lay
/// `jti` + `exp` (`jti` chi sinh trong luc ky nen khong lay duoc tu
/// `issue_pair`). Loi -> `Err` (500 o caller): khong tra cap token khi
/// row chua luu — neu khong client cam refresh token ma server khong
/// biet den no, refresh sau do se 401 vo ly.
async fn store_issued_refresh(config: &JwtConfig, user: &User, refresh: &str, sid: &str) -> laravel::Result<()> {
    let Some(claims) = jwt::decode_token(config, refresh, true) else {
        return Err(laravel::Error::msg("Không tạo được mã token."));
    };
    jwt::store_refresh_token(&jwt::sha256_hex(&claims.jti), user.id, sid, claims.exp).await
}

/// POST /api/v1/auth/logout — nam NGOAI nhom guard (`src/routes/api.rs`):
/// guard validate `exp` nen Bearer het han se bi chan 401 truoc khi
/// handler chay — ma access token chi song 1 ngay nen "logout bang access
/// token da het han" gap thuong xuyen, va refresh token cua phien do se
/// khong bi thu hoi (finding F1 vong JWT). Handler tu xac thuc.
///
/// Co Bearer: decode voi `validate_exp = false` (thu hoi duoc ca token
/// da het han). Decode loi / `sub` khong parse duoc / `typ` la ->
/// 401 envelope `credentials()`, KHONG xoa session (fail-closed, dung
/// quy tac "Bearer sai -> khong fallback session" cua guard).
/// - `typ == "access"`: blacklist `jti` access (`expires_at = exp`) +
///   thu hoi refresh token theo `sid` (neu `sid` rong: thu hoi toan bo
///   refresh token cua user, phong thu).
/// - `typ == "refresh"`: thu hoi truc tiep row co `jti_hash` do (client
///   chi con giu refresh token van logout duoc). Access token cua phien
///   do khong bi blacklist trong truong hop nay — no con song toi da
///   toi `exp` (1 ngay); xem ke-hoach-2token §9.4.
///
/// Sau do luon xoa session (neu co) + tra `{message}` nhu cu.
///
/// Khong Bearer: duong session nhu cu — co user session -> xoa session
/// -> 200; guest -> 401.
pub async fn logout(auth: Auth<User>, jwt_config: Section<JwtConfig>, request: Request) -> respond::ApiResult {
    if let Some(token) = request.bearer_token() {
        let Some(claims) = jwt::decode_token(&jwt_config, token, false) else {
            return Ok(respond::fail(401, messages::credentials()));
        };
        let Some(user_id) = jwt::subject_user_id(&claims) else {
            return Ok(respond::fail(401, messages::credentials()));
        };
        match claims.typ.as_str() {
            jwt::TOKEN_TYPE_ACCESS => {
                let _ = jwt::blacklist_jti(&claims.jti, user_id, claims.exp).await;
                if claims.sid.is_empty() {
                    let _ = jwt::revoke_all_user_refresh_tokens(user_id).await;
                } else {
                    let _ = jwt::revoke_refresh_family(&claims.sid, user_id).await;
                }
            }
            jwt::TOKEN_TYPE_REFRESH => {
                let _ = jwt::revoke_refresh_token(&jwt::sha256_hex(&claims.jti)).await;
            }
            _ => return Ok(respond::fail(401, messages::credentials())),
        }
        auth.logout().await?;
        return Ok(respond::message_only("Đăng xuất thành công"));
    }
    match request.user::<User>().await? {
        Some(_) => {
            auth.logout().await?;
            Ok(respond::message_only("Đăng xuất thành công"))
        }
        None => Ok(respond::fail(401, messages::credentials())),
    }
}

/// POST /api/v1/auth/refresh — chi nhan refresh token, xoay vong cap cap
/// moi. Route dung NGOAI nhom guard (`src/routes/api.rs`): guard validate
/// `exp` nen token het han se bi chan 401 truoc khi handler chay.
///
/// Thu tu kiem tra la contract (ke-hoach-2token §3.3) — sai thu tu la
/// sai message 401:
/// 1. Khong co Bearer -> 401 `credentials()`. 2. Decode voi
///    `validate_exp = false` (de phan biet "het han" voi "sai chu ky" o
///    buoc 4; van verify chu ky + `iss` + du claim) — decode fail ->
///    401 `credentials()`. 3. `typ != "refresh"` -> 401 `credentials()`
///    (diem chan "refresh bang access token"). 4. `exp <= now` -> 401
///    `token_expired()`. 5. Tra bang `refresh_tokens` theo `jti_hash`:
///    khong co row -> 401 `credentials()`. 6. Row da thu hoi -> phat
///    hien tai su dung: thu hoi toan bo family `sid` roi 401
///    `credentials()`. 7. Row `expires_at <= now` -> 401
///    `token_expired()` (moc tuyet doi da qua). 8. User (`sub`) khong
///    con ton tai -> 401 `credentials()`. 9. Thu hoi row cu, cap cap moi
///    bang `issue_rotated_pair` (cung `sid`, refresh moi GIU NGUYEN
///    `expires_at` tuyet doi cua row cu), insert row moi. 10. Tra 200
///    envelope `respond_with_token_pair`.
pub async fn refresh(jwt_config: Section<JwtConfig>, request: Request) -> respond::ApiResult {
    let Some(token) = request.bearer_token() else {
        return Ok(respond::fail(401, messages::credentials()));
    };
    let Some(claims) = jwt::decode_token(&jwt_config, token, false) else {
        return Ok(respond::fail(401, messages::credentials()));
    };
    if claims.typ != jwt::TOKEN_TYPE_REFRESH {
        return Ok(respond::fail(401, messages::credentials()));
    }
    let now = jwt::now_epoch();
    if claims.exp <= now {
        return Ok(respond::fail(401, messages::token_expired()));
    }
    let jti_hash = jwt::sha256_hex(&claims.jti);
    let Some(row) = jwt::find_refresh_token_by_jti_hash(&jti_hash).await? else {
        return Ok(respond::fail(401, messages::credentials()));
    };
    if row.revoked_at.is_some() {
        if let Some(user_id) = jwt::subject_user_id(&claims) {
            jwt::revoke_refresh_family(&claims.sid, user_id).await?;
        }
        return Ok(respond::fail(401, messages::credentials()));
    }
    if row.expires_at.as_second() <= now as i64 {
        return Ok(respond::fail(401, messages::token_expired()));
    }
    let Some(user_id) = jwt::subject_user_id(&claims) else {
        return Ok(respond::fail(401, messages::credentials()));
    };
    let Some(user) = User::find(user_id).await? else {
        return Ok(respond::fail(401, messages::credentials()));
    };
    if user.is_disabled() {
        jwt::revoke_refresh_token(&jti_hash).await?;
        return Ok(respond::fail(401, messages::account_disabled()));
    }
    jwt::revoke_refresh_token(&jti_hash).await?;
    let absolute_expiry = row.expires_at.as_second() as u64;
    let (access, refresh) = match jwt::issue_rotated_pair(&jwt_config, &user, &claims.sid, absolute_expiry) {
        Ok(pair) => pair,
        Err(_) => return Ok(respond::fail(500, "Không tạo được mã token.")),
    };
    if store_issued_refresh(&jwt_config, &user, &refresh, &claims.sid)
        .await
        .is_err()
    {
        return Ok(respond::fail(500, "Không tạo được mã token."));
    }
    let role = RolePolicy::role_of(user.id).await?;
    Ok(jwt::respond_with_token_pair(
        &user,
        access,
        refresh,
        &jwt_config,
        role,
        200,
    ))
}

/// POST /api/v1/auth/profile — tra TRUC TIEP object user (khong envelope),
/// nhu goc `response()->json(auth()->user())`.
pub async fn profile(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Value>> {
    Ok(Json(serialize::user_json(&user)))
}

/// POST /api/v1/auth/my-folder — folder cua user, paginate 10/trang.
pub async fn my_folders(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let _ = request;
    let page = pagination::current_page();
    let per_page: u64 = 10;

    if user.has_role("admin").await? {
        let total = Folder::query().filter(Folder::deleted_at.is_null()).count().await?;
        let folders = Folder::query()
            .filter(Folder::deleted_at.is_null())
            .order_by(Folder::id)
            .limit(per_page)
            .offset((page - 1) * per_page)
            .get()
            .await?;
        let mut items = Vec::new();
        for folder in &folders {
            let perms = folder.folder_permission(&user).await?;
            let mut value = serialize::folder_json(folder, &perms);
            value["role"] = json!("Super admin");
            value["breadcrumb"] = json!(folder.display_breadcrumb().await?);
            items.push(value);
        }
        let paginator = Paginator::new(items, total as u64, per_page, page);
        return Ok(respond::ok(json!({ "folders": paginator })));
    }

    let mut list_roles: Vec<(u64, &'static str)> = access_grants::folder_relations(user.id)
        .await?
        .into_iter()
        .map(|(folder_id, relation)| (folder_id, relation.as_str()))
        .collect();
    list_roles.sort_unstable();
    let folder_ids: Vec<u64> = list_roles.iter().map(|(folder_id, _)| *folder_id).collect();

    let mut folders_json = Vec::new();
    for (folder_id, role_name) in &list_roles {
        let Some(folder) = Folder::find_alive(*folder_id).await? else {
            continue;
        };
        let perms = folder.folder_permission(&user).await?;
        let mut value = serialize::folder_json(&folder, &perms);
        value["role"] = json!(role_name);
        value["breadcrumb"] = json!(breadcrumb_for_roles(&folder, &folder_ids).await?);
        folders_json.push(value);
    }

    let total = folders_json.len() as u64;
    let offset = ((page - 1) as usize) * (per_page as usize);
    let items: Vec<Value> = folders_json.into_iter().skip(offset).take(per_page as usize).collect();
    let paginator = Paginator::new(items, total, per_page, page);
    Ok(respond::ok(json!({ "folders": paginator })))
}

/// Breadcrumb chi gom cac folder nam trong role list cua user (giong
/// closure `$setBreadcrumb` trong `myFolders` goc).
async fn breadcrumb_for_roles(folder: &Folder, role_folder_ids: &[u64]) -> laravel::Result<Vec<String>> {
    let mut names = Vec::new();
    let mut current = folder.clone();
    while let Some(parent) = current.parent().await? {
        if role_folder_ids.contains(&current.id) {
            names.push(current.name.clone());
        }
        current = parent;
    }
    names.reverse();
    Ok(names)
}

/// POST /api/v1/auth/my-shortcut — folder/file shortcut cua user.
/// Luu y goc: `upload_by` cua file shortcut = ten user HIEN TAI (khong
/// phai nguoi upload that) — giu nguyen hanh vi.
pub async fn my_shortcuts(Authenticated(user): Authenticated<User>) -> respond::ApiResult {
    let folder_shortcuts = crate::models::FolderShortcut::query()
        .filter(crate::models::FolderShortcut::user_id.eq(user.id))
        .order_by(crate::models::FolderShortcut::id)
        .get()
        .await?;
    let mut folders_json = Vec::new();
    for shortcut in &folder_shortcuts {
        let Some(folder) = Folder::find_with_trashed(shortcut.folder_id).await? else {
            continue;
        };
        let perms = folder.folder_permission(&user).await?;
        folders_json.push(json!({
            "id": folder.id,
            "name": folder.name,
            "permission": serialize::folder_json(&folder, &perms)["permission"],
            "deleted_at": folder.deleted_at,
            "created_at": folder.created_at,
            "updated_at": folder.updated_at,
        }));
    }

    let file_shortcuts = crate::models::FileShortcut::query()
        .filter(crate::models::FileShortcut::user_id.eq(user.id))
        .order_by(crate::models::FileShortcut::id)
        .get()
        .await?;
    let mut files_json = Vec::new();
    for shortcut in &file_shortcuts {
        let Some(file) = File::find_with_trashed(shortcut.file_id).await? else {
            continue;
        };
        let perms = file.file_permissions(&user).await?;
        let mut value = serialize::file_json(&file, &perms, &user.name);
        // Goc: shortcut file khong co `permissions`/`_display`/`upload_by`
        // tinh theo folder — giu cac field co ban + upload_by = user hien tai.
        value["upload_by"] = json!(user.name);
        files_json.push(value);
    }

    Ok(respond::ok(json!({
        "folders": folders_json,
        "files": files_json,
    })))
}

/// POST /api/v1/trash — thung rac. Admin thay tat ca; non-admin chi trong cac
/// folder theo role. Folder con khong xuat hien rieng khi parent da trong
/// trash.
pub async fn trash(Authenticated(user): Authenticated<User>) -> respond::ApiResult {
    let is_admin = user.has_role("admin").await?;
    let mut files_json: Vec<Value> = Vec::new();
    let mut folders_json: Vec<Value> = Vec::new();

    if is_admin {
        let all_folders = Folder::query().order_by(Folder::id).get().await?;
        let mut trashed_ids: Vec<u64> = Vec::new();
        for folder in &all_folders {
            if folder.is_trashed() {
                let perms = folder.folder_permission(&user).await?;
                let mut value = serialize::folder_json_raw(folder, &perms);
                drive_views::add_days_remaining(&mut value, folder.deleted_at);
                folders_json.push(value);
                trashed_ids.push(folder.id);
            } else {
                for file in File::trashed_in_folder(folder.id).await? {
                    let perms = file.file_permissions(&user).await?;
                    let upload_by = file.upload_by_name().await?;
                    let mut value = serialize::file_json(&file, &perms, &upload_by);
                    drive_views::add_days_remaining(&mut value, file.deleted_at);
                    files_json.push(value);
                }
            }
        }
        // Loc bo folder con ma parent da nam trong trash.
        folders_json.retain(|f| {
            let parent = f["folder_id"].as_u64();
            !matches!(parent, Some(pid) if trashed_ids.contains(&pid))
        });
    } else {
        let mut readable: Vec<u64> = access_grants::folder_relations(user.id).await?.into_keys().collect();
        readable.sort_unstable();
        let mut seen_folder_ids: Vec<u64> = Vec::new();
        let mut seen_file_ids: Vec<u64> = Vec::new();
        let mut trashed_ids: Vec<u64> = Vec::new();
        for folder_id in readable {
            let Some(folder) = Folder::find_with_trashed(folder_id).await? else {
                continue;
            };
            if folder.is_trashed() {
                if !seen_folder_ids.contains(&folder.id) {
                    seen_folder_ids.push(folder.id);
                    trashed_ids.push(folder.id);
                    let perms = folder.folder_permission(&user).await?;
                    let mut value = serialize::folder_json(&folder, &perms);
                    drive_views::add_days_remaining(&mut value, folder.deleted_at);
                    folders_json.push(value);
                }
                continue;
            }
            for file in File::trashed_in_folder(folder_id).await? {
                if !seen_file_ids.contains(&file.id) {
                    seen_file_ids.push(file.id);
                    let perms = file.file_permissions(&user).await?;
                    let upload_by = file.upload_by_name().await?;
                    let mut value = serialize::file_json(&file, &perms, &upload_by);
                    drive_views::add_days_remaining(&mut value, file.deleted_at);
                    files_json.push(value);
                }
            }
        }
        folders_json.retain(|f| {
            let parent = f["folder_id"].as_u64();
            !matches!(parent, Some(pid) if trashed_ids.contains(&pid))
        });
    }

    Ok(respond::ok(json!({
        "trash": { "files": files_json, "folders": folders_json }
    })))
}

pub(crate) async fn role_sets() -> laravel::Result<(HashSet<u64>, HashSet<u64>)> {
    Ok((
        permissions::user_ids_with_role("admin").await?,
        permissions::user_ids_with_role("manager").await?,
    ))
}

pub(crate) fn user_with_role(user: &User, admins: &HashSet<u64>, managers: &HashSet<u64>) -> Value {
    let role = if admins.contains(&user.id) {
        "admin"
    } else if managers.contains(&user.id) {
        "manager"
    } else {
        "member"
    };
    let mut value = serialize::user_json(user);
    value["role"] = json!(role);
    value["disabled_at"] = json!(user.disabled_at);
    value
}

/// POST /api/v1/admin/list-user — can quyen xem nguoi dung, quan ly drive hoac xem nhat ky. `get_all=1` -> tat ca, khong thi
/// paginate 10.
pub async fn list_users(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    if !SystemAccess::of(admin.id)
        .await?
        .allows_any(&[sys::USERS_VIEW, sys::DRIVES_MANAGE, sys::AUDIT_VIEW])
    {
        return Ok(respond::forbidden(messages::permission_denied()));
    }
    let body = validate::body(&request).await;
    let get_all = validate::as_bool(&body, "get_all").unwrap_or(false);
    let page = pagination::current_page();

    if get_all {
        let users = User::query().order_by(User::id).get().await?;
        let (admins, managers) = role_sets().await?;
        let items: Vec<Value> = users.iter().map(|u| user_with_role(u, &admins, &managers)).collect();
        return Ok(respond::ok_msg(
            "Lấy danh sách người dùng thành công",
            json!({ "users": items }),
        ));
    }

    let paginator = User::query().order_by(User::id).paginate(10).await?;
    let (admins, managers) = role_sets().await?;
    let items: Vec<Value> = paginator
        .items()
        .iter()
        .map(|u| user_with_role(u, &admins, &managers))
        .collect();
    let paginator = Paginator::new(items, paginator.total(), 10, page);
    Ok(respond::ok_msg(
        "Lấy danh sách người dùng thành công",
        json!({ "users": paginator }),
    ))
}

/// POST /api/v1/admin/edit-user — can quyen `users.manage`.
/// DOI SO VOI GOC: goc `unset($user->username)` khi edit admin (chi lam
/// response thieu field, khong doi DB); ban nay bo qua field username khi
/// edit admin va response van du username.
pub async fn edit_user(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    if !sys::allows(admin.id, sys::USERS_MANAGE).await? {
        return Ok(respond::forbidden(messages::permission_denied()));
    }
    let body = validate::body(&request).await;
    let Some(id) = required_id(&body) else {
        return Ok(respond::bad_request(messages::required("ID")));
    };
    let Some(mut target) = User::find(id).await? else {
        return Ok(respond::bad_request(messages::not_found("Người dùng")));
    };
    if !sys::may_manage_account(admin.id, id).await? {
        return Ok(respond::forbidden(messages::protected_account()));
    }

    let Some(name) = validate::as_str(&body, "name") else {
        return Ok(respond::bad_request(messages::required("Họ và tên")));
    };
    if let Err(message) = validate::check_name(name) {
        return Ok(respond::bad_request(message));
    }
    let Some(username) = validate::as_str(&body, "username") else {
        return Ok(respond::bad_request(messages::required("Tài khoản")));
    };
    if let Err(message) = validate::check_username(username) {
        return Ok(respond::bad_request(message));
    }
    if let Some(password) = validate::as_str(&body, "password")
        && !password.is_empty()
        && let Err(message) = validate::check_password(password)
    {
        return Ok(respond::bad_request(message));
    }

    if User::query()
        .filter(User::name.eq(name) & User::id.ne(id))
        .count()
        .await?
        > 0
    {
        return Ok(respond::bad_request(messages::unique("Họ và tên")));
    }
    if User::query()
        .filter(User::username.eq(username) & User::id.ne(id))
        .count()
        .await?
        > 0
    {
        return Ok(respond::bad_request(messages::unique("Tài khoản")));
    }

    let target_is_admin = target.has_role("admin").await?;
    laravel::model::update!(target { name: name.to_string() }).await?;
    if !target_is_admin {
        laravel::model::update!(target {
            username: username.to_string()
        })
        .await?;
    }
    if let Some(password) = validate::as_str(&body, "password")
        && !password.is_empty()
    {
        laravel::model::update!(target {
            password: password.to_string()
        })
        .await?;
    }

    Ok(respond::ok_msg(
        messages::updated("Người dùng"),
        json!({ "user": serialize::user_json(&target) }),
    ))
}

/// POST /api/v1/admin/delete-user — can quyen `users.manage`; khong duoc xoa admin.
pub async fn delete_user(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    if !sys::allows(admin.id, sys::USERS_MANAGE).await? {
        return Ok(respond::forbidden(messages::permission_denied()));
    }
    let body = validate::body(&request).await;
    let Some(id) = required_id(&body) else {
        return Ok(respond::bad_request(messages::required("ID")));
    };
    let Some(target) = User::find(id).await? else {
        return Ok(respond::bad_request(messages::not_found("Người dùng")));
    };
    if !sys::may_manage_account(admin.id, id).await? {
        return Ok(respond::forbidden(messages::protected_account()));
    }
    if target.has_role("admin").await? {
        return Ok(respond::bad_request(messages::cannot_delete("Admin")));
    }
    // Req 14.2: file trong shared drive khong bi cascade xoa theo user.
    match crate::services::shared_drives::SharedDriveService::detach_user(target.id).await {
        Ok(()) => {}
        Err(crate::services::shared_drives::DriveError::Db(err)) => return Err(err),
        Err(_) => return Ok(respond::bad_request(messages::cannot_delete("Người dùng"))),
    }
    let value = serialize::user_json(&target);
    // File cua user bi xoa theo (FK cascade): xoa media thumbnail cung transaction.
    laravel::db::transaction(async |_tx| {
        let file_ids: Vec<u64> = File::query()
            .filter(File::user_id.eq(target.id))
            .get()
            .await?
            .into_iter()
            .map(|file| file.id)
            .collect();
        crate::services::thumbnails::ThumbnailService::forget_media(&file_ids).await?;
        target.clone().delete().await?;
        Ok(())
    })
    .await?;
    Ok(respond::ok_msg(
        messages::deleted("Người dùng"),
        json!({ "user": value }),
    ))
}

/// POST /api/v1/file/search — tim file + folder theo ten. Admin tim toan cuc;
/// non-admin chi trong folder co quyen `read` (kem so sanh khong dau cho
/// ten folder). `is_trashed` -> chi tim trong trash.
///
/// Tham so tuy chon (Req 13.1-13.3), tat ca ket hop bang AND:
/// - `type`: chuoi hoac mang trong `document|image|video|audio|file|link|folder`.
/// - `date_from`, `date_to`: `YYYY-MM-DD` hoac RFC 3339, loc theo `updated_at`.
/// - `owner_id` (so) hoac `owner` (username): chu file (folder khong co chu).
/// - `content` (bool): them file txt/md/csv/pdf/docx/xlsx/pptx co noi dung khop `name` khi
///   `SEARCH_CONTENT_INDEX=true`.\n///\n/// Shape response khong doi: `{ files, folders }`.
pub async fn search_file(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let name = validate::as_str(&body, "name").unwrap_or("");
    let is_trashed = validate::as_bool(&body, "is_trashed").unwrap_or(false);
    let with_content = validate::as_bool(&body, "content").unwrap_or(false);
    let is_admin = user.has_role("admin").await?;

    let mut filters = match SearchFilters::from_body(&body) {
        Ok(filters) => filters,
        Err(err) => return Ok(respond::bad_request(messages::invalid_type(err.0, "giá trị hợp lệ"))),
    };
    if filters.owner_id.is_none()
        && let Some(username) = validate::as_str(&body, "owner").filter(|s| !s.trim().is_empty())
    {
        // Username khong ton tai -> khong co ket qua (id khong the khop).
        filters.owner_id = Some(
            match User::query().filter(User::username.eq(username.trim())).first().await? {
                Some(owner) => owner.id,
                None => 0,
            },
        );
    }

    let mut files: Vec<File> = Vec::new();
    let mut folders: Vec<Folder> = Vec::new();
    let mut seen_file_ids: Vec<u64> = Vec::new();
    let mut seen_folder_ids: Vec<u64> = Vec::new();

    if is_admin {
        let found = if is_trashed {
            File::query()
                .filter(File::deleted_at.is_not_null() & (File::name.contains(name) | File::path.contains(name)))
                .order_by(File::id)
                .get()
                .await?
        } else {
            File::query()
                .filter(File::deleted_at.is_null() & (File::name.contains(name) | File::path.contains(name)))
                .order_by(File::id)
                .get()
                .await?
        };
        for file in found {
            seen_file_ids.push(file.id);
            files.push(file);
        }
        let found = if is_trashed {
            Folder::query()
                .filter(Folder::deleted_at.is_not_null() & Folder::name.contains(name))
                .order_by(Folder::id)
                .get()
                .await?
        } else {
            Folder::query()
                .filter(Folder::deleted_at.is_null() & Folder::name.contains(name))
                .order_by(Folder::id)
                .get()
                .await?
        };
        folders.extend(found);
    } else {
        let mut readable: Vec<u64> = access_grants::folder_relations(user.id).await?.into_keys().collect();
        readable.sort_unstable();
        let wanted = accents::search_key(name);
        for folder_id in readable {
            let folder = if is_trashed {
                Folder::find_with_trashed(folder_id).await?
            } else {
                Folder::find_alive(folder_id).await?
            };
            let Some(folder) = folder else { continue };
            if !folder.permission.contains("read") && !is_admin {
                // Goc check chuoi CSV `permission` cua folder co chua 'read'.
                continue;
            }
            let found = if is_trashed {
                File::query()
                    .filter(
                        File::deleted_at.is_not_null()
                            & File::folder_id.eq(folder_id)
                            & (File::name.contains(name) | File::path.contains(name)),
                    )
                    .order_by(File::id)
                    .get()
                    .await?
            } else {
                File::query()
                    .filter(
                        File::deleted_at.is_null()
                            & File::folder_id.eq(folder_id)
                            & (File::name.contains(name) | File::path.contains(name)),
                    )
                    .order_by(File::id)
                    .get()
                    .await?
            };
            for file in found {
                if !seen_file_ids.contains(&file.id) {
                    seen_file_ids.push(file.id);
                    files.push(file);
                }
            }
            if accents::search_key(&folder.name).contains(&wanted)
                && !seen_folder_ids.contains(&folder.id)
                && (!is_trashed || folder.is_trashed())
            {
                seen_folder_ids.push(folder.id);
                folders.push(folder);
            }
        }
        // Tep duoc chia se thang nam trong thu muc user khong vao duoc.
        let shared: Vec<u64> = access_grants::file_relations(user.id).await?.into_keys().collect();
        if !shared.is_empty() && !is_trashed {
            let found = File::query()
                .filter(
                    File::deleted_at.is_null()
                        & File::id.is_in(&shared)
                        & (File::name.contains(name) | File::path.contains(name)),
                )
                .order_by(File::id)
                .get()
                .await?;
            for file in found {
                if !seen_file_ids.contains(&file.id) {
                    seen_file_ids.push(file.id);
                    files.push(file);
                }
            }
        }
    }

    // Khop noi dung (Req 13.3): file co chi muc noi dung chua `name`, trong
    // pham vi user doc duoc. Chi chay khi chi muc bat va client yeu cau.
    if with_content && !name.trim().is_empty() {
        let mut ids = ContentIndex::matching_file_ids(name).await?;
        ids.sort_unstable();
        for id in ids {
            if seen_file_ids.contains(&id) {
                continue;
            }
            let Some(file) = File::find_with_trashed(id).await? else {
                continue;
            };
            if file.is_trashed() != is_trashed {
                continue;
            }
            if !is_admin && !file.file_permissions(&user).await?.read {
                continue;
            }
            seen_file_ids.push(id);
            files.push(file);
        }
        files.sort_by_key(|f| f.id);
    }

    if !filters.is_empty() {
        files.retain(|f| filters.matches_file(f));
        folders.retain(|f| filters.matches_folder(f));
    }

    let mut files_json: Vec<Value> = Vec::new();
    for file in &files {
        let perms = file.file_permissions(&user).await?;
        let upload_by = file.upload_by_name().await?;
        files_json.push(serialize::file_json(file, &perms, &upload_by));
    }
    let mut folders_json: Vec<Value> = Vec::new();
    for folder in &folders {
        let perms = folder.folder_permission(&user).await?;
        folders_json.push(serialize::folder_json(folder, &perms));
    }

    Ok(respond::ok(json!({
        "files": files_json,
        "folders": folders_json,
    })))
}
