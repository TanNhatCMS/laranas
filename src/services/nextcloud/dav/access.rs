//! Quyền của một user đối với cây DAV, tải một lần mỗi request rồi tra trong bộ nhớ.

use std::collections::{HashMap, HashSet};

use crate::models::{File, Folder, User};
use crate::services::access_grants::{self, FolderPermissions, Relation};

/// Một mục ở gốc `/files/{user}/`: folder và tên client nhìn thấy.
#[derive(Debug, Clone)]
pub struct RootEntry {
    pub folder: Folder,
    pub name: String,
}

/// File được chia sẻ thẳng, nằm ở gốc `/files/{user}/` vì người dùng không vào được folder chứa nó.
#[derive(Debug, Clone)]
pub struct RootFile {
    pub file: File,
    pub name: String,
}

/// Trạng thái quyền của `user` trên các folder (docs/spec-nextcloud-compat.md §6).
///
/// - Admin toàn cầu: thấy và làm được mọi thứ; gốc DAV là các con của `Home`.
/// - Người khác: chỉ thấy folder họ vào được theo `services::access_grants`. Gốc DAV là các
///   folder cao nhất trong số đó — cha của nó họ không vào được — giống trang "Thư mục của
///   tôi" trên web, vì member không đọc được `Home` nên không đi xuyên từ `Home` xuống được.
///   Tệp được chia sẻ thẳng mà thư mục chứa nó họ không vào được cũng nằm ở gốc.
pub struct Access {
    pub user: User,
    pub is_admin: bool,
    /// Folder id → quan hệ hiệu lực.
    pub folders: HashMap<u64, Relation>,
    /// File id → quan hệ cấp thẳng trên file.
    pub files: HashMap<u64, Relation>,
}

impl Access {
    pub async fn load(user: &User) -> laravel::Result<Self> {
        let is_admin = user.has_role("admin").await?;
        let (folders, files) = if is_admin {
            (HashMap::new(), HashMap::new())
        } else {
            (
                access_grants::folder_relations(user.id).await?,
                access_grants::file_relations(user.id).await?,
            )
        };
        Ok(Self {
            user: user.clone(),
            is_admin,
            folders,
            files,
        })
    }

    fn of(&self, relation: Option<Relation>) -> FolderPermissions {
        if self.is_admin {
            return FolderPermissions::all_true();
        }
        relation.map_or(FolderPermissions::NONE, Relation::permissions)
    }

    /// Bốn quyền trên folder (admin toàn cầu: đủ 4).
    pub fn permissions(&self, folder_id: u64) -> FolderPermissions {
        self.of(self.folders.get(&folder_id).copied())
    }

    /// Bốn quyền trên file: từ folder chứa nó và từ quan hệ cấp thẳng.
    pub fn file_permissions(&self, file: &File) -> FolderPermissions {
        self.of(self
            .folders
            .get(&file.folder_id)
            .copied()
            .max(self.files.get(&file.id).copied()))
    }

    pub fn may(&self, folder_id: u64, pick: impl Fn(&FolderPermissions) -> bool) -> bool {
        pick(&self.permissions(folder_id))
    }

    pub fn may_file(&self, file: &File, pick: impl Fn(&FolderPermissions) -> bool) -> bool {
        pick(&self.file_permissions(file))
    }

    /// User là admin của folder (được chia sẻ lại).
    pub fn is_folder_admin(&self, folder_id: u64) -> bool {
        self.is_admin || self.folders.get(&folder_id) == Some(&Relation::Admin)
    }

    /// Folder hiện được liệt kê và đi vào.
    pub fn can_enter(&self, folder: &Folder) -> bool {
        self.may(folder.id, |perms| perms.read)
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
            let ids: Vec<u64> = self.folders.keys().copied().collect();
            if ids.is_empty() {
                return Ok(Vec::new());
            }
            Folder::query()
                .filter(Folder::deleted_at.is_null() & Folder::id.is_in(&ids))
                .order_by(Folder::id)
                .get()
                .await?
                .into_iter()
                // Chỉ giữ folder cao nhất: cha không vào được.
                .filter(|folder| {
                    !folder
                        .folder_id
                        .is_some_and(|parent| self.folders.contains_key(&parent))
                })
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

    /// Các file được chia sẻ thẳng ở gốc DAV, sắp theo id. Tên trùng với mục khác ở gốc có hậu số
    /// trước đuôi file: `báo cáo (2).docx`.
    pub async fn root_files(&self) -> laravel::Result<Vec<RootFile>> {
        if self.files.is_empty() {
            return Ok(Vec::new());
        }
        let ids: Vec<u64> = self.files.keys().copied().collect();
        let files = File::query()
            .filter(File::deleted_at.is_null() & File::id.is_in(&ids) & File::file_type.ne("link"))
            .order_by(File::id)
            .get()
            .await?;
        let mut taken: HashSet<String> = self.root_entries().await?.into_iter().map(|entry| entry.name).collect();
        let mut out = Vec::new();
        for file in files {
            if self.folders.contains_key(&file.folder_id) || Folder::find_alive(file.folder_id).await?.is_none() {
                continue;
            }
            let original = file.name.clone().unwrap_or_default();
            let (stem, extension) = match original.rfind('.') {
                Some(dot) if dot > 0 => original.split_at(dot),
                _ => (original.as_str(), ""),
            };
            let mut name = original.clone();
            let mut count = 1;
            while !taken.insert(name.clone()) {
                count += 1;
                name = format!("{stem} ({count}){extension}");
            }
            out.push(RootFile { file, name });
        }
        Ok(out)
    }
}
