use laravel::db;
use laravel::model::{create, update};
use laravel::time::{Timestamp, ToSpan};

use super::app_tokens::AppTokenService;
use super::{random_alphanumeric, sha256_hex, truncate_255};
use crate::config::NextcloudConfig;
use crate::models::{LoginFlowToken, User};

/// Độ dài hai token của luồng, bằng Nextcloud (`ClientFlowLoginV2Controller`).
pub const TOKEN_LEN: usize = 128;

pub const STATUS_PENDING: &str = "pending";
pub const STATUS_GRANTED: &str = "granted";
pub const STATUS_DECLINED: &str = "declined";
pub const STATUS_CONSUMED: &str = "consumed";

pub struct Started {
    /// Giả trị thô client gửi khi poll; DB chỉ giữ hash của nó.
    pub poll_token: String,
    /// Giá trị thô trong URL trình duyệt mở.
    pub login_token: String,
}

/// Bản ghi nhận về sau khi người dùng đồng ý — app password chỉ tồn tại ở đây.
pub struct Credentials {
    pub server: String,
    pub login_name: String,
    pub app_password: String,
}

pub struct LoginFlowService;

impl LoginFlowService {
    /// Mở một luồng; `client_name` là User-Agent của client.
    pub async fn start(client_name: &str, client_ip: Option<String>) -> laravel::Result<Started> {
        let poll_token = random_alphanumeric(TOKEN_LEN)?;
        let login_token = random_alphanumeric(TOKEN_LEN)?;
        create!(LoginFlowToken {
            poll_token_hash: sha256_hex(&poll_token),
            login_token_hash: sha256_hex(&login_token),
            client_name: truncate_255(client_name),
            client_ip,
            status: STATUS_PENDING.to_string(),
            user_id: None,
        })
        .await?;
        Ok(Started {
            poll_token,
            login_token,
        })
    }

    /// Luồng đang chờ duyệt có `login_token` này và chưa hết hạn.
    pub async fn pending_by_login_token(
        login_token: &str,
        ttl_minutes: i64,
    ) -> laravel::Result<Option<LoginFlowToken>> {
        let Some(flow) = LoginFlowToken::query()
            .filter(LoginFlowToken::login_token_hash.eq(sha256_hex(login_token)))
            .first()
            .await?
        else {
            return Ok(None);
        };
        Ok((flow.status == STATUS_PENDING && is_live(&flow, ttl_minutes)).then_some(flow))
    }

    /// Ghi nhận người dùng `user` đồng ý. `false` khi luồng không còn chờ duyệt
    /// (đã từ chối, đã duyệt lần khác hoặc đã hết hạn).
    pub async fn grant(flow: &LoginFlowToken, user: &User, ttl_minutes: i64) -> laravel::Result<bool> {
        if !is_live(flow, ttl_minutes) {
            return Ok(false);
        }
        let granted = update!(LoginFlowToken::query()
            .filter(LoginFlowToken::id.eq(flow.id) & LoginFlowToken::status.eq(STATUS_PENDING)) {
            status: STATUS_GRANTED.to_string(),
            user_id: Some(user.id),
        })
        .await?;
        Ok(granted > 0)
    }

    /// Người dùng từ chối trên trình duyệt. `false` khi luồng không còn chờ duyệt.
    pub async fn decline(flow: &LoginFlowToken) -> laravel::Result<bool> {
        let declined = update!(LoginFlowToken::query()
            .filter(LoginFlowToken::id.eq(flow.id) & LoginFlowToken::status.eq(STATUS_PENDING)) {
            status: STATUS_DECLINED.to_string(),
        })
        .await?;
        Ok(declined > 0)
    }

    /// Trả credentials đúng một lần: dòng chuyển sang `consumed` trong cùng một
    /// transaction với lần cấp, nên hai request poll song song chỉ một bên nhận
    /// được và không có luồng nào bị tiêu hụt mà chưa cấp.
    pub async fn poll(poll_token: &str, server: &str) -> laravel::Result<Option<Credentials>> {
        let Some(flow) = LoginFlowToken::query()
            .filter(LoginFlowToken::poll_token_hash.eq(sha256_hex(poll_token)))
            .first()
            .await?
        else {
            return Ok(None);
        };
        let ttl_minutes = NextcloudConfig::current().login_flow_ttl_minutes;
        if flow.status != STATUS_GRANTED || !is_live(&flow, ttl_minutes) {
            return Ok(None);
        }
        db::transaction(async |_tx| {
            let consumed = update!(LoginFlowToken::query()
                .filter(LoginFlowToken::id.eq(flow.id) & LoginFlowToken::status.eq(STATUS_GRANTED)) {
                status: STATUS_CONSUMED.to_string(),
            })
            .await?
                > 0;
            if !consumed {
                return Ok(None);
            }
            let Some(user) = User::find(flow.user_id.unwrap_or(0)).await? else {
                return Ok(None);
            };
            if user.is_disabled() {
                return Ok(None);
            }
            let issued = AppTokenService::issue(&user, &flow.client_name).await?;
            Ok(Some(Credentials {
                server: server.to_string(),
                login_name: issued.token.login_name,
                app_password: issued.password,
            }))
        })
        .await
    }

    /// Xóa mọi luồng cũ hơn thời gian sống. Trả số dòng đã xóa.
    pub async fn purge_expired(ttl_minutes: i64) -> laravel::Result<u64> {
        let now: Timestamp = laravel::now().into();
        let cutoff = now
            .checked_sub(ttl_minutes.max(0).minutes())
            .map_err(|err| laravel::Error::msg(format!("cannot compute login flow cutoff: {err}")))?;
        db::table("login_flow_tokens")
            .filter(db::col("created_at").lt(cutoff))
            .delete()
            .await
    }
}

/// Luồng còn hiệu lực tại thời điểm hiện tại.
fn is_live(flow: &LoginFlowToken, ttl_minutes: i64) -> bool {
    flow.created_at
        .checked_add(ttl_minutes.max(0).minutes())
        .is_ok_and(|deadline| deadline > Timestamp::from(laravel::now()))
}
