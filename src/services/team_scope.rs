//! Du lieu ma mot nguoi duoc xem tren cac trang Quan ly (docs/ke-hoach-nhom-quan-ly.md).
//!
//! Nhom = cac shared drive ma Manager giu `Folder.{root}.admin`. Mot muc thuoc nhom khi thu muc
//! cua no nam trong cay cua folder goc, khong dua vao role tung folder con: di chuyen thu muc
//! khong gan lai role.
use std::collections::BTreeSet;

use laravel::db;
use sha2::{Digest, Sha256};

use crate::models::ROLES;
use crate::services::permissions;
use crate::services::role_policy::{GlobalRole, RolePolicy};
use crate::services::shared_drives::SharedDriveService;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TeamScope {
    /// Admin: toan he thong.
    All,
    /// Cac drive da sap xep; rong = khong thay gi.
    Drives(Vec<u64>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountAccess {
    /// Khong phai thanh vien drive nao trong pham vi.
    Hidden,
    /// Thanh vien, nhung chi admin duoc sua tai khoan.
    Protected,
    Manageable,
}

impl TeamScope {
    pub async fn for_user(user_id: u64) -> laravel::Result<Self> {
        Self::for_role(user_id, RolePolicy::role_of(user_id).await?).await
    }

    pub async fn for_role(user_id: u64, role: GlobalRole) -> laravel::Result<Self> {
        Ok(match role {
            GlobalRole::Admin => Self::All,
            GlobalRole::Manager => {
                let mut ids: Vec<u64> = RolePolicy::managed_drive_ids(user_id).await?.into_iter().collect();
                ids.sort_unstable();
                Self::Drives(ids)
            }
            GlobalRole::Member => Self::Drives(Vec::new()),
        })
    }

    pub fn is_all(&self) -> bool {
        matches!(self, Self::All)
    }

    /// Manager chua duoc giao drive nao.
    pub fn is_empty(&self) -> bool {
        matches!(self, Self::Drives(ids) if ids.is_empty())
    }

    pub fn contains_drive(&self, drive_id: u64) -> bool {
        match self {
            Self::All => true,
            Self::Drives(ids) => ids.contains(&drive_id),
        }
    }

    /// Nguoi goi lam duoc gi voi tai khoan `user_id`: phai la thanh vien cua mot drive trong pham vi
    /// (role tren folder goc). Khong ai o day duoc dung toi tai khoan co quyen quan tri, ke ca quan
    /// tri mot drive khac: dat lai mat khau cua ho la co luon quyen do.
    pub async fn account_access(&self, user_id: u64) -> laravel::Result<AccountAccess> {
        let held: BTreeSet<String> = permissions::role_names(user_id).await?.into_iter().collect();
        let drives = SharedDriveService::list().await?;
        let holds = |root: u64, role: &str| held.contains(&format!("Folder.{root}.{role}"));
        let in_scope = drives
            .iter()
            .filter(|drive| self.contains_drive(drive.id))
            .any(|drive| ROLES.iter().any(|role| holds(drive.root_folder_id, role)));
        if !in_scope {
            return Ok(AccountAccess::Hidden);
        }
        let protected = held.contains("admin")
            || held.contains("manager")
            || drives.iter().any(|drive| holds(drive.root_folder_id, "admin"));
        Ok(if protected {
            AccountAccess::Protected
        } else {
            AccountAccess::Manageable
        })
    }

    /// Id drive de dua vao `IN ({...ids})`. Khong bao gio rong (`db::query!` bao loi voi danh sach
    /// rong): 0 khong khop drive nao.
    pub fn drive_ids_for_sql(&self) -> Vec<u64> {
        match self {
            Self::Drives(ids) if !ids.is_empty() => ids.clone(),
            _ => vec![0],
        }
    }

    /// Phan cuoi cua khoa cache: hai pham vi khac nhau khong bao gio dung chung so lieu.
    pub fn cache_key(&self) -> String {
        match self {
            Self::All => "all".to_string(),
            Self::Drives(ids) => {
                let joined = ids.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
                hex::encode(Sha256::digest(joined.as_bytes()))
            }
        }
    }

    /// Thanh vien cac drive, tru admin toan cuc. `None` = moi nguoi dung.
    pub async fn member_ids(&self) -> laravel::Result<Option<Vec<u64>>> {
        if self.is_all() {
            return Ok(None);
        }
        let drive_ids = self.drive_ids_for_sql();
        let mut roles = Vec::new();
        for row in db::query!("SELECT root_folder_id FROM shared_drives WHERE id IN ({...drive_ids})")
            .select()
            .await?
        {
            let root: u64 = row.try_get("root_folder_id")?;
            roles.extend(ROLES.map(|role| format!("Folder.{root}.{role}")));
        }
        let mut members: BTreeSet<u64> = permissions::user_ids_with_any_role(&roles).await?.into_iter().collect();
        for admin in permissions::user_ids_with_role("admin").await? {
            members.remove(&admin);
        }
        Ok(Some(members.into_iter().collect()))
    }

    /// Share link tro toi muc trong cay, bat ke ai tao. `None` = moi link.
    pub async fn share_link_ids(&self) -> laravel::Result<Option<Vec<u64>>> {
        if self.is_all() {
            return Ok(None);
        }
        let drive_ids = self.drive_ids_for_sql();
        db::query!(
            "WITH RECURSIVE tree(id) AS ( \
               SELECT root_folder_id FROM shared_drives WHERE id IN ({...drive_ids}) \
               UNION SELECT c.id FROM folders c JOIN tree ON c.folder_id = tree.id) \
             SELECT s.id FROM share_links s \
             WHERE (s.shareable_type = 'folder' AND s.shareable_id IN (SELECT id FROM tree)) \
             OR (s.shareable_type = 'file' AND s.shareable_id IN \
               (SELECT f.id FROM files f JOIN tree ON tree.id = f.folder_id))"
        )
        .select()
        .await?
        .iter()
        .map(|row| row.try_get::<u64>("id"))
        .collect::<laravel::Result<Vec<u64>>>()
        .map(Some)
    }
}
