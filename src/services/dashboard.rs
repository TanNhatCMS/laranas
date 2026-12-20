//! Dashboard admin (Req 13.5, 13.6): tong user / file / folder, tong byte da
//! dung va dung luong trong cua o dia luu tru.
//!
//! Quy uoc dem: `total_files` va `total_used_bytes` tinh ca file trong thung
//! rac (chua xoa vinh vien, van chiem o dia) va ca File_Version, khop voi
//! `QuotaService::compute_used`. `total_folders` dem moi hang `folders`.
use laravel::cache;
use laravel::db;
use laravel::model::Model;
use laravel::time::{Timestamp, ToSpan};
use serde_json::{Value, json};

use crate::models::{File, StorageDisk, THUMBNAIL_COLLECTION, User};
use crate::modules::health::latest_snapshot;
use crate::notifications::Inbox;
use crate::services::activity_log::{ActivityFilter, ActivityLogService};
use crate::services::drive_views::{DriveViews, days_remaining};
use crate::services::maintenance_runs::MaintenanceRuns;
use crate::services::quota::{QuotaService, parse_size};
use crate::services::role_policy::GlobalRole;
use crate::services::trash_purge::TRASH_RETENTION_DAYS;
use crate::services::{disk_usage, messages, permissions};

/// Duoi 70 %: `ok`.
pub const WARNING_THRESHOLD_PERCENT: f64 = 70.0;
/// Tren 90 % (khong gom 90): `error`.
pub const ERROR_THRESHOLD_PERCENT: f64 = 90.0;

pub const STATUS_OK: &str = "ok";
pub const STATUS_WARNING: &str = "warning";
pub const STATUS_ERROR: &str = "error";

/// Thu muc mac dinh cua disk `local` (xem `laravel-rust-core` filesystems).
/// Ghi de bang bien moi truong `DASHBOARD_DISK_PATH` (vd mount rieng cua NAS).
const DEFAULT_DISK_PATH: &str = "storage/app/private";

/// Anh xa phan tram dung luong -> trang thai (ham thuan tuy).
///
/// Bien (moi gia tri chi thuoc dung mot trang thai):
/// - `percent < 70`          -> `ok`
/// - `70 <= percent <= 90`   -> `warning` (70 va 90 deu la `warning`)
/// - `percent > 90`          -> `error`
///
/// `NaN` khong so sanh duoc nen coi la `error` (khong the xac nhan an toan).
pub fn disk_status(percent: f64) -> &'static str {
    if percent.is_nan() || percent > ERROR_THRESHOLD_PERCENT {
        STATUS_ERROR
    } else if percent >= WARNING_THRESHOLD_PERCENT {
        STATUS_WARNING
    } else {
        STATUS_OK
    }
}

/// Phan tram da dung = `(total - free) / total * 100`, ep vao `[0, 100]`.
/// `total == 0` (khong doc duoc dung luong) -> 0.
pub fn used_percent(total_bytes: u64, free_bytes: u64) -> f64 {
    if total_bytes == 0 {
        return 0.0;
    }
    let used = total_bytes.saturating_sub(free_bytes);
    (used as f64 / total_bytes as f64 * 100.0).clamp(0.0, 100.0)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DiskInfo {
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub used_percent: f64,
    pub status: &'static str,
}

impl DiskInfo {
    pub fn from_bytes(total_bytes: u64, free_bytes: u64) -> Self {
        let used_percent = used_percent(total_bytes, free_bytes);
        Self {
            total_bytes,
            free_bytes,
            used_percent,
            status: disk_status(used_percent),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Dashboard {
    pub total_users: i64,
    pub total_files: i64,
    pub total_folders: i64,
    pub total_used_bytes: i64,
    /// `None` khi khong doc duoc dung luong o dia (da ghi warning).
    pub disk: Option<DiskInfo>,
}

impl Dashboard {
    /// Trang thai tong: trang thai o dia; khong doc duoc o dia -> `error`.
    pub fn status(&self) -> &'static str {
        self.disk.map_or(STATUS_ERROR, |d| d.status)
    }

    pub fn to_json(&self) -> Value {
        json!({
            "total_users": self.total_users,
            "total_files": self.total_files,
            "total_folders": self.total_folders,
            "total_used_bytes": self.total_used_bytes,
            "disk_total_bytes": self.disk.map(|d| d.total_bytes),
            "disk_free_bytes": self.disk.map(|d| d.free_bytes),
            "disk_used_percent": self.disk.map(|d| d.used_percent),
            "status": self.status(),
        })
    }
}

pub struct DashboardService;

impl DashboardService {
    pub async fn collect() -> laravel::Result<Dashboard> {
        Ok(Dashboard {
            total_users: Self::count("users").await?,
            total_files: Self::count("files").await?,
            total_folders: Self::count("folders").await?,
            total_used_bytes: Self::total_used_bytes().await?,
            disk: Self::disk_info(),
        })
    }

    async fn count(table: &str) -> laravel::Result<i64> {
        // Ten bang la hang so noi bo (khong nhan tu input).
        let value = match table {
            "users" => db::query!("SELECT COUNT(*) FROM users").scalar::<i64>().await?,
            "files" => db::query!("SELECT COUNT(*) FROM files").scalar::<i64>().await?,
            _ => db::query!("SELECT COUNT(*) FROM folders").scalar::<i64>().await?,
        };
        Ok(value.unwrap_or(0))
    }

    /// Tong `files.size` + `file_versions.size` (chuoi khong hop le tinh 0).
    pub async fn total_used_bytes() -> laravel::Result<i64> {
        let mut total: i64 = 0;
        for row in db::query!("SELECT id, size FROM files").select().await? {
            let id: u64 = row.try_get("id")?;
            let size: String = row.try_get("size")?;
            total = total.saturating_add(parse_size(id, &size));
        }
        for row in db::query!("SELECT file_id, size FROM file_versions").select().await? {
            let file_id: u64 = row.try_get("file_id")?;
            let size: String = row.try_get("size")?;
            total = total.saturating_add(parse_size(file_id, &size));
        }
        Ok(total)
    }

    fn disk_info() -> Option<DiskInfo> {
        let configured = std::env::var("DASHBOARD_DISK_PATH").ok().filter(|p| !p.is_empty());
        let path = configured.as_deref().unwrap_or(DEFAULT_DISK_PATH);
        // Thu muc luu tru co the chua duoc tao: do tren thu muc cha co that.
        let mut probe = std::path::Path::new(path);
        while !probe.exists() {
            match probe.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => probe = parent,
                _ => {
                    probe = std::path::Path::new(".");
                    break;
                }
            }
        }
        match fs4::statvfs(probe) {
            Ok(stats) => Some(DiskInfo::from_bytes(stats.total_space(), stats.available_space())),
            Err(error) => {
                tracing::warn!(%error, path, "cannot read disk space for the dashboard");
                None
            }
        }
    }
}

/// Widget cua moi vai tro, khai bao. Admin ke thua widget cua manager va member.
pub const MEMBER_WIDGETS: &[&str] = &[
    "notifications",
    "storage",
    "recent",
    "starred",
    "shared_with_me",
    "share_links",
    "trash_expiring",
    "logins",
    "activity",
];
pub const MANAGER_WIDGETS: &[&str] = &["team_kpis", "top_items", "team", "failed_logins", "file_requests"];
pub const ADMIN_WIDGETS: &[&str] = &["health", "disks", "users", "security", "queue", "maintenance"];

pub fn widgets_for(role: GlobalRole) -> Vec<&'static str> {
    let mut keys = MEMBER_WIDGETS.to_vec();
    if role != GlobalRole::Member {
        keys.extend_from_slice(MANAGER_WIDGETS);
    }
    if role == GlobalRole::Admin {
        keys.extend_from_slice(ADMIN_WIDGETS);
    }
    keys
}

const LIGHT_TTL_SECONDS: i64 = 60;
const HEAVY_TTL_SECONDS: i64 = 300;
const LIST_LIMIT: i64 = 6;
/// Thung rac: canh bao file con toi da bay nhieu ngay truoc khi bi xoa vinh vien.
const TRASH_WARN_DAYS: i64 = 7;

fn listing(total: u64, mut items: Vec<Value>) -> Value {
    items.truncate(LIST_LIMIT as usize);
    json!({ "total": total, "items": items })
}

/// Trang dashboard theo vai tro (`POST /api/v1/dashboard`). Du lieu loc o server: chi tinh widget
/// cua vai tro, va moi widget tu gioi han pham vi (member chi thay du lieu cua minh).
/// ponytail: manager dang thay so lieu toan he thong; thu hep theo team khi co model team.
pub struct RoleDashboard;

impl RoleDashboard {
    /// `{role, widgets: {key: {data} | {error}}}`. Mot widget loi chi tra `error` cho widget do.
    pub async fn widgets(user: &User, role: GlobalRole) -> Value {
        let mut out = serde_json::Map::new();
        for key in widgets_for(role) {
            let value = match Box::pin(Self::widget(key, user, role)).await {
                Ok(data) => json!({ "data": data }),
                Err(err) => {
                    tracing::warn!(%err, widget = key, user_id = user.id, "dashboard widget failed");
                    json!({ "error": messages::dashboard_widget_failed() })
                }
            };
            out.insert(key.to_string(), value);
        }
        json!({ "role": role.as_str(), "widgets": out })
    }

    async fn widget(key: &str, user: &User, role: GlobalRole) -> laravel::Result<Value> {
        let light = LIGHT_TTL_SECONDS.seconds();
        let heavy = HEAVY_TTL_SECONDS.seconds();
        match key {
            "notifications" => Inbox::summary(user.id, LIST_LIMIT).await,
            "storage" => Self::storage(user.id).await,
            "recent" => {
                let (total, items) = DriveViews::recent(user, 1).await?;
                Ok(listing(total, items))
            }
            "starred" => {
                let items = DriveViews::starred(user).await?;
                Ok(listing(items.len() as u64, items))
            }
            "shared_with_me" => {
                let items = DriveViews::shared_with_me(user).await?;
                Ok(listing(items.len() as u64, items))
            }
            "share_links" => Self::own_share_links(user.id).await,
            "trash_expiring" => Self::trash_expiring(user.id).await,
            "logins" => Self::own_logins(user.id).await,
            "activity" => Self::activity(user.id, role).await,
            "team_kpis" => cache::remember("dashboard:team_kpis", heavy, Self::team_kpis).await,
            "top_items" => cache::remember("dashboard:top_items", heavy, Self::top_items).await,
            "team" => cache::remember("dashboard:team", light, Self::team).await,
            "failed_logins" => Self::failed_logins().await,
            "file_requests" => Self::file_requests().await,
            "health" => Self::health().await,
            "disks" => Self::disks().await,
            "users" => Self::users().await,
            "security" => Self::security().await,
            "queue" => Self::queue().await,
            "maintenance" => Ok(json!({
                "runs": MaintenanceRuns::latest().await?,
                "thumbnails_missing": cache::remember("dashboard:thumbnails_missing", heavy, Self::missing_thumbnails).await?,
            })),
            _ => Err(laravel::Error::msg(format!("unknown dashboard widget {key}"))),
        }
    }

    async fn storage(user_id: u64) -> laravel::Result<Value> {
        let key = format!("dashboard:storage:{user_id}");
        cache::remember(&key, LIGHT_TTL_SECONDS.seconds(), async || {
            let usage = QuotaService::usage(user_id).await?;
            let mut by_type = Vec::new();
            for row in db::query!(
                "SELECT type, COUNT(*) AS n FROM files WHERE user_id = {user_id} AND deleted_at IS NULL \
                 GROUP BY type ORDER BY n DESC"
            )
            .select()
            .await?
            {
                by_type.push(json!({ "type": row.try_get::<String>("type")?, "count": row.try_get::<i64>("n")? }));
            }
            Ok(json!({
                "used_bytes": usage.used_bytes,
                "quota_bytes": usage.quota_bytes,
                "file_count": usage.file_count,
                "by_type": by_type,
            }))
        })
        .await
    }

    async fn own_share_links(user_id: u64) -> laravel::Result<Value> {
        let active = db::query!(
            "SELECT COUNT(*) FROM share_links WHERE created_by = {user_id} AND revoked_at IS NULL \
             AND (expires_at IS NULL OR expires_at > NOW())"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
        let limit = LIST_LIMIT;
        let mut items = Vec::new();
        for row in db::query!(
            "SELECT s.id, s.shareable_type, s.role, s.expires_at, s.revoked_at, COALESCE(fi.name, fo.name) AS item_name \
             FROM share_links s \
             LEFT JOIN files fi ON s.shareable_type = 'file' AND fi.id = s.shareable_id \
             LEFT JOIN folders fo ON s.shareable_type = 'folder' AND fo.id = s.shareable_id \
             WHERE s.created_by = {user_id} ORDER BY s.created_at DESC, s.id DESC LIMIT {limit}"
        )
        .select()
        .await?
        {
            items.push(json!({
                "id": row.try_get::<u64>("id")?,
                "item_type": row.try_get::<String>("shareable_type")?,
                "item_name": row.try_get::<Option<String>>("item_name")?,
                "role": row.try_get::<String>("role")?,
                "expires_at": row.try_get::<Option<Timestamp>>("expires_at")?,
                "revoked_at": row.try_get::<Option<Timestamp>>("revoked_at")?,
            }));
        }
        Ok(json!({ "active": active, "items": items }))
    }

    async fn trash_expiring(user_id: u64) -> laravel::Result<Value> {
        let now: Timestamp = laravel::now().into();
        let cutoff = now
            .checked_sub(((TRASH_RETENTION_DAYS - TRASH_WARN_DAYS) * 24).hours())
            .map_err(|err| laravel::Error::msg(format!("cannot compute trash warning cutoff: {err}")))?;
        let total = db::query!(
            "SELECT COUNT(*) FROM files WHERE user_id = {user_id} AND deleted_at IS NOT NULL AND deleted_at < {cutoff}"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
        let limit = LIST_LIMIT;
        let mut items = Vec::new();
        for row in db::query!(
            "SELECT id, name, deleted_at FROM files WHERE user_id = {user_id} AND deleted_at IS NOT NULL \
             AND deleted_at < {cutoff} ORDER BY deleted_at, id LIMIT {limit}"
        )
        .select()
        .await?
        {
            let deleted_at: Timestamp = row.try_get("deleted_at")?;
            items.push(json!({
                "id": row.try_get::<u64>("id")?,
                "name": row.try_get::<Option<String>>("name")?,
                "days_remaining": days_remaining(deleted_at, now),
            }));
        }
        Ok(json!({ "total": total, "items": items }))
    }

    async fn own_logins(user_id: u64) -> laravel::Result<Value> {
        let uid = user_id.to_string();
        let since = Timestamp::from(laravel::now()).as_second() - 30 * 86_400;
        let counts = db::query!(
            "SELECT COUNT(*) FILTER (WHERE successful) AS ok, COUNT(*) FILTER (WHERE NOT successful) AS failed \
             FROM suspicious_login_attempts WHERE user_id = {uid} AND observed_at >= {since}"
        )
        .select_one()
        .await?;
        let (successful, failed) = match counts {
            Some(row) => (row.try_get::<i64>("ok")?, row.try_get::<i64>("failed")?),
            None => (0, 0),
        };
        let limit = LIST_LIMIT;
        let mut items = Vec::new();
        for row in db::query!(
            "SELECT id, successful, blocked, ip_address, observed_at FROM suspicious_login_attempts \
             WHERE user_id = {uid} ORDER BY observed_at DESC, id DESC LIMIT {limit}"
        )
        .select()
        .await?
        {
            items.push(json!({
                "id": row.try_get::<i64>("id")?,
                "successful": row.try_get::<bool>("successful")?,
                "blocked": row.try_get::<bool>("blocked")?,
                "ip_address": row.try_get::<Option<String>>("ip_address")?,
                "observed_at": row.try_get::<i64>("observed_at")?,
            }));
        }
        Ok(json!({ "successful_30d": successful, "failed_30d": failed, "items": items }))
    }

    /// Member chi thay hanh dong cua minh; manager va admin thay toan bo.
    async fn activity(user_id: u64, role: GlobalRole) -> laravel::Result<Value> {
        let own = role == GlobalRole::Member;
        let filter = ActivityFilter {
            actor_id: own.then_some(user_id),
            ..ActivityFilter::default()
        };
        let page = ActivityLogService::query(&filter, 1, LIST_LIMIT).await?;
        let items: Vec<Value> = page.entries.iter().map(|entry| entry.to_json()).collect();
        Ok(json!({ "scope": if own { "own" } else { "all" }, "items": items }))
    }

    async fn team_kpis() -> laravel::Result<Value> {
        let row = db::query!(
            "SELECT (SELECT COUNT(*) FROM users) AS members, \
             (SELECT COUNT(*) FROM folders WHERE deleted_at IS NULL) AS folders, \
             (SELECT COUNT(*) FROM files WHERE deleted_at IS NULL) AS files, \
             (SELECT COALESCE(SUM(CASE WHEN length(size) <= 18 AND size ~ '^[0-9]+$' THEN size::bigint ELSE 0 END), 0)::bigint \
              FROM files WHERE deleted_at IS NULL) AS used_bytes"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::Error::msg("team kpi query returned no row"))?;
        Ok(json!({
            "members": row.try_get::<i64>("members")?,
            "folders": row.try_get::<i64>("folders")?,
            "files": row.try_get::<i64>("files")?,
            "used_bytes": row.try_get::<i64>("used_bytes")?,
        }))
    }

    /// File va thu muc lon nhat. ponytail: thu muc chi tinh file truc tiep, khong cong cay con.
    async fn top_items() -> laravel::Result<Value> {
        let limit = LIST_LIMIT;
        let mut files = Vec::new();
        for row in db::query!(
            "SELECT id, name, type, \
             CASE WHEN length(size) <= 18 AND size ~ '^[0-9]+$' THEN size::bigint ELSE 0 END AS bytes \
             FROM files WHERE deleted_at IS NULL ORDER BY bytes DESC, id LIMIT {limit}"
        )
        .select()
        .await?
        {
            files.push(json!({
                "id": row.try_get::<u64>("id")?,
                "name": row.try_get::<Option<String>>("name")?,
                "type": row.try_get::<String>("type")?,
                "bytes": row.try_get::<i64>("bytes")?,
            }));
        }
        let mut folders = Vec::new();
        for row in db::query!(
            "SELECT fo.id, fo.name, \
             SUM(CASE WHEN length(f.size) <= 18 AND f.size ~ '^[0-9]+$' THEN f.size::bigint ELSE 0 END)::bigint AS bytes \
             FROM folders fo JOIN files f ON f.folder_id = fo.id AND f.deleted_at IS NULL \
             WHERE fo.deleted_at IS NULL GROUP BY fo.id, fo.name ORDER BY bytes DESC, fo.id LIMIT {limit}"
        )
        .select()
        .await?
        {
            folders.push(json!({
                "id": row.try_get::<u64>("id")?,
                "name": row.try_get::<String>("name")?,
                "bytes": row.try_get::<i64>("bytes")?,
            }));
        }
        Ok(json!({ "files": files, "folders": folders }))
    }

    async fn failed_logins() -> laravel::Result<Value> {
        let since = Timestamp::from(laravel::now()).as_second() - 7 * 86_400;
        let limit = LIST_LIMIT;
        let mut items = Vec::new();
        for row in db::query!(
            "SELECT a.id, a.blocked, a.ip_address, a.observed_at, u.username FROM suspicious_login_attempts a \
             LEFT JOIN users u ON CAST(u.id AS TEXT) = a.user_id \
             WHERE NOT a.successful AND a.observed_at >= {since} ORDER BY a.observed_at DESC, a.id DESC LIMIT {limit}"
        )
        .select()
        .await?
        {
            items.push(json!({
                "id": row.try_get::<i64>("id")?,
                "username": row.try_get::<Option<String>>("username")?,
                "blocked": row.try_get::<bool>("blocked")?,
                "ip_address": row.try_get::<Option<String>>("ip_address")?,
                "observed_at": row.try_get::<i64>("observed_at")?,
            }));
        }
        Ok(json!({ "items": items }))
    }

    /// File request con mo (chua het han).
    async fn file_requests() -> laravel::Result<Value> {
        let open = db::query!("SELECT COUNT(*) FROM file_requests WHERE expires_at IS NULL OR expires_at > NOW()")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        let limit = LIST_LIMIT;
        let mut items = Vec::new();
        for row in db::query!(
            "SELECT r.id, r.expires_at, r.created_at, f.name AS folder_name FROM file_requests r \
             JOIN folders f ON f.id = r.folder_id WHERE r.expires_at IS NULL OR r.expires_at > NOW() \
             ORDER BY r.id DESC LIMIT {limit}"
        )
        .select()
        .await?
        {
            items.push(json!({
                "id": row.try_get::<u64>("id")?,
                "folder_name": row.try_get::<String>("folder_name")?,
                "expires_at": row.try_get::<Option<Timestamp>>("expires_at")?,
                "created_at": row.try_get::<Option<Timestamp>>("created_at")?,
            }));
        }
        Ok(json!({ "open": open, "items": items }))
    }

    /// So lieu toan nhom cho manager va admin.
    pub async fn team() -> laravel::Result<Value> {
        let links = db::query!(
            "SELECT COUNT(*) FILTER (WHERE revoked_at IS NULL AND (expires_at IS NULL OR expires_at > NOW())) AS active, \
             COUNT(*) FILTER (WHERE revoked_at IS NOT NULL) AS revoked, \
             COUNT(*) FILTER (WHERE revoked_at IS NULL AND expires_at <= NOW()) AS expired \
             FROM share_links"
        )
        .select_one()
        .await?;
        let share_links = match links {
            Some(row) => json!({
                "active": row.try_get::<i64>("active")?,
                "revoked": row.try_get::<i64>("revoked")?,
                "expired": row.try_get::<i64>("expired")?,
            }),
            None => json!({ "active": 0, "revoked": 0, "expired": 0 }),
        };

        let mut logins_7d = Vec::new();
        for row in db::query!(
            "SELECT d::date::text AS day, \
             COUNT(a.id) FILTER (WHERE a.successful) AS ok, \
             COUNT(a.id) FILTER (WHERE NOT a.successful) AS failed, \
             COUNT(a.id) FILTER (WHERE a.blocked) AS blocked \
             FROM generate_series(CURRENT_DATE - 6, CURRENT_DATE, interval '1 day') AS g(d) \
             LEFT JOIN suspicious_login_attempts a \
               ON to_timestamp(a.observed_at)::date = d::date \
             GROUP BY d ORDER BY d"
        )
        .select()
        .await?
        {
            logins_7d.push(json!({
                "day": row.try_get::<String>("day")?,
                "successful": row.try_get::<i64>("ok")?,
                "failed": row.try_get::<i64>("failed")?,
                "blocked": row.try_get::<i64>("blocked")?,
            }));
        }

        let mut uploads_7d = Vec::new();
        for row in db::query!(
            "SELECT d::date::text AS day, COUNT(f.id) AS n \
             FROM generate_series(CURRENT_DATE - 6, CURRENT_DATE, interval '1 day') AS g(d) \
             LEFT JOIN files f ON f.created_at::date = d::date \
             GROUP BY d ORDER BY d"
        )
        .select()
        .await?
        {
            uploads_7d.push(json!({ "day": row.try_get::<String>("day")?, "count": row.try_get::<i64>("n")? }));
        }

        let mut top_uploaders = Vec::new();
        for row in db::query!(
            "SELECT u.id, u.name, u.username, COUNT(f.id) AS n FROM files f JOIN users u ON u.id = f.user_id \
             WHERE f.created_at >= NOW() - interval '30 days' \
             GROUP BY u.id, u.name, u.username ORDER BY n DESC, u.id LIMIT 5"
        )
        .select()
        .await?
        {
            top_uploaders.push(json!({
                "id": row.try_get::<u64>("id")?,
                "name": row.try_get::<String>("name")?,
                "username": row.try_get::<String>("username")?,
                "files": row.try_get::<i64>("n")?,
            }));
        }

        Ok(json!({
            "share_links": share_links,
            "logins_7d": logins_7d,
            "uploads_7d": uploads_7d,
            "top_uploaders": top_uploaders,
        }))
    }

    async fn health() -> laravel::Result<Value> {
        let Some(snapshot) = latest_snapshot().await? else {
            return Ok(json!({ "finished_at": null, "checks": [] }));
        };
        let mut checks = Vec::with_capacity(snapshot.check_results.len());
        for check in &snapshot.check_results {
            checks.push(json!({
                "name": check.name,
                "label": check.label,
                "status": serde_json::to_value(check.status)?,
                "short_summary": check.short_summary,
            }));
        }
        Ok(json!({ "finished_at": snapshot.finished_at, "checks": checks }))
    }

    async fn disks() -> laravel::Result<Value> {
        cache::remember("dashboard:disks", HEAVY_TTL_SECONDS.seconds(), async || {
            let disks = StorageDisk::query().order_by(StorageDisk::id).get().await?;
            let mut items = Vec::with_capacity(disks.len());
            for disk in &disks {
                // Mot disk khong doc duoc dung luong van hien, chi thieu `usage`.
                let usage = match disk_usage::usage(disk).await {
                    Ok(usage) => serde_json::to_value(usage)?,
                    Err(err) => {
                        tracing::warn!(%err, disk_id = disk.id, "dashboard cannot read disk usage");
                        Value::Null
                    }
                };
                items.push(json!({
                    "id": disk.id,
                    "name": disk.name,
                    "tier": disk.tier,
                    "health_status": disk.health_status,
                    "is_default": disk.is_default,
                    "is_enabled": disk.is_enabled,
                    "quota_bytes": disk.quota_bytes,
                    "usage": usage,
                }));
            }
            Ok(json!({ "items": items }))
        })
        .await
    }

    async fn users() -> laravel::Result<Value> {
        let model_type = permissions::MODEL_TYPE;
        let since = Timestamp::from(laravel::now()).as_second() - 30 * 86_400;
        let row = db::query!(
            "SELECT (SELECT COUNT(*) FROM users) AS total, \
             (SELECT COUNT(DISTINCT user_id) FROM suspicious_login_attempts \
              WHERE successful AND observed_at >= {since}) AS active_30d, \
             (SELECT COUNT(DISTINCT m.model_id) FROM model_has_roles m JOIN roles r ON r.id = m.role_id \
              WHERE r.guard_name = 'api' AND m.model_type = {model_type} AND r.name = 'admin') AS admins, \
             (SELECT COUNT(DISTINCT m.model_id) FROM model_has_roles m JOIN roles r ON r.id = m.role_id \
              WHERE r.guard_name = 'api' AND m.model_type = {model_type} AND r.name = 'manager' \
              AND NOT EXISTS (SELECT 1 FROM model_has_roles m2 JOIN roles r2 ON r2.id = m2.role_id \
                WHERE m2.model_id = m.model_id AND m2.model_type = m.model_type \
                AND r2.guard_name = 'api' AND r2.name = 'admin')) AS managers"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::Error::msg("user stats query returned no row"))?;
        let total: i64 = row.try_get("total")?;
        let admins: i64 = row.try_get("admins")?;
        let managers: i64 = row.try_get("managers")?;
        Ok(json!({
            "total": total,
            "active_30d": row.try_get::<i64>("active_30d")?,
            "by_role": { "admin": admins, "manager": managers, "member": (total - admins - managers).max(0) },
        }))
    }

    async fn security() -> laravel::Result<Value> {
        let now = Timestamp::from(laravel::now()).as_second();
        let day = now - 86_400;
        let week = now - 7 * 86_400;
        let row = db::query!(
            "SELECT COUNT(*) FILTER (WHERE NOT successful AND observed_at >= {day}) AS failed_24h, \
             COUNT(*) FILTER (WHERE NOT successful) AS failed_7d, \
             COUNT(*) FILTER (WHERE blocked) AS blocked_7d \
             FROM suspicious_login_attempts WHERE observed_at >= {week}"
        )
        .select_one()
        .await?;
        let count = |name: &str| -> laravel::Result<i64> {
            Ok(match &row {
                Some(row) => row.try_get::<i64>(name)?,
                None => 0,
            })
        };
        Ok(json!({
            "failed_24h": count("failed_24h")?,
            "failed_7d": count("failed_7d")?,
            "blocked_7d": count("blocked_7d")?,
        }))
    }

    /// Bang `jobs` chi co du lieu khi `QUEUE_CONNECTION=database`; `failed_jobs` dung cho moi driver.
    async fn queue() -> laravel::Result<Value> {
        let pending = db::query!("SELECT COUNT(*) FROM jobs")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        let failed = db::query!("SELECT COUNT(*) FROM failed_jobs")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        let connection = std::env::var("QUEUE_CONNECTION").unwrap_or_else(|_| "database".to_string());
        Ok(json!({ "connection": connection, "pending": pending, "failed": failed }))
    }

    /// Anh co the sinh thumbnail (cung dieu kien `is_thumbnailable`) ma chua co media `thumbnail`.
    async fn missing_thumbnails() -> laravel::Result<i64> {
        let kind = File::META.morph;
        let collection = THUMBNAIL_COLLECTION;
        Ok(db::query!(
            "SELECT COUNT(*) FROM files f WHERE f.type = 'image' AND f.deleted_at IS NULL \
             AND f.path IS NOT NULL AND lower(f.path) NOT LIKE '%.svg' \
             AND NOT EXISTS (SELECT 1 FROM media m WHERE m.owner_kind = {kind} \
               AND m.owner_id = CAST(f.id AS TEXT) AND m.collection_name = {collection})"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0))
    }
}
