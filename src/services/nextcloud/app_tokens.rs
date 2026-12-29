use laravel::model::{create, update};
use laravel::time::{Timestamp, ToSpan};

use super::{random_alphanumeric, sha256_hex, truncate_255};
use crate::models::{AppToken, User};

/// Độ dài app password, bằng Nextcloud (`AppPasswordController`); chỉ gồm
/// `[A-Za-z0-9]` nên không cần encode trong header Basic.
pub const PASSWORD_LEN: usize = 72;
/// Realm của lỗi 401: client hiện nó trong hộp thoại đăng nhập lại.
pub const REALM: &str = "LaraNAS";
/// `last_used_at` ghi nhiều nhất một lần mỗi giờ để không thêm một câu UPDATE
/// cho mỗi request của client.
const TOUCH_INTERVAL_MINUTES: i64 = 60;

pub struct Issued {
    pub token: AppToken,
    /// Giá trị thô, chỉ tồn tại ở lần cấp này.
    pub password: String,
}

pub struct AppTokenService;

impl AppTokenService {
    /// Cấp app password cho `user`; `name` là User-Agent của client.
    pub async fn issue(user: &User, name: &str) -> laravel::Result<Issued> {
        let password = random_alphanumeric(PASSWORD_LEN)?;
        let token: AppToken = create!(AppToken {
            token_hash: sha256_hex(&password),
            login_name: user.username.clone(),
            name: truncate_255(name),
            user_id: user.id,
        })
        .await?;
        Ok(Issued { token, password })
    }

    /// Xác thực cặp `loginName:appPassword` của header Basic. `None` = không hợp lệ.
    pub async fn verify(login_name: &str, password: &str) -> laravel::Result<Option<(User, AppToken)>> {
        // App password luôn đủ 72 ký tự [A-Za-z0-9]: sai dạng là từ chối ngay, không băm.
        if !is_password_shape(password) {
            return Ok(None);
        }
        let Some(token) = AppToken::query()
            .filter(AppToken::token_hash.eq(sha256_hex(password)))
            .first()
            .await?
        else {
            return Ok(None);
        };
        if token.revoked_at.is_some() || token.login_name != login_name {
            return Ok(None);
        }
        let Some(user) = User::find(token.user_id).await? else {
            return Ok(None);
        };
        if user.is_disabled() {
            return Ok(None);
        }
        Ok(Some((user, token)))
    }

    /// Ghi `last_used_at`, nhiều nhất một lần mỗi giờ.
    pub async fn touch(token: &AppToken) -> laravel::Result<()> {
        let now: Timestamp = laravel::now().into();
        if token
            .last_used_at
            .is_some_and(|at| at + TOUCH_INTERVAL_MINUTES.minutes() > now)
        {
            return Ok(());
        }
        update!(AppToken::query().filter(AppToken::id.eq(token.id)) { last_used_at: now }).await?;
        Ok(())
    }

    /// Thu hồi app password; `false` khi nó đã bị thu hồi từ trước.
    pub async fn revoke(token_id: u64) -> laravel::Result<bool> {
        let revoked = update!(AppToken::query()
            .filter(AppToken::id.eq(token_id) & AppToken::revoked_at.is_null()) {
            revoked_at: Some(laravel::now()),
        })
        .await?;
        Ok(revoked > 0)
    }
}

fn is_password_shape(password: &str) -> bool {
    password.len() == PASSWORD_LEN && password.bytes().all(|byte| byte.is_ascii_alphanumeric())
}
