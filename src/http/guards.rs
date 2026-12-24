use laravel::auth::RequestGuard;
use laravel::config::Section;
use laravel::container::singleton;
use laravel::prelude::*;

use crate::config::JwtConfig;
use crate::models::User;
use crate::services::{jwt, messages};

/// Ly do xac thuc that bai o guard — mang ra khoi guard de renderer
/// doi duoc message tung case (vong 401-envelope, ke-hoach-401-envelope
/// §3.1): chi doi shape o tang render thi khong khoi phuc duoc ly do
/// da mat khi guard gop moi loi thanh `None`.
#[derive(Debug, thiserror::Error)]
pub enum AuthFailure {
    /// Khong Bearer + khong session (guest).
    #[error("missing credentials")]
    Missing,
    /// Decode fail (sai chu ky / thieu claim / `iss` sai), `typ` sai,
    /// `jti` blacklist, `sub` hong, user khong con ton tai.
    #[error("invalid credentials")]
    Invalid,
    /// Access token het `exp`.
    #[error("token expired")]
    Expired,
}

impl AuthFailure {
    /// Message tieng Viet cho envelope — dung dung chuoi da co, khong
    /// tao chuoi moi (Q1 vong 401-envelope: case Missing dung
    /// `credentials()`, nhat quan voi refresh buoc 1 va logout guest).
    pub fn message(&self) -> String {
        match self {
            AuthFailure::Missing | AuthFailure::Invalid => messages::credentials(),
            AuthFailure::Expired => messages::token_expired(),
        }
    }
}

/// Dual auth session OR Bearer cho `/api/v1/*` (ke-hoach-jwt §3.5).
///
/// `Authenticate::via` la doc quyen: guard tra `Err` -> 401 ngay (loi
/// `AuthFailure`, render thanh envelope `{success:false, message:...}`
/// tren `/api/v1/*` boi renderer o `src/app.rs`), KHONG fallback sang
/// middleware khac — vi vay logic OR phai nam TRONG MOT guard duy nhat
/// nay (khong stack 2 middleware):
///
/// 1. Co header `Authorization: Bearer <token>` -> CHI di duong JWT:
///    verify chu ky + `iss` + du 6 claim + leeway 0 + `jti` khong
///    blacklist + user con ton tai. Bat ky loi xac thuc nao ->
///    `Err(AuthFailure)` (-> 401), KHONG fallback session (token sai
///    ma lang le dung session se che loi client + gay nham lan xac
///    thuc). Rieng het `exp` duoc tach thanh `Expired` (decode voi
///    `validate_exp = false` roi kiem tra `exp` bang tay, giong
///    handler refresh) de message khac voi sai chu ky.
/// 2. Khong co Bearer -> fallback session: `request.user::<User>().await`
///    (tra user session hoac `Err(AuthFailure::Missing)` -> 401). An
///    toan vi `Auth::user()` chi load tu session hoac dung preset —
///    khong goi lai request guard nen khong de quy.
/// 3. `Err` co 2 loai — `AuthFailure` 401 (loi xac thuc) va loi DB 500:
///    chi nhanh xac thuc moi map sang `AuthFailure`; loi DB (khong tra
///    duoc user/blacklist) van di duong `?` nhu cu, khong bien thanh
///    401.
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

    async fn user(&self, request: &mut Request) -> laravel::Result<Option<User>> {
        let Some(token) = request.bearer_token() else {
            // Khong co Bearer -> fallback session; session cung khong
            // co thi la guest -> 401 `Missing`.
            return match request.user::<User>().await? {
                Some(user) if user.is_disabled() => Err(laravel::Error::new(401, AuthFailure::Invalid)),
                Some(user) => Ok(Some(user)),
                None => Err(laravel::Error::new(401, AuthFailure::Missing)),
            };
        };

        // Decode voi `validate_exp = false` de phan biet "het han" voi
        // "sai chu ky" o buoc sau (van verify chu ky + `iss` + du claim,
        // giong handler refresh); decode fail -> 401 `Invalid`.
        let Some(claims) = jwt::decode_token(&self.config, token, false) else {
            return Err(laravel::Error::new(401, AuthFailure::Invalid));
        };
        // Het `exp` -> 401 `Expired` (message rieng), truoc khi kiem tra
        // `typ` — mirror thu tu refresh (het han = buoc 4, truoc tra DB).
        if claims.exp <= jwt::now_epoch() {
            return Err(laravel::Error::new(401, AuthFailure::Expired));
        }
        // Guard chi chap nhan access token — refresh token dua vao day
        // -> 401 (vong 2-token, ke-hoach-2token §3.6).
        if claims.typ != jwt::TOKEN_TYPE_ACCESS {
            return Err(laravel::Error::new(401, AuthFailure::Invalid));
        }
        if jwt::is_blacklisted(&claims.jti).await? {
            return Err(laravel::Error::new(401, AuthFailure::Invalid));
        }
        let Some(user_id) = jwt::subject_user_id(&claims) else {
            return Err(laravel::Error::new(401, AuthFailure::Invalid));
        };
        let user = User::find(user_id).await?;
        match user {
            // Tai khoan bi khoa: access token con han cung khong dung duoc nua.
            Some(user) if user.is_disabled() => Err(laravel::Error::new(401, AuthFailure::Invalid)),
            Some(user) => Ok(Some(user)),
            None => Err(laravel::Error::new(401, AuthFailure::Invalid)),
        }
    }
}
