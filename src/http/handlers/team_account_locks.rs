use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::team_accounts::managed_account;
use crate::http::{respond, validate};
use crate::models::User;
use crate::services::accounts::AccountService;
use crate::services::messages;

/// POST /api/v1/manager/accounts/lock — `{user_id, locked}`. Khoa co tac dung tren toan he thong.
pub async fn update(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(locked) = validate::as_bool(&body, "locked") else {
        return Ok(respond::bad_request(messages::required("locked")));
    };
    let target = match managed_account(&user, &body).await? {
        Ok(target) => target,
        Err(response) => return Ok(response),
    };
    AccountService::set_locked(user.id, &target, locked).await?;
    Ok(respond::ok_msg(
        messages::account_lock_changed(locked),
        json!({ "user_id": target.id, "locked": locked }),
    ))
}
