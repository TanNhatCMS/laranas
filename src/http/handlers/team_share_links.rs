use std::collections::BTreeSet;

use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::handlers::common::on_own_task;
use crate::http::{respond, validate};
use crate::models::User;
use crate::services::activity_log::{ACTION_SHARE_REVOKED, ActivityLogService};
use crate::services::messages;
use crate::services::share_links::{ShareLinkService, ShareableKind};
use crate::services::team_scope::TeamScope;

const MAX_IDS: usize = 100;

/// POST /api/v1/manager/share-links/revoke — `{ids}` (1 den 100). Tra `{revoked, skipped}`; `skipped`
/// khong noi ly do, de khong lo lien ket cua nhom khac.
pub async fn revoke(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(ids) = parse_ids(&body) else {
        return Ok(respond::bad_request(messages::share_link_ids(MAX_IDS)));
    };
    let allowed: Vec<u64> = match TeamScope::for_user(user.id).await?.share_link_ids().await? {
        Some(scope) => scope.into_iter().filter(|id| ids.contains(id)).collect(),
        None => ids.iter().copied().collect(),
    };
    let user_id = user.id;
    // Task rieng: client ngat ket noi giua chung thi lien ket da thu hoi van co du dong nhat ky.
    let revoked = on_own_task(move || async move { revoke_and_log(user_id, &allowed).await }).await??;
    let skipped: Vec<u64> = ids.difference(&revoked).copied().collect();
    Ok(respond::ok_msg(
        messages::share_links_revoked(revoked.len(), skipped.len()),
        json!({ "revoked": revoked, "skipped": skipped }),
    ))
}

async fn revoke_and_log(user_id: u64, ids: &[u64]) -> laravel::Result<BTreeSet<u64>> {
    let mut revoked = BTreeSet::new();
    for link in ShareLinkService::revoke_many(ids).await? {
        revoked.insert(link.id);
        if let Some(kind) = ShareableKind::parse(&link.shareable_type) {
            ActivityLogService::record(
                Some(user_id),
                ACTION_SHARE_REVOKED,
                kind,
                link.shareable_id,
                Some(json!({ "share_link_id": link.id })),
            )
            .await;
        }
    }
    Ok(revoked)
}

/// Cot id la BIGINT: so lon hon `i64::MAX` la sai kieu, khong phai loi truy van.
fn parse_ids(body: &Value) -> Option<BTreeSet<u64>> {
    let items = body.get("ids")?.as_array()?;
    if items.is_empty() || items.len() > MAX_IDS {
        return None;
    }
    items
        .iter()
        .map(|item| item.as_u64().filter(|id| i64::try_from(*id).is_ok()))
        .collect()
}
