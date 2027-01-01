//! Property của một mục trong multistatus, với dữ liệu lấy theo lô.

use std::collections::{HashMap, HashSet};

use laravel::db;
use laravel::time::Timestamp;
use sha2::{Digest, Sha256};

use super::access::{Access, RootEntry, RootFile};
use super::xml::{NS_DAV, NS_NC, NS_OC, PropName, PropValue, Requested};
use crate::models::{File, Folder, User};
use crate::services::drive_views::DriveViews;
use crate::services::nextcloud::INSTANCE_ID;

/// Một mục cần dựng property.
#[expect(
    clippy::large_enum_variant,
    reason = "File/Folder được giữ thoáng qua mỗi request; boxing sẽ lan vào mọi match của module"
)]
pub enum Item {
    /// Gốc DAV; với admin là `Home` (kèm id), với member là danh sách các mục ở gốc.
    Root {
        home_id: Option<u64>,
        entries: Vec<RootEntry>,
        files: Vec<RootFile>,
    },
    Folder(Folder),
    File(File),
}

/// Số liệu của cả cây dưới một folder.
#[derive(Debug, Clone, Copy, Default)]
pub struct FolderStat {
    pub size: i64,
    pub files: i64,
    /// Mốc thay đổi mới nhất trong cây (file hoặc folder).
    pub latest: Option<Timestamp>,
}

/// Dữ liệu lấy một lần cho cả danh sách, để mỗi property không phải hỏi DB riêng.
pub struct Listing {
    pub access: Access,
    pub stats: HashMap<u64, FolderStat>,
    pub stars: HashSet<(String, u64)>,
    pub users: HashMap<u64, User>,
    /// Số bình luận chưa đọc của từng file (`oc:comments-unread`, NC-17).
    pub unread: HashMap<u64, i64>,
}

/// Các property LaraNAS trả khi client không ghi rõ (`allprop`).
const ALL_PROPS: [(&str, &str); 21] = [
    (NS_DAV, "displayname"),
    (NS_DAV, "getlastmodified"),
    (NS_DAV, "creationdate"),
    (NS_DAV, "getetag"),
    (NS_DAV, "resourcetype"),
    (NS_DAV, "getcontentlength"),
    (NS_DAV, "getcontenttype"),
    (NS_OC, "id"),
    (NS_OC, "fileid"),
    (NS_OC, "permissions"),
    (NS_OC, "size"),
    (NS_OC, "favorite"),
    (NS_OC, "owner-id"),
    (NS_OC, "owner-display-name"),
    (NS_OC, "comments-unread"),
    (NS_NC, "has-preview"),
    (NS_NC, "is-encrypted"),
    (NS_NC, "mount-type"),
    (NS_NC, "hidden"),
    (NS_NC, "creation_time"),
    (NS_NC, "upload_time"),
];

impl Listing {
    /// Tải dữ liệu theo lô cho `items` với quyền đã đọc trong `access`.
    pub async fn load<'a>(access: Access, items: impl IntoIterator<Item = &'a Item>) -> laravel::Result<Self> {
        let mut folder_ids = Vec::new();
        let mut user_ids = Vec::new();
        let mut file_ids = Vec::new();
        for item in items {
            match item {
                Item::Root { home_id, entries, .. } => {
                    folder_ids.extend(home_id.iter().copied());
                    folder_ids.extend(entries.iter().map(|entry| entry.folder.id));
                }
                Item::Folder(folder) => folder_ids.push(folder.id),
                Item::File(file) => {
                    folder_ids.push(file.folder_id);
                    user_ids.push(file.user_id);
                    file_ids.push(file.id);
                }
            }
        }
        let stats = folder_stats(&folder_ids).await?;
        let stars = DriveViews::starred_keys(access.user.id).await?;
        let unread = crate::services::comments::CommentService::unread_counts(access.user.id, &file_ids).await?;
        let users = if user_ids.is_empty() {
            HashMap::new()
        } else {
            User::query()
                .filter(User::id.is_in(&user_ids))
                .get()
                .await?
                .into_iter()
                .map(|user| (user.id, user))
                .collect()
        };
        Ok(Self {
            access,
            stats,
            stars,
            users,
            unread,
        })
    }

    /// Đổ property của `item` vào `response` theo những gì client xin. Allprop (không
    /// `<d:prop>` cụ thể) chỉ trả property có giá trị — Sabre cũng vậy, không có propstat 404.
    pub fn fill(&self, response: &mut super::xml::DavResponse, item: &Item, requested: &Requested) {
        match requested {
            None => {
                for (ns, name) in ALL_PROPS {
                    if let Some(value) = self.value(item, ns, name) {
                        response.found.push((
                            PropName {
                                ns: ns.to_string(),
                                name: name.to_string(),
                            },
                            value,
                        ));
                    }
                }
            }
            Some(names) => {
                for prop in names {
                    self.push(response, item, &prop.ns, &prop.name);
                }
            }
        }
    }

    fn push(&self, response: &mut super::xml::DavResponse, item: &Item, ns: &str, name: &str) {
        let prop = PropName {
            ns: ns.to_string(),
            name: name.to_string(),
        };
        match self.value(item, ns, name) {
            Some(value) => response.found.push((prop, value)),
            None => response.missing.push(prop),
        }
    }

    fn value(&self, item: &Item, ns: &str, name: &str) -> Option<PropValue> {
        use PropValue::{Collection, Empty, Text};
        let file = match item {
            Item::File(file) => Some(file),
            _ => None,
        };
        let (id, created_at, updated_at) = match item {
            Item::Root { home_id, .. } => (*home_id, None, self.latest_root(item)),
            Item::Folder(folder) => (Some(folder.id), Some(folder.created_at), Some(folder.updated_at)),
            Item::File(file) => (Some(file.id), Some(file.created_at), Some(file.updated_at)),
        };
        match (ns, name) {
            (NS_DAV, "displayname") => Some(Text(self.display_name(item))),
            (NS_DAV, "getlastmodified") => Some(Text(http_date(updated_at))),
            (NS_DAV, "creationdate") => Some(Text(created_at.map_or_else(String::new, iso_date))),
            (NS_DAV, "getetag") => Some(Text(self.etag(item))),
            (NS_DAV, "resourcetype") => Some(if file.is_some() { Empty } else { Collection }),
            (NS_DAV, "getcontentlength") => file.map(|file| Text(file.size.to_string())),
            (NS_DAV, "getcontenttype") => file.map(|file| Text(mime_type(&file.name.clone().unwrap_or_default()))),
            (NS_OC, "id") => id.map(|id| Text(format!("{id:08}{INSTANCE_ID}"))),
            (NS_OC, "fileid") => id.map(|id| Text(id.to_string())),
            (NS_OC, "permissions") => Some(Text(self.permission_string(item))),
            (NS_OC, "size") => Some(Text(self.size(item).to_string())),
            (NS_OC, "favorite") => Some(Text(if self.is_starred(item) { "1" } else { "0" }.to_string())),
            (NS_OC, "owner-id") => self.owner(file).map(|owner| Text(owner.username.clone())),
            (NS_OC, "owner-display-name") => self.owner(file).map(|owner| Text(owner.name.clone())),
            (NS_OC, "comments-unread") => Some(Text(self.unread.get(&id?).copied().unwrap_or(0).to_string())),
            (NS_NC, "has-preview") => Some(Text(file.is_some_and(|file| file.file_type == "image").to_string())),
            (NS_NC, "is-encrypted") => Some(Text("0".to_string())),
            (NS_NC, "mount-type") => Some(Text(String::new())),
            (NS_NC, "hidden") => Some(Text("false".to_string())),
            (NS_NC, "creation_time") => created_at.map(|at| Text(at.as_second().to_string())),
            (NS_NC, "upload_time") => file.map(|file| Text(file.updated_at.as_second().to_string())),
            _ => None,
        }
    }

    fn display_name(&self, item: &Item) -> String {
        match item {
            Item::Root { .. } => String::new(),
            Item::Folder(folder) => folder.name.clone(),
            Item::File(file) => file.name.clone().unwrap_or_default(),
        }
    }

    /// Gốc của admin là `Home`; gốc của member gom các mục ở gốc.
    fn latest_root(&self, item: &Item) -> Option<Timestamp> {
        match item {
            Item::Root { home_id: Some(id), .. } => self.stats.get(id).and_then(|stat| stat.latest),
            Item::Root { entries, files, .. } => entries
                .iter()
                .filter_map(|entry| self.stats.get(&entry.folder.id).and_then(|stat| stat.latest))
                .chain(files.iter().map(|entry| entry.file.updated_at))
                .max(),
            _ => None,
        }
    }

    fn size(&self, item: &Item) -> i64 {
        match item {
            Item::Root { home_id: Some(id), .. } => self.stats.get(id).map_or(0, |stat| stat.size),
            Item::Root { entries, files, .. } => entries
                .iter()
                .filter_map(|entry| self.stats.get(&entry.folder.id))
                .map(|stat| stat.size)
                .chain(files.iter().map(|entry| entry.file.size))
                .sum(),
            Item::Folder(folder) => self.stats.get(&folder.id).map_or(0, |stat| stat.size),
            Item::File(file) => file.size,
        }
    }

    /// Etag trong ngoặc kép: file đổi theo `version`; folder đổi theo số liệu của cả cây.
    fn etag(&self, item: &Item) -> String {
        let etag = match item {
            Item::File(file) => format!("{}v{}", file.id, file.version),
            Item::Folder(folder) => format!(
                "{}h{}",
                folder.id,
                digest(&format!(
                    "{}|{:?}",
                    folder.updated_at,
                    self.stats
                        .get(&folder.id)
                        .map(|stat| (stat.size, stat.files, stat.latest))
                ))
            ),
            Item::Root { home_id: Some(id), .. } => {
                format!("{id}h{}", digest(&format!("{:?}", self.stats.get(id))))
            }
            Item::Root { entries, files, .. } => {
                let mut hashes = Vec::new();
                for entry in entries {
                    if let Some(stat) = self.stats.get(&entry.folder.id) {
                        hashes.push(format!(
                            "{}|{:?}",
                            entry.folder.id,
                            (stat.size, stat.files, stat.latest)
                        ));
                    }
                }
                hashes.extend(
                    files
                        .iter()
                        .map(|entry| format!("f{}v{}", entry.file.id, entry.file.version)),
                );
                format!("root{}", digest(&hashes.join("|")))
            }
        };
        format!("\"{etag}\"")
    }

    fn is_starred(&self, item: &Item) -> bool {
        match item {
            Item::Root { .. } => false,
            Item::Folder(folder) => self.stars.contains(&("folder".to_string(), folder.id)),
            Item::File(file) => self.stars.contains(&("file".to_string(), file.id)),
        }
    }

    /// Xâu `oc:permissions` đúng thứ tự Nextcloud (`S R M G D N V` rồi `W` hoặc `CK`):
    /// xem bảng ở docs/spec-nextcloud-compat.md §6.
    fn permission_string(&self, item: &Item) -> String {
        let (folder_id, is_file, is_root) = match item {
            Item::Root { home_id: Some(id), .. } => (*id, false, true),
            Item::Root { .. } => return "G".to_string(),
            Item::Folder(folder) => (folder.id, false, false),
            Item::File(file) => (file.folder_id, true, false),
        };
        let folder_perms = self.access.permissions(folder_id);
        let perms = match item {
            Item::File(file) => self.access.file_permissions(file),
            _ => folder_perms,
        };
        let mut text = String::new();
        if !is_root && self.access.is_folder_admin(folder_id) {
            text.push('R');
        }
        if perms.read || is_root {
            text.push('G');
        }
        // Xóa, đổi tên và di chuyển là việc của folder chứa mục: chia sẻ thẳng một file không cho.
        if folder_perms.delete {
            text.push('D');
        }
        if folder_perms.update {
            text.push_str("NV");
        }
        if is_file {
            if perms.update {
                text.push('W');
            }
        } else if perms.create {
            text.push_str("CK");
        }
        text
    }

    fn owner(&self, file: Option<&File>) -> Option<&User> {
        file.and_then(|file| self.users.get(&file.user_id))
    }
}

/// MIME theo đuôi tên file; không đoán được thì `application/octet-stream`.
pub fn mime_type(name: &str) -> String {
    mime_guess::from_path(name)
        .first_raw()
        .unwrap_or("application/octet-stream")
        .to_string()
}

/// Thời điểm RFC 1123 mà client đọc được (`EEE, dd MMM yyyy HH:mm:ss zzz`).
pub fn http_date(at: Option<Timestamp>) -> String {
    at.map_or_else(String::new, |at| at.strftime("%a, %d %b %Y %H:%M:%S GMT").to_string())
}

fn iso_date(at: Timestamp) -> String {
    at.strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

fn digest(input: &str) -> String {
    hex::encode(Sha256::digest(input.as_bytes()))[..16].to_string()
}

/// Số liệu cả cây của từng folder trong `folder_ids`, bằng một truy vấn đệ quy.
async fn folder_stats(folder_ids: &[u64]) -> laravel::Result<HashMap<u64, FolderStat>> {
    if folder_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = db::query!(
        "WITH RECURSIVE tree(root_id, id) AS ( \
             SELECT id, id FROM folders WHERE id IN ({...folder_ids}) \
             UNION SELECT t.root_id, c.id FROM folders c JOIN tree t ON c.folder_id = t.id \
             WHERE c.deleted_at IS NULL), \
           node AS ( \
             SELECT t.root_id, f.size, f.updated_at AS file_at, tf.updated_at AS folder_at \
             FROM tree t JOIN folders tf ON tf.id = t.id \
             LEFT JOIN files f ON f.folder_id = t.id AND f.deleted_at IS NULL) \
         SELECT root_id, CAST(COALESCE(SUM(size), 0) AS BIGINT) AS size, COUNT(size) AS files, \
                MAX(file_at) AS latest_file, MAX(folder_at) AS latest_folder \
         FROM node GROUP BY root_id"
    )
    .select()
    .await?;
    let mut stats = HashMap::new();
    for row in rows {
        let latest_file: Option<Timestamp> = row.try_get("latest_file")?;
        let latest_folder: Option<Timestamp> = row.try_get("latest_folder")?;
        stats.insert(
            row.try_get::<i64>("root_id")? as u64,
            FolderStat {
                size: row.try_get::<i64>("size")?,
                files: row.try_get::<i64>("files")?,
                latest: latest_file.max(latest_folder),
            },
        );
    }
    Ok(stats)
}
