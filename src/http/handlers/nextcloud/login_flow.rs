//! Login Flow v2 (docs/spec-nextcloud-compat.md §3.2, NC-2).
//!
//! `init` và `poll` là hai endpoint ẩn danh của client (route không nhóm). Phần trình duyệt
//! — trang đồng ý, `grant`, `decline` — dùng session và CSRF nên đăng ký trong nhóm `web`
//! (`routes/web.rs`), cùng nằm ở đây.

use laravel::http::{Request, Response};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use serde_json::json;

use crate::config::NextcloudConfig;
use crate::http::validate;
use crate::models::{LoginFlowToken, User};
use crate::services::nextcloud::errors::CompatError;
use crate::services::nextcloud::login_flow::{LoginFlowService, STATUS_PENDING};

/// Số luồng một địa chỉ mạng được mở mỗi phút.
const INIT_RATE_PER_MINUTE: u32 = 10;
/// Client poll mỗi 30 giây trong lúc chờ người dùng duyệt.
const POLL_RATE_PER_MINUTE: u32 = 120;
/// Session của trình duyệt giữ id luồng đang duyệt, không giữ token.
const SESSION_FLOW: &str = "nextcloud_login_flow";
/// Chỉ URL dưới tiền tố này mới được nhận làm `?redirect=` của trang đăng nhập.
pub const FLOW_PREFIX: &str = "/index.php/login/v2/flow/";

/// `POST /index.php/login/v2`: mở luồng, trả token poll và URL trình duyệt phải mở.
pub async fn init(request: Request) -> laravel::Result<Response> {
    rate_limit::attempt(&key("nc-login-init", &request), Limit::per_minute(INIT_RATE_PER_MINUTE)).await??;
    let client_name = request.header("user-agent").unwrap_or_default();
    let started = LoginFlowService::start(client_name, Some(request.ip_network())).await?;
    let origin = request.origin();
    Ok(Json(json!({
        "poll": {
            "token": started.poll_token,
            "endpoint": format!("{origin}/index.php/login/v2/poll"),
        },
        "login": format!("{origin}/index.php/login/v2/flow/{}", started.login_token),
    }))
    .into_response())
}

/// `POST /index.php/login/v2/poll` body `token=…`: 404 khi chưa được duyệt (hoặc token sai,
/// đã hết hạn), 200 đúng một lần với `{server, loginName, appPassword}`.
pub async fn poll(request: Request) -> laravel::Result<Response> {
    rate_limit::attempt(&key("nc-login-poll", &request), Limit::per_minute(POLL_RATE_PER_MINUTE)).await??;
    let body = validate::body(&request).await;
    let Some(token) = validate::as_str(&body, "token").filter(|token| !token.is_empty()) else {
        return Err(CompatError::NotFound(String::new()).into());
    };
    match LoginFlowService::poll(token, &request.origin()).await? {
        Some(credentials) => Ok(Json(json!({
            "server": credentials.server,
            "loginName": credentials.login_name,
            "appPassword": credentials.app_password,
        }))
        .into_response()),
        None => Err(CompatError::NotFound(String::new()).into()),
    }
}

fn key(name: &str, request: &Request) -> String {
    format!("{name}:{}", request.ip_network())
}

fn ttl_minutes() -> i64 {
    NextcloudConfig::current().login_flow_ttl_minutes
}

/// Giá trị `?redirect=` của trang đăng nhập nếu đó là một link luồng hợp lệ; `None` với mọi
/// URL khác để trang không bị dùng để chuyển hướng đi chỗ lạ. Link trình duyệt nhận từ
/// `landing` là URL tuyệt đối, nên nhận cả hai dạng và luôn trả về path.
pub fn redirect_target(request: &Request) -> Option<String> {
    let query = request.uri().query()?;
    let value = url::form_urlencoded::parse(query.as_bytes())
        .find(|(name, _)| name == "redirect")?
        .1
        .into_owned();
    if value.contains(['\\', '\r', '\n']) || value.len() > 512 {
        return None;
    }
    if value.starts_with(FLOW_PREFIX) {
        return Some(value);
    }
    let origin = request.origin();
    url::Url::parse(&value)
        .ok()?
        .as_str()
        .strip_prefix(&origin)
        .filter(|rest| rest.starts_with(FLOW_PREFIX))
        .map(str::to_string)
}

/// `GET /index.php/login/v2/flow/{token}`: trình duyệt mở link này sau khi client khởi tạo
/// luồng. Chưa đăng nhập thì qua trang đăng nhập rồi quay lại đúng link.
pub async fn landing(Params(token): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(flow) = LoginFlowService::pending_by_login_token(&token, ttl_minutes()).await? else {
        return Ok(view("nextcloud.login-flow.forbidden", ()).into_response());
    };
    request.session()?.put(SESSION_FLOW, flow.id);
    let Some(user) = request.user::<User>().await? else {
        let back = url::form_urlencoded::byte_serialize(request.url().as_bytes()).collect::<String>();
        return Ok(Redirect::to(format!("/login?redirect={back}")).into_response());
    };
    Ok(view(
        "nextcloud.login-flow.grant",
        data! {
            device => device_name(&flow.client_name),
            user_agent => flow.client_name,
            session_user => user.name,
            same_network => flow.client_ip.as_deref() == Some(request.ip_network().as_str()),
        },
    )
    .into_response())
}

/// `POST /index.php/login/v2/grant`: người dùng bấm "Cho phép".
pub async fn grant(request: Request) -> laravel::Result<Response> {
    let Some(user) = request.user::<User>().await? else {
        return Ok(Redirect::to("/login").into_response());
    };
    let flow = flow_in_session(&request).await?;
    let granted = match &flow {
        Some(flow) => LoginFlowService::grant(flow, &user, ttl_minutes()).await?,
        None => false,
    };
    if !granted {
        return Ok(view("nextcloud.login-flow.forbidden", ()).into_response());
    }
    request.session()?.forget(SESSION_FLOW);
    let client_name = flow.as_ref().map_or("", |flow| flow.client_name.as_str()).to_string();
    Ok(view(
        "nextcloud.login-flow.done",
        data! {
            device => device_name(&client_name),
            session_user => user.name,
        },
    )
    .into_response())
}

/// `POST /index.php/login/v2/decline`: người dùng bấm "Từ chối"; client nhận 404 mãi mãi.
pub async fn decline(request: Request) -> laravel::Result<Response> {
    if let Some(flow) = flow_in_session(&request).await? {
        LoginFlowService::decline(&flow).await?;
        request.session()?.forget(SESSION_FLOW);
    }
    Ok(view("nextcloud.login-flow.declined", ()).into_response())
}

/// Luồng đang chờ trong session của chính trình duyệt này.
async fn flow_in_session(request: &Request) -> laravel::Result<Option<LoginFlowToken>> {
    let Some(id) = request.session()?.get::<u64>(SESSION_FLOW) else {
        return Ok(None);
    };
    Ok(LoginFlowToken::find(id)
        .await?
        .filter(|flow| flow.status == STATUS_PENDING))
}

/// Tên thiết bị thay cho User-Agent trên trang đồng ý.
fn device_name(user_agent: &str) -> String {
    let lower = user_agent.to_ascii_lowercase();
    let (name, marker) = if lower.contains("nextcloud-android") {
        ("Nextcloud Android", "nextcloud-android/")
    } else if lower.contains("nextcloud-ios") {
        ("Nextcloud iOS", "nextcloud-ios/")
    } else if lower.contains("nextcloud-desktop") || lower.contains("mirall") {
        ("Nextcloud Desktop", "nextcloud-desktop/")
    } else if lower.contains("talk") {
        ("Nextcloud Talk", "talk/")
    } else {
        return "Một ứng dụng Nextcloud".to_string();
    };
    let version = lower
        .split_once(marker)
        .and_then(|(_, rest)| rest.split([';', ' ', ')']).next())
        .unwrap_or_default();
    if version.is_empty() {
        name.to_string()
    } else {
        format!("{name} {version}")
    }
}
