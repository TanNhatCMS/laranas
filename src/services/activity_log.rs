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
//!   laravel-activitylog-rust).
use laravel::db::{self, values};
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::models::{File, Folder, User};
use crate::services::permissions;
use crate::services::share_links::{ShareableKind, file_permissions};

pub const LOG_NAME: &str = "drive";

pub const CAUSER_TYPE_USER: &str = "App\\Models\\User";
pub const SUBJECT_TYPE_FILE: &str = "App\\Models\\File";
pub const SUBJECT_TYPE_FOLDER: &str = "App\\Models\\Folder";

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
    pub id: i64,
    pub action: String,
    pub subject_type: Option<String>,
    pub subject_id: Option<String>,
    pub causer_id: Option<i64>,
    pub causer_name: Option<String>,
    pub causer_username: Option<String>,
    pub properties: Option<Value>,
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
            "subject_id": self.subject_id.as_deref().and_then(|s| s.parse::<i64>().ok()),
            "causer": self.causer_id.map(|id| json!({
                "id": id,
                "name": self.causer_name,
                "username": self.causer_username,
            })),
            "properties": self.properties,
            "created_at": self.created_at,
        })
    }
}

/// Bo loc truy van. Truong `None` = khong loc.
#[derive(Debug, Clone, Default)]
pub struct ActivityFilter {
    pub actor_id: Option<i64>,
    pub action: Option<String>,
    pub subject: Option<(ShareableKind, i64)>,
    /// Loc theo loai doi tuong khi khong chi dinh id.
    pub subject_kind: Option<ShareableKind>,
    pub from: Option<Timestamp>,
    pub to: Option<Timestamp>,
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
        causer_id: Option<i64>,
        action: &str,
        kind: ShareableKind,
        subject_id: i64,
        properties: Option<Value>,
    ) {
        if let Err(err) = Self::try_record(causer_id, action, kind, subject_id, properties).await {
            tracing::warn!(error = %err, action, subject_id, "activity log write failed; action not affected");
        }
    }

    pub async fn record_file(user: &User, action: &str, file_id: i64, properties: Option<Value>) {
        Self::record(Some(user.id), action, ShareableKind::File, file_id, properties).await;
    }

    pub async fn record_folder(user: &User, action: &str, folder_id: i64, properties: Option<Value>) {
        Self::record(Some(user.id), action, ShareableKind::Folder, folder_id, properties).await;
    }

    async fn try_record(
        causer_id: Option<i64>,
        action: &str,
        kind: ShareableKind,
        subject_id: i64,
        properties: Option<Value>,
    ) -> laravel::Result<()> {
        let now: Timestamp = laravel::now().into();
        let causer_type: Option<String> = causer_id.map(|_| CAUSER_TYPE_USER.to_string());
        let causer: Option<String> = causer_id.map(|id| id.to_string());
        db::table("activity_log")
            .insert(values! {
                log_name: LOG_NAME.to_string(),
                description: action.to_string(),
                subject_type: subject_type(kind).to_string(),
                subject_id: subject_id.to_string(),
                causer_type: causer_type,
                causer_id: causer,
                properties: properties,
                created_at: now,
                updated_at: now,
            })
            .await?;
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

        let rows = db::query!(
            "SELECT a.id AS id, a.description AS description, a.subject_type AS subject_type, \
             a.subject_id AS subject_id, a.causer_id AS causer_id, a.properties AS properties, \
             a.created_at AS created_at, u.name AS causer_name, u.username AS causer_username \
             FROM activity_log a LEFT JOIN users u ON CAST(u.id AS TEXT) = a.causer_id \
             WHERE ({actor} = '' OR a.causer_id = {actor}) \
             AND ({action} = '' OR a.description = {action}) \
             AND ({subject_type_value} = '' OR a.subject_type = {subject_type_value}) \
             AND ({subject_id_value} = '' OR a.subject_id = {subject_id_value}) \
             AND a.created_at >= {from} AND a.created_at <= {to} \
             ORDER BY a.created_at DESC, a.id DESC LIMIT {fetch} OFFSET {offset}"
        )
        .select()
        .await?;

        let mut entries = Vec::with_capacity(rows.len());
        for row in &rows {
            let causer_id: Option<String> = row.try_get("causer_id")?;
            entries.push(ActivityEntry {
                id: row.try_get("id")?,
                action: row.try_get("description")?,
                subject_type: row.try_get("subject_type")?,
                subject_id: row.try_get("subject_id")?,
                causer_id: causer_id.and_then(|s| s.parse::<i64>().ok()),
                causer_name: row.try_get("causer_name")?,
                causer_username: row.try_get("causer_username")?,
                properties: row.try_get("properties")?,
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
    pub async fn feed(kind: ShareableKind, subject_id: i64, page: i64, per_page: i64) -> laravel::Result<ActivityPage> {
        let filter = ActivityFilter {
            subject: Some((kind, subject_id)),
            ..ActivityFilter::default()
        };
        Self::query(&filter, page, per_page).await
    }

    /// User co the xem feed cua muc nay khong (Req 12.4): admin luon; nguoi
    /// khac can quyen `read` tren file (qua `file_permissions`) hoac folder.
    /// `NotFound` khi muc khong con trong DB va user khong phai admin.
    pub async fn can_view_feed(user: &User, kind: ShareableKind, subject_id: i64) -> laravel::Result<FeedAccess> {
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
                Ok(if permissions::folder_permissions(user.id, subject_id).await?.read {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_types_follow_laravel_convention() {
        assert_eq!(subject_type(ShareableKind::File), "App\\Models\\File");
        assert_eq!(subject_type(ShareableKind::Folder), "App\\Models\\Folder");
        assert_eq!(CAUSER_TYPE_USER, permissions::MODEL_TYPE);
    }

    #[test]
    fn subject_kind_round_trips() {
        assert_eq!(subject_kind_name(SUBJECT_TYPE_FILE), Some("file"));
        assert_eq!(subject_kind_name(SUBJECT_TYPE_FOLDER), Some("folder"));
        assert_eq!(subject_kind_name("x"), None);
    }
}
