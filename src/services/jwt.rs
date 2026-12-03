use std::time::{SystemTime, UNIX_EPOCH};

use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use laravel::db::{self, col, values};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::config::JwtConfig;
use crate::http::serialize;
use crate::models::{JwtBlacklist, User};

/// `iss` co dinh — goc jwt-auth lay URL app, ban nay khong co token PHP
/// cu nao can tuong thich nen dung ten app (xem `.bangiao/thay-doi-jwt.md` §8.3).
pub const ISSUER: &str = "laranas";

/// Do dai secret toi thieu: 32 byte (256-bit, chuan HS256). Factory cua
/// guard kiem tra o lan dau resolve (xem `http::guards`).
pub const MIN_SECRET_LEN: usize = 32;

/// Claims JWT — du 6 claim bat buoc cua goc (`iss, iat, exp, nbf, sub,
/// jti`). Khong co `prv` (chi 1 model User), khong claim tu che mang
/// quyen (quyen luon tra DB).
///
/// `sub` la String (id user dang so): RFC 7519 dinh nghia `sub` la
/// String, va `jsonwebtoken` 12 bat buoc `sub` parse duoc thanh String
/// trong buoc validate — de so (vd `1`) se loi `MissingRequiredClaim`
/// du claim co mat (da gap that khi smoke: Bearer hop le van 401).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JwtClaims {
    pub iss: String,
    pub sub: String,
    pub iat: u64,
    pub exp: u64,
    pub nbf: u64,
    pub jti: String,
}

/// Giay epoch hien tai (UTC). Dung `SystemTime` thay vi dong ho cua
/// framework de khong phu thuoc kieu `ZonedDateTime`/`Timestamp`.
pub fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// `Validation` theo dung goc: leeway 0, yeu cau du 6 claim, `iss =
/// "laranas"`. Luu y: `jsonwebtoken` 12 chi xet `exp/nbf/aud/iss/sub`
/// trong `required_spec_claims` — `iat`/`jti` trong danh sach bi bo qua,
/// nhung su hien dien cua chung van duoc ep buoc vi `JwtClaims` khai cac
/// field do khong phai `Option` (thieu -> decode loi deserialize).
fn validation(validate_exp: bool, validate_nbf: bool) -> Validation {
    let mut validation = Validation::new(Algorithm::HS256);
    validation.leeway = 0;
    validation.validate_exp = validate_exp;
    validation.validate_nbf = validate_nbf;
    validation.set_issuer(&[ISSUER]);
    validation.set_required_spec_claims(&["iss", "iat", "exp", "nbf", "sub", "jti"]);
    validation
}

fn encoding_key(config: &JwtConfig) -> laravel::Result<EncodingKey> {
    check_secret_len(config)?;
    EncodingKey::from_secret(config.secret.as_bytes()).map_err(|_| laravel::Error::msg("Không tạo được mã token."))
}

fn decoding_key(config: &JwtConfig) -> laravel::Result<DecodingKey> {
    check_secret_len(config)?;
    DecodingKey::from_secret(config.secret.as_bytes()).map_err(|_| laravel::Error::msg("Không tạo được mã token."))
}

/// Secret ngan hon 32 byte -> loi o lan dau dung JWT (login/refresh/
/// logout/guard). Factory cua guard cung kiem tra (xem `http::guards`)
/// nhung handler login/refresh/logout khong resolve guard nen can kiem
/// tra o day nua — neu khong secret ngan van cap token duoc qua login.
fn check_secret_len(config: &JwtConfig) -> laravel::Result<()> {
    if config.secret.len() < MIN_SECRET_LEN {
        return Err(laravel::Error::msg("JWT_SECRET phải có ít nhất 32 ký tự."));
    }
    Ok(())
}

/// Cap token moi cho user. `iat_override = Some(iat goc)` chi dung khi
/// refresh (giu nguyen `iat` goc de cua so 14 ngay khong truot — xem
/// ke-hoach-jwt §3.3); login/register de `None` (lay `iat = now`).
/// `exp = now + JWT_TTL`, `nbf = now`, `jti` uuid v4 moi moi lan.
pub fn issue_token(config: &JwtConfig, user: &User, iat_override: Option<u64>) -> laravel::Result<String> {
    let now = now_epoch();
    let claims = JwtClaims {
        iss: ISSUER.to_string(),
        sub: user.id.to_string(),
        iat: iat_override.unwrap_or(now),
        exp: now + config.ttl.as_secs(),
        nbf: now,
        jti: uuid::Uuid::new_v4().to_string(),
    };
    let key = encoding_key(config)?;
    encode(&Header::new(Algorithm::HS256), &claims, &key).map_err(|_| laravel::Error::msg("Không tạo được mã token."))
}

/// Decode + verify token. `validate_exp = false` chi dung cho refresh va
/// logout (token co the da het `exp`); moi noi khac de `true`.
/// Tra `None` khi chu ky sai / thieu claim / sai `iss` / het han (neu
/// validate) — khong lo ly do chi tiet ra ngoai (tranh oracle).
pub fn decode_token(config: &JwtConfig, token: &str, validate_exp: bool) -> Option<JwtClaims> {
    let key = decoding_key(config).ok()?;
    let validation = validation(validate_exp, validate_exp);
    decode::<JwtClaims>(token, &key, &validation)
        .ok()
        .map(|data| data.claims)
}

/// Moc het cua so refresh cua mot token: `iat + JWT_REFRESH_TTL`.
/// Cung la `expires_at` cua row blacklist (sau moc nay token cu khong
/// dung duoc o dau nua).
pub fn refresh_window_end(config: &JwtConfig, claims: &JwtClaims) -> u64 {
    claims.iat + config.refresh_ttl.as_secs()
}

/// Id user tu claim `sub` (String dang so). Token khong do app cap
/// (vd `sub` khong parse duoc so) -> `None` -> coi nhu khong xac thuc
/// duoc, khong dung `unwrap`.
pub fn subject_user_id(claims: &JwtClaims) -> Option<i64> {
    claims.sub.parse().ok()
}

/// `true` khi `jti` da nam trong blacklist.
pub async fn is_blacklisted(jti: &str) -> laravel::Result<bool> {
    Ok(JwtBlacklist::query().filter(JwtBlacklist::jti.eq(jti)).count().await? > 0)
}

/// Thu hoi mot `jti` (logout hoac refresh). Idempotent: `jti` da co thi
/// khong ghi trung (cot unique). Moi lan insert thi xoa luon cac row da
/// `expires_at < now` (lazy cleanup, khong can scheduler rieng).
pub async fn blacklist_jti(jti: &str, user_id: i64, expires_at_epoch: u64) -> laravel::Result<()> {
    let now_epoch = now_epoch();
    let now_ts =
        Timestamp::from_second(now_epoch as i64).map_err(|_| laravel::Error::msg("Không tạo được mã token."))?;
    db::table("jwt_blacklist")
        .filter(col("expires_at").lt(now_ts))
        .delete()
        .await?;
    if is_blacklisted(jti).await? {
        return Ok(());
    }
    let expires_at =
        Timestamp::from_second(expires_at_epoch as i64).map_err(|_| laravel::Error::msg("Không tạo được mã token."))?;
    // `db::table().insert()` KHONG tu set timestamps — truyen tay
    // (bai hoc `.bangiao/thay-doi.md` §4.13).
    let now: Timestamp = laravel::now().into();
    db::table("jwt_blacklist")
        .insert(values! {
            jti: jti.to_string(),
            user_id: user_id,
            expires_at: expires_at,
            created_at: now,
            updated_at: now,
        })
        .await?;
    Ok(())
}

/// Envelope goc `respondWithToken` (`AuthController.php`): login 200 /
/// register 201 / refresh 200 deu cung shape, `expires_in` = access TTL
/// theo giay.
pub fn respond_with_token(user: &User, token: String, config: &JwtConfig, status: u16) -> Response {
    Json(json!({
        "success": true,
        "access_token": token,
        "token_type": "bearer",
        "expires_in": config.ttl.as_secs(),
        "data": { "user": serialize::user_json(user) },
    }))
    .with_status(status)
}
