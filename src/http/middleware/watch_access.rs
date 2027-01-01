use laravel::context;
use laravel::http::{Next, middleware};
use laravel::prelude::*;

use crate::services::access_denials;

/// Địa chỉ IP của request, cho nhật ký kiểm toán (`ActivityLogService`).
pub const CLIENT_IP: &str = "client_ip";
/// Người đã xác thực ở guard; middleware này nằm ngoài guard nên không tự đọc được.
pub const ACTOR_ID: &str = "actor_id";

/// Giữ IP của request cho nhật ký và đếm các lần trả 403.
#[middleware]
pub async fn watch_access(request: Request, next: Next) -> Response {
    context::add_hidden(CLIENT_IP, request.ip().to_string());
    let network = request.ip_network().to_string();
    let path = request.path().to_owned();
    let response = next.run(request).await;
    // Token CSRF hết hạn cũng là 403 nhưng không phải thiếu quyền.
    if response.status().as_u16() == 403 && !response.headers().contains_key("x-csrf-error") {
        let user_id = context::get_hidden::<u64>(ACTOR_ID);
        if let Err(error) = access_denials::record(user_id, &network, &path).await {
            tracing::warn!(%error, "cannot record a denied request");
        }
    }
    response
}
