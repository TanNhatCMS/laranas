//! Nhat ky hoat dong, chi ghi them (Req 12.3-12.7). Bang `activity_log`.
//!
//! - `record` ghi mot dong (nguoi thuc hien, hanh dong, doi tuong, thoi diem).
//!   Loi ghi log KHONG lam hong hanh dong goc: `record` nuot loi va chi
//!   `tracing::warn!` (Req 12.3 + yeu cau "failures to log must not fail the
//!   action"). Khong co ham sua/xoa nao trong module nay (append-only).
//! - `model_type` thong nhat voi compatibility report: `App\Models\User`
//!   (causer), `App\Models\File` / `App\Models\Folder` (subject) (Req 12.7).
//! - `description` luu ten hanh dong (xem `ACTION_*`); `log_name` = `drive`.
//!   `subject_id` / `causer_id` la TEXT (ID da hinh la text trong
//!   spatie-laravel-activitylog).
//! - Duong ghi di qua `spatie-laravel-activitylog` (`ActivityLog`, provider
//!   `.without_migrations()`); duong doc giu SQL rieng vi `ActivityQuery` thieu
//!   sap xep giam dan, loc ngay/mo ta va join.
use laravel::db;
use laravel::time::Timestamp;
use serde_json::{Value, json};
use spatie_activitylog::{ActivityLog, ModelRef};

use crate::http::middleware::CLIENT_IP;
use crate::models::{File, Folder, User};
use crate::services::access_grants::{file_permissions, folder_permissions};
use crate::services::permissions;
use crate::services::share_links::ShareableKind;
use crate::services::team_scope::TeamScope;

pub const LOG_NAME: &str = "drive";

pub const CAUSER_TYPE_USER: &str = "App\\Models\\User";
pub const SUBJECT_TYPE_FILE: &str = "App\\Models\\File";
pub const SUBJECT_TYPE_FOLDER: &str = "App\\Models\\Folder";

pub const SUBJECT_TYPE_USER: &str = "App\\Models\\User";
pub const SUBJECT_TYPE_STORAGE_DISK: &str = "App\\Models\\StorageDisk";
pub const SUBJECT_TYPE_ROLE: &str = "Spatie\\Permission\\Models\\Role";
pub const SUBJECT_TYPE_PERMISSION: &str = "Spatie\\Permission\\Models\\Permission";

pub const ACTION_ROLE_CHANGED: &str = "role_changed";
pub const ACTION_USER_LOCKED: &str = "user_locked";
pub const ACTION_USER_UNLOCKED: &str = "user_unlocked";
pub const ACTION_USER_ACCESS_CHANGED: &str = "user_access_changed";
pub const ACTION_USER_ACCESS_EXPIRED: &str = "user_access_expired";
/// Bat hoac tat "Gioi han truy cap" cua mot thu muc.
pub const ACTION_ACCESS_RESTRICTED: &str = "access_restricted";
pub const ACTION_ROLE_CREATED: &str = "role_created";
pub const ACTION_ROLE_RENAMED: &str = "role_renamed";
pub const ACTION_ROLE_PERMISSIONS_SYNCED: &str = "role_permissions_synced";
pub const ACTION_ROLE_DELETED: &str = "role_deleted";
pub const ACTION_PERMISSION_DELETED: &str = "permission_deleted";
pub const ACTION_ACCOUNT_CREATED: &str = "account_created";
pub const ACTION_ACCOUNT_UPDATED: &str = "account_updated";
pub const ACTION_DRIVE_CREATED: &str = "drive_created";
pub const ACTION_DRIVE_MEMBER_ADDED: &str = "drive_member_added";
pub const ACTION_DRIVE_MEMBER_ROLE_CHANGED: &str = "drive_member_role_changed";
pub const ACTION_DRIVE_MEMBER_REMOVED: &str = "drive_member_removed";
pub const ACTION_CREATED: &str = "created";
pub const ACTION_RENAMED: &str = "renamed";
pub const ACTION_MOVED: &str = "moved";
pub const ACTION_DELETED: &str = "deleted";
pub const ACTION_RESTORED: &str = "restored";
pub const ACTION_SHARED: &str = "shared";
pub const ACTION_SHARE_REVOKED: &str = "share_revoked";
pub const ACTION_DOWNLOADED: &str = "downloaded";
/// Ghi de noi dung file (tao File_Version) — ngoai danh sach Req 12.3.
pub const ACTION_UPDATED: &str = "updated";

/// Hanh dong doi quyen cua ai do: dong nhat ky giu them dia chi IP cua nguoi lam.
const ACCESS_ACTIONS: &[&str] = &[
    ACTION_ROLE_CHANGED,
    ACTION_USER_LOCKED,
    ACTION_USER_UNLOCKED,
    ACTION_USER_ACCESS_CHANGED,
    ACTION_ROLE_CREATED,
    ACTION_ROLE_RENAMED,
    ACTION_ROLE_PERMISSIONS_SYNCED,
    ACTION_ROLE_DELETED,
    ACTION_PERMISSION_DELETED,
    ACTION_ACCOUNT_CREATED,
    ACTION_ACCOUNT_UPDATED,
    ACTION_DRIVE_CREATED,
    ACTION_DRIVE_MEMBER_ADDED,
    ACTION_DRIVE_MEMBER_ROLE_CHANGED,
    ACTION_DRIVE_MEMBER_REMOVED,
    ACTION_ACCESS_RESTRICTED,
    ACTION_SHARED,
    ACTION_SHARE_REVOKED,
];
/// Khoa giu IP trong `properties`; luc doc duoc tach ra `ActivityEntry::ip` nen khong lo o noi khac.
const IP_KEY: &str = "_ip";

/// So muc toi da moi trang va mac dinh.
pub const DEFAULT_PER_PAGE: i64 = 50;
pub const MAX_PER_PAGE: i64 = 200;

/// `model_type` cua doi tuong.
pub fn subject_type(kind: ShareableKind) -> &'static str {
    match kind {
        ShareableKind::File => SUBJECT_TYPE_FILE,
        ShareableKind::Folder => SUBJECT_TYPE_FOLDER,
    }
}

/// Nguoc lai cua `subject_type`: `file` / `folder` cho JSON tra ve.
pub fn subject_kind_name(model_type: &str) -> Option<&'static str> {
    match model_type {
        SUBJECT_TYPE_FILE => Some("file"),
        SUBJECT_TYPE_FOLDER => Some("folder"),
        _ => None,
    }
}

/// Mot dong nhat ky.
#[derive(Debug, Clone)]
pub struct ActivityEntry {
    pub id: u64,
    pub action: String,
    pub subject_type: Option<String>,
    pub subject_id: Option<String>,
    pub causer_id: Option<u64>,
    pub causer_name: Option<String>,
    pub causer_username: Option<String>,
    pub properties: Option<Value>,
    /// Chi `to_audit_json` tra ra; feed cua muc va trang quan ly khong bao gio co.
    pub ip: Option<String>,
    pub created_at: Timestamp,
}

impl ActivityEntry {
    /// JSON tra cho client.
    pub fn to_json(&self) -> Value {
        let subject_kind = self.subject_type.as_deref().and_then(subject_kind_name);
        json!({
            "id": self.id,
            "action": self.action,
            "subject_type": subject_kind,
            "subject_model": self.subject_type,
            "subject_id": self.subject_id.as_deref().and_then(|s| s.parse::<u64>().ok()),
            "causer": self.causer_id.map(|id| json!({
                "id": id,
                "name": self.causer_name,
                "username": self.causer_username,
            })),
            "properties": self.properties,
            "created_at": self.created_at,
        })
    }

    /// Nhu `to_json`, them dia chi IP: chi cho nhat ky kiem toan.
    pub fn to_audit_json(&self) -> Value {
        let mut value = self.to_json();
        value["ip"] = json!(self.ip);
        value
    }
}

/// Bo loc truy van. Truong `None` = khong loc.
#[derive(Debug, Clone, Default)]
pub struct ActivityFilter {
    pub actor_id: Option<u64>,
    pub action: Option<String>,
    pub subject: Option<(ShareableKind, u64)>,
    /// Loc theo loai doi tuong khi khong chi dinh id.
    pub subject_kind: Option<ShareableKind>,
    pub from: Option<Timestamp>,
    pub to: Option<Timestamp>,
    /// Chi muc nam trong cay cua cac drive nay. `None` = KHONG gioi han: duong doc cua manager
    /// bat buoc phai dat truong nay.
    pub team: Option<TeamScope>,
    /// Chi lay hanh dong co id nho hon (phan trang `since` cua client Nextcloud).
    pub before_id: Option<i64>,
}

/// Mot trang ket qua (`has_more` khi con trang sau).
#[derive(Debug, Clone)]
pub struct ActivityPage {
    pub entries: Vec<ActivityEntry>,
    pub page: i64,
    pub per_page: i64,
    pub has_more: bool,
}

pub struct ActivityLogService;

impl ActivityLogService {
    /// Ghi mot hanh dong; `causer_id` la `None` voi nguoi khong dang nhap
    /// (vd tai file qua Share_Link). Khong bao gio tra loi: loi chi duoc log.
    pub async fn record(
        causer_id: Option<u64>,
        action: &str,
        kind: ShareableKind,
        subject_id: u64,
        properties: Option<Value>,
    ) {
        if let Err(err) = Self::try_record(causer_id, action, kind, subject_id, properties).await {
            tracing::warn!(error = %err, action, subject_id, "activity log write failed; action not affected");
        }
    }

    pub async fn record_file(user: &User, action: &str, file_id: u64, properties: Option<Value>) {
        Self::record(Some(user.id), action, ShareableKind::File, file_id, properties).await;
    }

    pub async fn record_folder(user: &User, action: &str, folder_id: u64, properties: Option<Value>) {
        Self::record(Some(user.id), action, ShareableKind::Folder, folder_id, properties).await;
    }

    /// Ghi hanh dong len doi tuong bat ky (vd user). Nuot loi nhu `record`.
    pub async fn record_subject(
        causer_id: Option<u64>,
        action: &str,
        subject_type: &str,
        subject_id: u64,
        properties: Option<Value>,
    ) {
        if let Err(err) = Self::insert_row(causer_id, action, subject_type, subject_id, properties).await {
            tracing::warn!(error = %err, action, subject_id, "activity log write failed; action not affected");
        }
    }

    async fn try_record(
        causer_id: Option<u64>,
        action: &str,
        kind: ShareableKind,
        subject_id: u64,
        properties: Option<Value>,
    ) -> laravel::Result<()> {
        Self::insert_row(causer_id, action, subject_type(kind), subject_id, properties).await
    }

    async fn insert_row(
        causer_id: Option<u64>,
        action: &str,
        subject_model: &str,
        subject_id: u64,
        properties: Option<Value>,
    ) -> laravel::Result<()> {
        let logger = laravel::resolve::<ActivityLog>().await?;
        let mut properties = match properties {
            Some(Value::Object(map)) => map,
            Some(other) => serde_json::Map::from_iter([("value".to_string(), other)]),
            None => serde_json::Map::new(),
        };
        if ACCESS_ACTIONS.contains(&action)
            && let Some(ip) = laravel::context::get_hidden::<String>(CLIENT_IP)
        {
            properties.insert(IP_KEY.to_string(), json!(ip));
        }
        let pending = logger
            .activity()
            .in_log(LOG_NAME)
            .performed_on(ModelRef::new(subject_model, subject_id))
            .with_properties(properties)
            .event(action);
        let pending = match causer_id {
            Some(id) => pending.caused_by(ModelRef::new(CAUSER_TYPE_USER, id)),
            None => pending.caused_by_anonymous(),
        };
        pending.log(action).await?;
        Ok(())
    }

    /// Truy van co loc, moi nhat truoc (`created_at`, `id` giam dan).
    pub async fn query(filter: &ActivityFilter, page: i64, per_page: i64) -> laravel::Result<ActivityPage> {
        let page = page.max(1);
        let per_page = per_page.clamp(1, MAX_PER_PAGE);
        let fetch = per_page + 1;
        let offset = (page - 1) * per_page;

        // Gia tri rong = khong loc (cung kieu `quota`/`drive_views`: SQL tinh,
        // tham so rang buoc).
        let actor = filter.actor_id.map(|id| id.to_string()).unwrap_or_default();
        let action = filter.action.clone().unwrap_or_default();
        let (subject_type_value, subject_id_value) = match (filter.subject, filter.subject_kind) {
            (Some((kind, id)), _) => (subject_type(kind).to_string(), id.to_string()),
            (None, Some(kind)) => (subject_type(kind).to_string(), String::new()),
            (None, None) => (String::new(), String::new()),
        };
        let from: Timestamp = filter.from.unwrap_or_else(|| Timestamp::from_second(0).expect("epoch"));
        let to: Timestamp = filter
            .to
            .unwrap_or_else(|| Timestamp::from_second(253_402_207_200).expect("max timestamp"));

        let team = filter.team.clone().unwrap_or(TeamScope::All);
        let all = team.is_all();
        let drive_ids = team.drive_ids_for_sql();
        let before_id = filter.before_id.unwrap_or(i64::MAX);

        let rows = db::query!(
            "WITH RECURSIVE tree(id) AS ( \
               SELECT root_folder_id FROM shared_drives WHERE id IN ({...drive_ids}) \
               UNION SELECT c.id FROM folders c JOIN tree ON c.folder_id = tree.id) \
             SELECT a.id AS id, a.description AS description, a.subject_type AS subject_type, \
             a.subject_id AS subject_id, a.causer_id AS causer_id, a.properties AS properties, \
             a.created_at AS created_at, u.name AS causer_name, u.username AS causer_username \
             FROM activity_log a LEFT JOIN users u ON CAST(u.id AS TEXT) = a.causer_id \
             WHERE (CAST({actor} AS TEXT) = '' OR a.causer_id = {actor}) \
             AND (CAST({action} AS TEXT) = '' OR a.description = {action}) \
             AND (CAST({subject_type_value} AS TEXT) = '' OR a.subject_type = {subject_type_value}) \
             AND (CAST({subject_id_value} AS TEXT) = '' OR a.subject_id = {subject_id_value}) \
             AND ({all} \
               OR (a.subject_type = {SUBJECT_TYPE_FOLDER} AND a.subject_id IN (SELECT CAST(id AS TEXT) FROM tree)) \
               OR (a.subject_type = {SUBJECT_TYPE_FILE} AND a.subject_id IN \
                 (SELECT CAST(f.id AS TEXT) FROM files f JOIN tree ON tree.id = f.folder_id))) \
             AND a.created_at >= {from} AND a.created_at <= {to}              AND a.id < {before_id} \
             ORDER BY a.created_at DESC, a.id DESC LIMIT {fetch} OFFSET {offset}"
        )
        .select()
        .await?;

        let mut entries = Vec::with_capacity(rows.len());
        for row in &rows {
            let causer_id: Option<String> = row.try_get("causer_id")?;
            let mut properties: Option<Value> = row.try_get("properties")?;
            let ip = properties
                .as_mut()
                .and_then(Value::as_object_mut)
                .and_then(|map| map.remove(IP_KEY))
                .and_then(|ip| ip.as_str().map(str::to_owned));
            entries.push(ActivityEntry {
                id: row.try_get("id")?,
                action: row.try_get("description")?,
                subject_type: row.try_get("subject_type")?,
                subject_id: row.try_get("subject_id")?,
                causer_id: causer_id.and_then(|s| s.parse::<u64>().ok()),
                causer_name: row.try_get("causer_name")?,
                causer_username: row.try_get("causer_username")?,
                properties,
                ip,
                created_at: row.try_get("created_at")?,
            });
        }
        let has_more = i64::try_from(entries.len()).unwrap_or(i64::MAX) > per_page;
        entries.truncate(usize::try_from(per_page).unwrap_or(usize::MAX));
        Ok(ActivityPage {
            entries,
            page,
            per_page,
            has_more,
        })
    }

    /// Feed cua mot muc, moi nhat truoc (Req 12.4).
    pub async fn feed(kind: ShareableKind, subject_id: u64, page: i64, per_page: i64) -> laravel::Result<ActivityPage> {
        let filter = ActivityFilter {
            subject: Some((kind, subject_id)),
            ..ActivityFilter::default()
        };
        Self::query(&filter, page, per_page).await
    }

    /// User co the xem feed cua muc nay khong (Req 12.4): admin luon; nguoi
    /// khac can quyen `read` tren file (qua `file_permissions`) hoac folder.
    /// `NotFound` khi muc khong con trong DB va user khong phai admin.
    pub async fn can_view_feed(user: &User, kind: ShareableKind, subject_id: u64) -> laravel::Result<FeedAccess> {
        if permissions::has_role(user.id, "admin").await? {
            return Ok(FeedAccess::Allowed);
        }
        match kind {
            ShareableKind::File => {
                let Some(file) = File::find_with_trashed(subject_id).await? else {
                    return Ok(FeedAccess::NotFound);
                };
                Ok(if file_permissions(user.id, &file).await?.read {
                    FeedAccess::Allowed
                } else {
                    FeedAccess::Forbidden
                })
            }
            ShareableKind::Folder => {
                if Folder::find_with_trashed(subject_id).await?.is_none() {
                    return Ok(FeedAccess::NotFound);
                }
                Ok(if folder_permissions(user.id, subject_id).await?.read {
                    FeedAccess::Allowed
                } else {
                    FeedAccess::Forbidden
                })
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedAccess {
    Allowed,
    Forbidden,
    NotFound,
}
