//! Đếm các lần bị từ chối truy cập (403) theo giờ, người và mạng (bảng `access_denials`). Một người hay
//! một mạng bị từ chối dồn dập thường là đang dò mục không thuộc về mình.

use laravel::db;
use laravel::time::{SignedDuration, Timestamp};
use serde::Serialize;

/// Giữ số liệu bao lâu.
const KEEP_DAYS: i64 = 30;
/// Số dòng tối đa ở trang Sức khỏe.
const RECENT_LIMIT: i64 = 20;

/// Tổng số lần bị từ chối của một người từ một mạng trong 24 giờ.
#[derive(Debug, Clone, Serialize)]
pub struct Denials {
    pub user_id: Option<u64>,
    pub user_name: Option<String>,
    pub username: Option<String>,
    pub network: String,
    pub hits: i64,
    pub last_path: String,
    pub last_at: Timestamp,
}

fn hours_ago(hours: i64) -> Timestamp {
    Timestamp::from(laravel::now()) - SignedDuration::from_hours(hours)
}

/// Phần đường dẫn an toàn để lưu: đường dẫn API không chứa tên tệp hay token; nơi khác thì có thể có.
fn area(path: &str) -> String {
    if path.starts_with("/api/v1/") {
        return path.chars().take(160).collect();
    }
    let first = path.trim_start_matches('/').split('/').next().unwrap_or_default();
    format!("/{}", first.chars().take(80).collect::<String>())
}

pub async fn record(user_id: Option<u64>, network: &str, path: &str) -> laravel::Result<()> {
    let now = Timestamp::from(laravel::now());
    let hour = Timestamp::from_second(now.as_second() - now.as_second().rem_euclid(3600))
        .map_err(|error| laravel::Error::msg(error.to_string()))?;
    let last_path = area(path);
    db::query!(
        "INSERT INTO access_denials (hour, user_id, network, hits, last_path, created_at, updated_at) \
         VALUES ({hour}, {user_id}, {network}, 1, {last_path}, {now}, {now}) \
         ON CONFLICT (hour, COALESCE(user_id, 0), network) DO UPDATE \
         SET hits = access_denials.hits + 1, last_path = excluded.last_path, updated_at = excluded.updated_at"
    )
    .insert()
    .await?;
    Ok(())
}

/// Số người hoặc mạng bị từ chối ít nhất `threshold` lần trong khoảng một giờ vừa qua.
pub async fn spikes(threshold: i64) -> laravel::Result<i64> {
    let since = hours_ago(1);
    Ok(db::query!(
        "SELECT CAST(COUNT(*) AS BIGINT) FROM ( \
           SELECT 1 FROM access_denials WHERE hour >= {since} \
           GROUP BY COALESCE(user_id, 0), CASE WHEN user_id IS NULL THEN network ELSE '' END \
           HAVING SUM(hits) >= {threshold}) AS busy"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0))
}

/// Ai bị từ chối nhiều nhất trong 24 giờ qua.
pub async fn recent() -> laravel::Result<Vec<Denials>> {
    let since = hours_ago(24);
    db::query!(
        "SELECT d.user_id, u.name AS user_name, u.username, d.network, \
           CAST(SUM(d.hits) AS BIGINT) AS hits, MAX(d.updated_at) AS last_at, \
           (ARRAY_AGG(d.last_path ORDER BY d.updated_at DESC))[1] AS last_path \
         FROM access_denials d LEFT JOIN users u ON u.id = d.user_id \
         WHERE d.hour >= {since} GROUP BY d.user_id, u.name, u.username, d.network \
         ORDER BY hits DESC, last_at DESC LIMIT {RECENT_LIMIT}"
    )
    .select()
    .await?
    .iter()
    .map(|row| {
        Ok(Denials {
            user_id: row.try_get("user_id")?,
            user_name: row.try_get("user_name")?,
            username: row.try_get("username")?,
            network: row.try_get("network")?,
            hits: row.try_get("hits")?,
            last_path: row.try_get("last_path")?,
            last_at: row.try_get("last_at")?,
        })
    })
    .collect()
}

pub async fn prune() -> laravel::Result<u64> {
    let before = hours_ago(KEEP_DAYS * 24);
    db::query!("DELETE FROM access_denials WHERE hour < {before}")
        .update()
        .await
}
