use laravel::config::Section;
use laravel::time::ExactDuration;

/// JWT (HS256) — config goc `config/jwt.php`
/// (`php-open-source-saver/jwt-auth` ^2.3) port sang Rust.
///
/// - `JWT_SECRET`: BAT BUOC, >= 32 byte. Thieu/blank -> app khong boot
///   (framework chan o muc section `required`). Khong fallback, khong
///   tu sinh.
/// - `JWT_TTL` (phut, mac dinh 1440 = 1 ngay): access TTL. `expires_in`
///   tra ve = TTL * 60 giay = 86.400.
/// - `JWT_REFRESH_TTL` (phut, mac dinh 20160 = 14 ngay): moc tuyet doi cua
///   refresh token tinh tu luc login (khong truot khi xoay vong — xem
///   `.bangiao/ke-hoach-2token.md` §3.3).
/// - Algo HS256 co dinh trong code; khong doc `JWT_ALGO` (xem
///   `.bangiao/thay-doi-jwt.md` §8.5).
/// - `iss` co dinh `"laranas"` (const trong `services::jwt`).
#[derive(Debug, Clone, Section)]
pub struct JwtConfig {
    #[env("JWT_SECRET", required)]
    pub secret: String,

    #[env("JWT_TTL", minutes, default = 1440)]
    pub ttl: ExactDuration,

    #[env("JWT_REFRESH_TTL", minutes, default = 20160)]
    pub refresh_ttl: ExactDuration,
}
