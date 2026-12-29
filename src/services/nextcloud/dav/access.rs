//! Quyền của một user đối với cây DAV, tải một lần mỗi request rồi tra trong bộ nhớ.

use std::collections::HashMap;

use crate::models::{Folder, User};
use crate::services::permissions::{self, FolderPermissions};

/// Một mục ở gốc `/files/{user}/`: folder và tên client nhìn thấy.
#[derive(Debug, Clone)]
pub struct RootEntry {
    pub folder: Folder,
    pub name: String,
}

/// Trạng thái quyền của `user` trên các folder (docs/spec-nextcloud-compat.md §6).
///
/// - Admin toàn cầu: thấy và làm được mọi thứ; gốc DAV là các con của `Home`.
/// - Người khác: chỉ thấy folder mình có **vai trò** `Folder.{id}.{admin|editor|viewer}`
///   (đủ 4 quyền theo permission gắn cho vai trò). Gốc DAV là các folder có vai trò cao
///   nhất — cha của nó mình không có vai trò — giống trang "Thư mục của tôi" trên web,
///   vì member không đọc được `Home` nên không đi xuyên từ `Home` xuống được.
pub struct Access {
    pub user: User,
    pub is_admin: bool,
    /// Folder id → tên vai trò (`admin` | `editor` | `viewer`).
    pub roles: HashMap<u64, String>,
    perms: HashMap<u64, FolderPermissions>,
}

impl Access {
    pub async fn load(user: &User) -> laravel::Result<Self> {
        let is_admin = user.has_role("admin").await?;
        let mut roles = HashMap::new();
        if !is_admin {
            for role in user.role_names().await? {
                let parts: Vec<&str> = role.split('.').collect();
                if let [_, id, name @ ("admin" | "editor" | "viewer")] = parts.as_slice()
                    && let Ok(id) = id.parse::<u64>()
                {
                    roles.insert(id, (*name).to_string());
                }
            }
        }
        let perms = if is_admin {
            HashMap::new()
        } else {
            permissions::all_folder_permissions(user.id).await?
        };
        Ok(Self {
            user: user.clone(),
            is_admin,
            roles,
            perms,
        })
    }

    /// Bốn quyền trên folder (admin toàn cầu: đủ 4).
    pub fn permissions(&self, folder_id: u64) -> FolderPermissions {
        match self.perms.get(&folder_id) {
            Some(perms) => *perms,
            None if self.is_admin => FolderPermissions::all_true(),
            None => FolderPermissions {
                create: false,
                read: false,
                update: false,
                delete: false,
            },
        }
    }

    pub fn may(&self, folder_id: u64, pick: impl Fn(&FolderPermissions) -> bool) -> bool {
        self.is_admin || pick(&self.permissions(folder_id))
    }

    /// User có vai trò admin trên folder (được chia sẻ lại).
    pub fn is_folder_admin(&self, folder_id: u64) -> bool {
        self.is_admin || self.roles.get(&folder_id).is_some_and(|role| role == "admin")
    }

    /// Folder hiện được liệt kê và đi vào: admin luôn được; người khác cần vai trò kèm `read`.
    pub fn can_enter(&self, folder: &Folder) -> bool {
        self.is_admin || (self.roles.contains_key(&folder.id) && self.may(folder.id, |perms| perms.read))
    }

    /// Các mục ở gốc DAV, sắp theo id; folder trùng tên có hậu số ` (2)`, ` (3)`… như
    /// Nextcloud đặt tên các lượt chia sẻ trùng nhau.
    pub async fn root_entries(&self) -> laravel::Result<Vec<RootEntry>> {
        let folders = if self.is_admin {
            let Some(home) = Folder::home().await? else {
                return Ok(Vec::new());
            };
            Folder::children_alive(home.id).await?
        } else {
            let ids: Vec<u64> = self.roles.keys().copied().collect();
            if ids.is_empty() {
                return Ok(Vec::new());
            }
            Folder::query()
                .filter(Folder::deleted_at.is_null() & Folder::id.is_in(&ids))
                .order_by(Folder::id)
                .get()
                .await?
                .into_iter()
                // Chỉ giữ folder có vai trò cao nhất: cha không có vai trò.
                .filter(|folder| !folder.folder_id.is_some_and(|parent| self.roles.contains_key(&parent)))
                .collect()
        };
        let mut seen = HashMap::new();
        Ok(folders
            .into_iter()
            .map(|folder| {
                let count = seen.entry(folder.name.clone()).or_insert(0usize);
                *count += 1;
                let name = if *count == 1 {
                    folder.name.clone()
                } else {
                    format!("{} ({count})", folder.name)
                };
                RootEntry { folder, name }
            })
            .collect())
    }
}
