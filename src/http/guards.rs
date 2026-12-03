use laravel::auth::RequestGuard;
use laravel::config::Section;
use laravel::container::singleton;
use laravel::prelude::*;

use crate::config::JwtConfig;
use crate::models::User;
use crate::services::jwt;

/// Dual auth session OR Bearer cho `/api/*` (ke-hoach-jwt §3.5).
///
/// `Authenticate::via` la doc quyen: guard tra `None` -> 401 ngay, KHONG
/// fallback sang middleware khac — vi vay logic OR phai nam TRONG MOT
/// guard duy nhat nay (khong stack 2 middleware):
///
/// 1. Co header `Authorization: Bearer <token>` -> CHI di duong JWT:
///    verify chu ky + `iss` + `exp` + `nbf` + du 6 claim + leeway 0 +
///    `jti` khong blacklist + user con ton tai. Bat ky loi nao -> `None`
///    (-> 401), KHONG fallback session (token sai ma lang le dung session
///    se che loi client + gay nham lan xac thuc).
/// 2. Khong co Bearer -> fallback session: `request.user::<User>().await`
///    (tra user session hoac `None` -> 401). An toan vi `Auth::user()`
///    chi load tu session hoac dung preset — khong goi lai request guard
///    nen khong de quy.
/// 3. Loi DB (khong tra duoc user/blacklist) -> `Err` (-> 500), khong
///    bien thanh 401.
///
/// User JWT duoc chen lam preset giong het user session nen toan bo
/// handler hien tai (`Authenticated<User>`, `Auth<User>`,
/// `request.user()`, `RequireAdmin`) khong doi. Trang web
/// (`src/routes/web.rs`) giu nguyen `Authenticate` (session-only).
pub struct JwtAuth {
    config: JwtConfig,
}

/// Factory singleton: kiem tra `JWT_SECRET` >= 32 byte o lan dau resolve
/// (ngan hon -> loi ro rang; xem ke-hoach-jwt §3.1). Thieu bien thi
/// section `required` da chan tu luc boot.
#[singleton]
async fn jwt_auth(config: Section<JwtConfig>) -> laravel::Result<JwtAuth> {
    if config.secret.len() < jwt::MIN_SECRET_LEN {
        return Err(laravel::Error::msg("JWT_SECRET phải có ít nhất 32 ký tự."));
    }
    Ok(JwtAuth {
        config: (*config).clone(),
    })
}

impl RequestGuard for JwtAuth {
    type User = User;

    async fn user(&self, request: &Request) -> laravel::Result<Option<User>> {
        let Some(token) = request.bearer_token() else {
            // Khong co Bearer -> fallback session.
            return request.user::<User>().await;
        };

        let Some(claims) = jwt::decode_token(&self.config, token, true) else {
            return Ok(None);
        };
        if jwt::is_blacklisted(&claims.jti).await? {
            return Ok(None);
        }
        let Some(user_id) = jwt::subject_user_id(&claims) else {
            return Ok(None);
        };
        let user = User::find(user_id).await?;
        Ok(user)
    }
}
