use std::time::{SystemTime, UNIX_EPOCH};

use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use laravel::db::{self, col, values};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::config::JwtConfig;
use crate::http::serialize;
use crate::models::{JwtBlacklist, RefreshToken, User};
use crate::services::role_policy::GlobalRole;

/// `iss` co dinh — goc jwt-auth lay URL app, ban nay khong co token PHP
/// cu nao can tuong thich nen dung ten app (xem `.bangiao/thay-doi-jwt.md` §8.3).
pub const ISSUER: &str = "laranas";

/// Do dai secret toi thieu: 32 byte (256-bit, chuan HS256). Factory cua
/// guard kiem tra o lan dau resolve (xem `http::guards`).
pub const MIN_SECRET_LEN: usize = 32;

/// Loai token (claim `typ`): `"access"` | `"refresh"`. `typ` la ten claim
/// chuan, tranh phai `#[serde(rename)]` vi `type` la tu khoa Rust.
pub const TOKEN_TYPE_ACCESS: &str = "access";
pub const TOKEN_TYPE_REFRESH: &str = "refresh";

/// Claims JWT — 6 claim bat buoc cua goc (`iss, iat, exp, nbf, sub,
/// jti`) + 2 claim vong 2-token (`typ`, `sid`).
///
/// `typ`/`sid` la field bat buoc (khong `Option`): token vong JWT cu
/// (khong co 2 claim nay) decode fail -> 401 — token cu bi vo hieu ngay
/// khi deploy (chua co user production nao, chap nhan duoc; xem
/// ke-hoach-2token §3.1). `sid` la session/family id, uuid v4 — CUNG
/// MOT sid cho cap access+refresh phat hanh cung luc, GIU NGUYEN qua
/// moi lan xoay vong.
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
    pub typ: String,
    pub sid: String,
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
/// `typ`/`sid` cung duoc ep buoc theo cach nay.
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

/// Cap 1 token voi loai + sid + `exp` chi dinh (`iat = nbf = now`, `now` do caller truyen
/// de `exp - iat` khong lech khi giay chuyen giua 2 lan doc dong ho,
/// `jti` uuid v4 moi moi lan). Ham thap nhat, dung chung cho ca 2 loai.
pub fn issue_token(
    config: &JwtConfig,
    user: &User,
    typ: &str,
    sid: &str,
    now: u64,
    exp_epoch: u64,
) -> laravel::Result<String> {
    let claims = JwtClaims {
        iss: ISSUER.to_string(),
        sub: user.id.to_string(),
        iat: now,
        exp: exp_epoch,
        nbf: now,
        jti: uuid::Uuid::new_v4().to_string(),
        typ: typ.to_string(),
        sid: sid.to_string(),
    };
    let key = encoding_key(config)?;
    encode(&Header::new(Algorithm::HS256), &claims, &key).map_err(|_| laravel::Error::msg("Không tạo được mã token."))
}

/// Cap cap token cho login/register: sinh `sid` uuid moi, access
/// (`exp = now + JWT_TTL`), refresh (`exp = now + JWT_REFRESH_TTL`).
/// Tra `(access, refresh, sid)`. Caller phai luu refresh row ngay sau
/// khi cap (xem `store_refresh_token`).
pub fn issue_pair(config: &JwtConfig, user: &User) -> laravel::Result<(String, String, String)> {
    let now = now_epoch();
    let sid = uuid::Uuid::new_v4().to_string();
    let access = issue_token(config, user, TOKEN_TYPE_ACCESS, &sid, now, now + config.ttl.as_secs())?;
    let refresh = issue_token(
        config,
        user,
        TOKEN_TYPE_REFRESH,
        &sid,
        now,
        now + config.refresh_ttl.as_secs(),
    )?;
    Ok((access, refresh, sid))
}

/// Cap cap moi khi refresh: access moi (`exp = now + JWT_TTL`), refresh
/// moi GIU NGUYEN moc tuyet doi `refresh_expires_at` (login + 14 ngay,
/// khong truot — xem ke-hoach-2token §3.3), cung `sid`.
pub fn issue_rotated_pair(
    config: &JwtConfig,
    user: &User,
    sid: &str,
    refresh_expires_at: u64,
) -> laravel::Result<(String, String)> {
    let now = now_epoch();
    let access = issue_token(config, user, TOKEN_TYPE_ACCESS, sid, now, now + config.ttl.as_secs())?;
    let refresh = issue_token(config, user, TOKEN_TYPE_REFRESH, sid, now, refresh_expires_at)?;
    Ok((access, refresh))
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

/// Id user tu claim `sub` (String dang so). Token khong do app cap
/// (vd `sub` khong parse duoc so) -> `None` -> coi nhu khong xac thuc
/// duoc, khong dung `unwrap`.
pub fn subject_user_id(claims: &JwtClaims) -> Option<u64> {
    claims.sub.parse().ok()
}

/// SHA-256 hex (64 ky tu) cua mot chuoi — dung de hash `jti` refresh
/// token truoc khi luu DB (khong luu token tho / `jti` tho).
pub fn sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hex::encode(hasher.finalize())
}

/// `true` khi `jti` da nam trong blacklist.
pub async fn is_blacklisted(jti: &str) -> laravel::Result<bool> {
    Ok(JwtBlacklist::query().filter(JwtBlacklist::jti.eq(jti)).count().await? > 0)
}

/// Thu hoi mot `jti` access token (logout). Idempotent: `jti` da co thi
/// khong ghi trung (cot unique). Moi lan insert thi xoa luon cac row da
/// `expires_at < now` (lazy cleanup, khong can scheduler rieng).
/// `expires_at` = `exp` cua access token: sau `exp` no chet o moi noi
/// (access token khong bao gio refresh duoc nua) nen row co the xoa
/// an toan.
pub async fn blacklist_jti(jti: &str, user_id: u64, expires_at_epoch: u64) -> laravel::Result<()> {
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

/// Luu row refresh token vua cap (`jti_hash` = SHA-256 hex cua `jti`,
/// `expires_at` = moc tuyet doi). Moi lan insert thi xoa luon cac row
/// da `expires_at < now` (lazy cleanup, cung mau `blacklist_jti`).
pub async fn store_refresh_token(
    jti_hash: &str,
    user_id: u64,
    sid: &str,
    expires_at_epoch: u64,
) -> laravel::Result<()> {
    let now_epoch = now_epoch();
    let now_ts =
        Timestamp::from_second(now_epoch as i64).map_err(|_| laravel::Error::msg("Không tạo được mã token."))?;
    db::table("refresh_tokens")
        .filter(col("expires_at").lt(now_ts))
        .delete()
        .await?;
    let expires_at =
        Timestamp::from_second(expires_at_epoch as i64).map_err(|_| laravel::Error::msg("Không tạo được mã token."))?;
    let now: Timestamp = laravel::now().into();
    db::table("refresh_tokens")
        .insert(values! {
            jti_hash: jti_hash.to_string(),
            user_id: user_id,
            sid: sid.to_string(),
            expires_at: expires_at,
            revoked_at: None::<Timestamp>,
            created_at: now,
            updated_at: now,
        })
        .await?;
    Ok(())
}

/// Tim row refresh token theo `jti_hash`. `None` = token chua tung duoc
/// he thong cap (vd token tu ky dung secret).
pub async fn find_refresh_token_by_jti_hash(jti_hash: &str) -> laravel::Result<Option<RefreshToken>> {
    RefreshToken::query()
        .filter(RefreshToken::jti_hash.eq(jti_hash))
        .first()
        .await
}

/// Thu hoi 1 refresh token theo `jti_hash` (xoay vong / logout bang
/// refresh token). Idempotent: ghi lai `revoked_at` tren row da thu hoi
/// cung khong sao.
pub async fn revoke_refresh_token(jti_hash: &str) -> laravel::Result<()> {
    let now: Timestamp = laravel::now().into();
    db::table("refresh_tokens")
        .filter(col("jti_hash").eq(jti_hash))
        .update(values! { revoked_at: now })
        .await?;
    Ok(())
}

/// Thu hoi TOAN BO refresh token cua mot phien (`sid`) cua mot user
/// (logout bang access token / phat hien tai su dung refresh token da
/// thu hoi — reuse detection).
pub async fn revoke_refresh_family(sid: &str, user_id: u64) -> laravel::Result<()> {
    let now: Timestamp = laravel::now().into();
    db::table("refresh_tokens")
        .filter(col("sid").eq(sid) & col("user_id").eq(user_id))
        .update(values! { revoked_at: now })
        .await?;
    Ok(())
}

/// Thu hoi toan bo refresh token cua mot user (phong thu khi logout gap
/// token khong co `sid` hop le).
pub async fn revoke_all_user_refresh_tokens(user_id: u64) -> laravel::Result<()> {
    let now: Timestamp = laravel::now().into();
    db::table("refresh_tokens")
        .filter(col("user_id").eq(user_id))
        .update(values! { revoked_at: now })
        .await?;
    Ok(())
}

/// Envelope cap cap token (`AuthController.php` mo rong 2-token):
/// login 200 / register 201 / refresh 200 deu cung shape,
/// `expires_in` = access TTL theo giay (1440 phut = 86.400).
pub fn respond_with_token_pair(
    user: &User,
    access: String,
    refresh: String,
    config: &JwtConfig,
    role: GlobalRole,
    status: u16,
) -> Response {
    Json(json!({
        "success": true,
        "access_token": access,
        "refresh_token": refresh,
        "token_type": "bearer",
        "role": role.as_str(),
        "expires_in": config.ttl.as_secs(),
        "data": { "user": serialize::user_json(user) },
    }))
    .with_status(status)
}
