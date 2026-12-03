use std::collections::BTreeMap;

use laravel::config::redis::{ConnectionConfig, Redis};
use laravel::config::{self, Env};
use laravel::time::ToSpan;

/// Redis cho LaraNAS — chi dang ky connection `default` khi `REDIS_URL`
/// duoc dat (khac rong). Khong dung `Redis::from_env` tran vi no fallback
/// cung ve `redis://127.0.0.1:6379` khi bien trong — sai hanh vi
/// "khong cau hinh = tat Redis" cua app.
///
/// `Env::get` da loc gia tri blank nen `REDIS_URL=""` cung ve `None`.
///
/// Khi khong co connection nao, `laravel::redis::default_connection()` se loi
/// — moi call-site deu gate bang `redis_enabled` nen khong bao gio goi lenh
/// Redis trong trang thai nay. Framework connect lazy (chi mo o lenh dau
/// tien) nen boot khong bao gio treo vi Redis chet; loi Redis → fallback
/// (bo qua cache) + log warn, handler khong bao gio hong vi Redis.
#[config::section]
fn redis(env: &Env) -> Redis {
    let mut redis = Redis {
        default: "default".into(),
        connections: BTreeMap::new(),
    };

    if let Some(url) = env.get::<String>("REDIS_URL") {
        let mut connection = ConnectionConfig::new(url.clone())
            // Timeout mo connection 5s (nhu work-management-update-server).
            // Response timeout giu mac dinh 5s cua framework.
            .connect_timeout(5.seconds());
        // DB trong URL (`redis://…/2`) thang `.database(0)`.
        if !url_selects_database(&url) {
            connection = connection.database(0);
        }
        redis.add_connection("default", connection);
    }

    redis
}

/// URL co tu chon database khong: path sau host khac rong (`/2`) hoac query
/// co `db=` (unix socket `redis+unix:///run/redis.sock?db=2`).
fn url_selects_database(url: &str) -> bool {
    let Some(after_scheme) = url.split("://").nth(1) else {
        return false;
    };
    let Some((_, path)) = after_scheme.split_once('/') else {
        return false;
    };
    let (path, query) = match path.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (path, None),
    };
    if !path.trim_matches('/').is_empty() {
        return true;
    }
    query.is_some_and(|query| query.split('&').any(|pair| pair.starts_with("db=")))
}

/// `true` khi `REDIS_URL` duoc cau hinh (non-blank). Moi call-site Redis
/// phai gate bang ham nay truoc khi cham vao connection `default`.
pub fn redis_enabled() -> bool {
    !laravel::config().section::<Redis>().connections.is_empty()
}
