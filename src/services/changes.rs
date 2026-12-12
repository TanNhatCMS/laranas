//! Nhat ky thay doi va optimistic lock cho dong bo (docs/ke-hoach-delta-sync.md, P3).
//!
//! - `files.version` la etag: `claim_file` tang no TRUOC khi sua file, chi khi
//!   `base_version` (neu client gui) con khop. Hai request cung `base_version`
//!   thi request sau nhan `VersionConflict` (409). Thao tac loi sau `claim_file`
//!   van de version tang: client chi dung no de so sanh, khong dem.
//! - Moi thao tac tren file/folder ghi dung MOT dong `changes` (`record_*`), ngay
//!   sau thao tac, nhu activity log. `id` cua dong la cursor cho client.
//! - Dong cua file mang folder chua file (va folder cu khi di chuyen); dong cua
//!   folder mang chinh id folder do. `since` chi tra dong ma user doc duoc mot
//!   trong hai folder.
use std::collections::HashSet;

use laravel::db;
use laravel::time::{Timestamp, ToSpan};
use serde::Serialize;

use crate::models::{Folder, User};
use crate::services::permissions;

/// So dong toi da moi lan doc.
pub const MAX_CHANGES: i64 = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeAction {
    Created,
    Updated,
    Renamed,
    Moved,
    Trashed,
    Restored,
    Deleted,
}

impl ChangeAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Updated => "updated",
            Self::Renamed => "renamed",
            Self::Moved => "moved",
            Self::Trashed => "trashed",
            Self::Restored => "restored",
            Self::Deleted => "deleted",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Change {
    pub id: u64,
    pub folder_id: u64,
    pub previous_folder_id: Option<u64>,
    /// Cha cua folder thay doi (NULL voi file).
    pub parent_folder_id: Option<u64>,
    pub item_type: String,
    pub item_id: u64,
    pub action: String,
    pub version: Option<i64>,
    pub actor_id: Option<u64>,
    pub created_at: Timestamp,
}

/// `base_version` khong khop `files.version` hien tai.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VersionConflict {
    pub current_version: i64,
}

struct NewChange<'a> {
    actor_id: Option<u64>,
    action: ChangeAction,
    item_type: &'a str,
    item_id: u64,
    folder_id: u64,
    previous_folder_id: Option<u64>,
    parent_folder_id: Option<u64>,
    version: Option<i64>,
}

fn row_to_change(row: &db::Row) -> laravel::Result<Change> {
    Ok(Change {
        id: row.try_get("id")?,
        folder_id: row.try_get("folder_id")?,
        previous_folder_id: row.try_get("previous_folder_id")?,
        parent_folder_id: row.try_get("parent_folder_id")?,
        item_type: row.try_get("item_type")?,
        item_id: row.try_get("item_id")?,
        action: row.try_get("action")?,
        version: row.try_get("version")?,
        actor_id: row.try_get("actor_id")?,
        created_at: row.try_get("created_at")?,
    })
}

pub struct Changes;

impl Changes {
    /// Tang `files.version` neu `base` (khi co) bang version hien tai; tra
    /// version moi. File khong ton tai cung tra `VersionConflict` voi 0.
    pub async fn claim_file(file_id: u64, base: Option<i64>) -> laravel::Result<Result<i64, VersionConflict>> {
        let claimed =
            match base {
                Some(base) => db::query!(
                    "UPDATE files SET version = version + 1 WHERE id = {file_id} AND version = {base} RETURNING version"
                )
                .scalar::<i64>()
                .await?,
                None => {
                    db::query!("UPDATE files SET version = version + 1 WHERE id = {file_id} RETURNING version")
                        .scalar::<i64>()
                        .await?
                }
            };
        if let Some(version) = claimed {
            return Ok(Ok(version));
        }
        let current_version = db::query!("SELECT version FROM files WHERE id = {file_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        Ok(Err(VersionConflict { current_version }))
    }

    /// Ghi thay doi cua file. `version` la `files.version` luc ghi (None khi
    /// file da bi xoa vinh vien).
    pub async fn record_file(
        actor_id: Option<u64>,
        action: ChangeAction,
        file_id: u64,
        folder_id: u64,
        previous_folder_id: Option<u64>,
    ) -> laravel::Result<u64> {
        let version = db::query!("SELECT version FROM files WHERE id = {file_id}")
            .scalar::<i64>()
            .await?;
        Self::insert(NewChange {
            actor_id,
            action,
            item_type: "file",
            item_id: file_id,
            folder_id,
            previous_folder_id,
            parent_folder_id: None,
            version,
        })
        .await
    }

    /// Ghi thay doi cua folder. `folder.folder_id` (cha hien tai) de nguoi xem
    /// folder cha cung thay; `previous_parent` la cha cu khi di chuyen.
    pub async fn record_folder(
        actor_id: Option<u64>,
        action: ChangeAction,
        folder: &Folder,
        previous_parent: Option<u64>,
    ) -> laravel::Result<u64> {
        Self::insert(NewChange {
            actor_id,
            action,
            item_type: "folder",
            item_id: folder.id,
            folder_id: folder.id,
            previous_folder_id: previous_parent,
            parent_folder_id: folder.folder_id,
            version: None,
        })
        .await
    }

    async fn insert(change: NewChange<'_>) -> laravel::Result<u64> {
        let NewChange {
            actor_id,
            action,
            item_type,
            item_id,
            folder_id,
            previous_folder_id,
            parent_folder_id,
            version,
        } = change;
        let action = action.as_str();
        let id = db::query!(
            "INSERT INTO changes \
             (folder_id, previous_folder_id, parent_folder_id, item_type, item_id, action, version, actor_id) \
             VALUES ({folder_id}, {previous_folder_id}, {parent_folder_id}, {item_type}, {item_id}, {action}, \
             {version}, {actor_id}) RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::Error::msg("changes insert returned no id"))?;
        Ok(id as u64)
    }

    /// Xoa dong `changes` tao truoc `retention_days` ngay (P6) va ghi moc vao
    /// `change_prunes`. Tra so dong da xoa.
    pub async fn prune(retention_days: i64) -> laravel::Result<u64> {
        let now: Timestamp = laravel::now().into();
        let cutoff = now
            .checked_sub((retention_days.max(0) * 24).hours())
            .map_err(|err| laravel::Error::msg(format!("cannot compute changes cutoff: {err}")))?;
        let Some(through) = db::query!("SELECT MAX(id) FROM changes WHERE created_at < {cutoff}")
            .scalar::<Option<i64>>()
            .await?
            .flatten()
        else {
            return Ok(0);
        };
        db::transaction(async |_tx| {
            let deleted = db::query!("DELETE FROM changes WHERE id <= {through}").update().await?;
            let count = deleted as i64;
            db::query!(
                "INSERT INTO change_prunes (pruned_through, deleted, created_at) VALUES ({through}, {count}, {now})"
            )
            .insert()
            .await?;
            Ok(deleted)
        })
        .await
    }

    /// Moi dong `changes` co `id` toi day da bi xoa (0 khi chua prune lan nao).
    /// Cursor nho hon gia tri nay da mat thay doi: client phai dong bo lai.
    pub async fn pruned_through() -> laravel::Result<u64> {
        let id = db::query!("SELECT COALESCE(MAX(pruned_through), 0) FROM change_prunes")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        Ok(id as u64)
    }

    /// Cursor moi nhat (0 khi chua co thay doi): client bat dau tu day.
    pub async fn latest_cursor() -> laravel::Result<u64> {
        let id = db::query!("SELECT COALESCE(MAX(id), 0) FROM changes")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        Ok(id as u64)
    }

    /// Cac thay doi sau `cursor` ma `user` doc duoc, tang dan theo id, toi da
    /// `limit` (1..=`MAX_CHANGES`).
    pub async fn since(user: &User, cursor: u64, limit: i64) -> laravel::Result<Vec<Change>> {
        let limit = limit.clamp(1, MAX_CHANGES);
        let rows = match Self::readable_folders(user).await? {
            None => db::query!(
                "SELECT id, folder_id, previous_folder_id, parent_folder_id, item_type, item_id, action, version, actor_id, created_at \
                     FROM changes WHERE id > {cursor} ORDER BY id LIMIT {limit}"
            )
            .select()
            .await?,
            Some(folders) if folders.is_empty() => return Ok(Vec::new()),
            Some(folders) => {
                let folders: Vec<u64> = folders.into_iter().collect();
                db::query!(
                    "SELECT id, folder_id, previous_folder_id, parent_folder_id, item_type, item_id, action, version, actor_id, created_at \
                     FROM changes WHERE id > {cursor} \
                     AND (folder_id IN ({...folders}) OR previous_folder_id IN ({...folders}) \
                     OR parent_folder_id IN ({...folders})) \
                     ORDER BY id LIMIT {limit}"
                )
                .select()
                .await?
            }
        };
        rows.iter().map(row_to_change).collect()
    }

    /// Folder (ke ca trong thung rac) ma user co quyen `read`; `None` = admin
    /// toan cuc, doc tat ca.
    pub async fn readable_folders(user: &User) -> laravel::Result<Option<HashSet<u64>>> {
        if user.has_role("admin").await? {
            return Ok(None);
        }
        let mut folders = HashSet::new();
        for role in user.role_names().await? {
            let mut parts = role.split('.');
            let (Some("Folder"), Some(id)) = (parts.next(), parts.next()) else {
                continue;
            };
            let Ok(folder_id) = id.parse::<u64>() else {
                continue;
            };
            if !folders.contains(&folder_id)
                && permissions::has_permission(user.id, &format!("Folder.{folder_id}.read")).await?
            {
                folders.insert(folder_id);
            }
        }
        Ok(Some(folders))
    }
}
