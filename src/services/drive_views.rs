//! Starred / Recent / Shared-with-me va so ngay con lai cua thung rac (Req 9).
//!
//! Quyen truy cap: admin toan cuc thay moi folder chua xoa; nguoi khac chi
//! thay folder ma ho vao duoc (`services::access_grants`). File duoc xem
//! la truy cap duoc khi file va folder chua cha deu chua xoa mem.
use std::collections::HashSet;

use laravel::db;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::http::serialize;
use crate::models::{File, Folder, ShareLink, User};
use crate::services::access_grants;
use crate::services::share_links::{ShareableKind, is_active};

/// So ngay giu trong thung rac truoc khi xoa vinh vien (Req 9.5, 9.6): dung
/// chung mot hang so voi Trash_Purger.
pub use crate::services::trash_purge::TRASH_RETENTION_DAYS;
/// So muc moi trang cua Recent (Req 9.10).
pub const RECENT_PAGE_SIZE: u64 = 50;

pub const SECONDS_PER_DAY: i64 = 86_400;

/// So ngay con lai (lam tron len) truoc khi bi xoa vinh vien; khong am.
/// Nhat quan voi cua so purge: muc bi xoa khi `deleted_at` cu hon 30 ngay,
/// tuc la `now - deleted_at > 30 ngay` <=> `days_remaining == 0`.
pub fn days_remaining(deleted_at: Timestamp, now: Timestamp) -> i64 {
    let purge_at = deleted_at
        .as_second()
        .saturating_add(TRASH_RETENTION_DAYS * SECONDS_PER_DAY);
    let left = purge_at.saturating_sub(now.as_second());
    if left <= 0 {
        0
    } else {
        ((left + SECONDS_PER_DAY - 1) / SECONDS_PER_DAY).min(TRASH_RETENTION_DAYS)
    }
}

/// Them `days_remaining` vao JSON cua muc trong thung rac (Req 9.6).
pub fn add_days_remaining(value: &mut Value, deleted_at: Option<Timestamp>) {
    let now: Timestamp = laravel::now().into();
    value["days_remaining"] = match deleted_at {
        Some(at) => json!(days_remaining(at, now)),
        None => Value::Null,
    };
}

/// Mot muc (file hoac folder) trong cac view.
#[derive(Debug, Clone)]
// shortcut: File grew with its factory relations (unloaded BelongsTo); box it if Item is ever stored in bulk.
#[allow(clippy::large_enum_variant)]
pub enum Item {
    File(File),
    Folder(Folder),
}

impl Item {
    fn updated_at(&self) -> Timestamp {
        match self {
            Self::File(f) => f.updated_at,
            Self::Folder(f) => f.updated_at,
        }
    }

    fn id(&self) -> u64 {
        match self {
            Self::File(f) => f.id,
            Self::Folder(f) => f.id,
        }
    }

    fn kind(&self) -> ShareableKind {
        match self {
            Self::File(_) => ShareableKind::File,
            Self::Folder(_) => ShareableKind::Folder,
        }
    }
}

/// Sap xep `updated_at` giam dan, hoa thi `id` giam dan (on dinh).
fn sort_recent(items: &mut [Item]) {
    items.sort_by(|a, b| b.updated_at().cmp(&a.updated_at()).then_with(|| b.id().cmp(&a.id())));
}

/// Ten folder chua muc (cot "Vi tri" o trang chu); `None` voi folder goc, cha da xoa, hoac cha ma user
/// khong vao duoc (chi duoc chia se rieng muc nay). Home thi ai cung biet.
async fn location_name(user: &User, folder_id: Option<u64>) -> laravel::Result<Option<String>> {
    let Some(id) = folder_id else { return Ok(None) };
    let Some(folder) = Folder::find_alive(id).await? else {
        return Ok(None);
    };
    let visible = folder.folder_id.is_none() || access_grants::folder_permissions(user.id, id).await?.read;
    Ok(visible.then_some(folder.name))
}

/// JSON cua mot muc + `item_type` + `starred` + `location`.
pub async fn item_json(user: &User, item: &Item, starred: bool) -> laravel::Result<Value> {
    let mut value = match item {
        Item::File(file) => {
            let perms = file.file_permissions(user).await?;
            let upload_by = file.upload_by_name().await?;
            let mut v = serialize::file_json(file, &perms, &upload_by);
            v["item_type"] = json!("file");
            v["location"] = json!(location_name(user, Some(file.folder_id)).await?);
            v
        }
        Item::Folder(folder) => {
            let perms = folder.folder_permission(user).await?;
            let mut v = serialize::folder_json(folder, &perms);
            v["item_type"] = json!("folder");
            v["location"] = json!(location_name(user, folder.folder_id).await?);
            v
        }
    };
    value["starred"] = json!(starred);
    Ok(value)
}

pub struct DriveViews;

impl DriveViews {
    /// Folder chua xoa ma user doc duoc (admin: tat ca).
    async fn accessible_folders(user: &User) -> laravel::Result<Vec<Folder>> {
        if user.has_role("admin").await? {
            return Folder::query()
                .filter(Folder::deleted_at.is_null())
                .order_by(Folder::id)
                .get()
                .await;
        }
        let ids: Vec<u64> = access_grants::folder_relations(user.id).await?.into_keys().collect();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Folder::query()
            .filter(Folder::deleted_at.is_null() & Folder::id.is_in(&ids))
            .order_by(Folder::id)
            .get()
            .await
    }

    async fn files_in(folder_ids: &[u64]) -> laravel::Result<Vec<File>> {
        if folder_ids.is_empty() {
            return Ok(Vec::new());
        }
        File::query()
            .filter(File::deleted_at.is_null() & File::folder_id.is_in(folder_ids))
            .order_by(File::id)
            .get()
            .await
    }

    /// File duoc chia se thang cho user ma thu muc chua no con song.
    async fn directly_shared_files(user_id: u64) -> laravel::Result<Vec<File>> {
        let ids: Vec<u64> = access_grants::file_relations(user_id).await?.into_keys().collect();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let files = File::query()
            .filter(File::deleted_at.is_null() & File::id.is_in(&ids))
            .order_by(File::id)
            .get()
            .await?;
        let folder_ids: Vec<u64> = files.iter().map(|file| file.folder_id).collect();
        let alive: HashSet<u64> = Folder::query()
            .filter(Folder::deleted_at.is_null() & Folder::id.is_in(&folder_ids))
            .pluck(Folder::id)
            .await?
            .into_iter()
            .collect();
        Ok(files
            .into_iter()
            .filter(|file| alive.contains(&file.folder_id))
            .collect())
    }

    /// Moi muc user truy cap duoc: folder doc duoc, file trong cac folder do va file duoc chia se thang.
    async fn accessible_items(user: &User) -> laravel::Result<Vec<Item>> {
        let folders = Self::accessible_folders(user).await?;
        let ids: Vec<u64> = folders.iter().map(|f| f.id).collect();
        let mut files = Self::files_in(&ids).await?;
        let seen: HashSet<u64> = files.iter().map(|file| file.id).collect();
        files.extend(
            Self::directly_shared_files(user.id)
                .await?
                .into_iter()
                .filter(|file| !seen.contains(&file.id)),
        );
        let mut items: Vec<Item> = folders.into_iter().map(Item::Folder).collect();
        items.extend(files.into_iter().map(Item::File));
        Ok(items)
    }

    /// Star (idempotent nho unique index): them neu chua co (Req 9.1).
    pub async fn star(user_id: u64, kind: ShareableKind, id: u64) -> laravel::Result<()> {
        let kind = kind.as_str().to_string();
        db::query!(
            "INSERT INTO file_stars (user_id, starrable_type, starrable_id) \
             VALUES ({user_id}, {kind}, {id}) ON CONFLICT (user_id, starrable_type, starrable_id) DO NOTHING"
        )
        .insert()
        .await?;
        Ok(())
    }

    /// Unstar: xoa neu co (Req 9.1).
    pub async fn unstar(user_id: u64, kind: ShareableKind, id: u64) -> laravel::Result<()> {
        let kind = kind.as_str().to_string();
        db::query!(
            "DELETE FROM file_stars WHERE user_id = {user_id} AND starrable_type = {kind} AND starrable_id = {id}"
        )
        .update()
        .await?;
        Ok(())
    }

    /// Cac muc user da gan sao: `(loai, id)`.
    pub async fn starred_keys(user_id: u64) -> laravel::Result<HashSet<(String, u64)>> {
        let rows = db::query!("SELECT starrable_type, starrable_id FROM file_stars WHERE user_id = {user_id}")
            .select()
            .await?;
        let mut keys = HashSet::new();
        for row in rows {
            let kind: String = row.try_get("starrable_type")?;
            let id: u64 = row.try_get("starrable_id")?;
            keys.insert((kind, id));
        }
        Ok(keys)
    }

    fn is_starred(keys: &HashSet<(String, u64)>, item: &Item) -> bool {
        keys.contains(&(item.kind().as_str().to_string(), item.id()))
    }

    /// Starred (Req 9.2): sao cua chinh user, chi muc con truy cap duoc.
    pub async fn starred(user: &User) -> laravel::Result<Vec<Value>> {
        let keys = Self::starred_keys(user.id).await?;
        if keys.is_empty() {
            return Ok(Vec::new());
        }
        let mut items: Vec<Item> = Self::accessible_items(user)
            .await?
            .into_iter()
            .filter(|item| Self::is_starred(&keys, item))
            .collect();
        sort_recent(&mut items);
        let mut out = Vec::with_capacity(items.len());
        for item in &items {
            out.push(item_json(user, item, true).await?);
        }
        Ok(out)
    }

    /// Recent (Req 9.3, 9.10): muc truy cap duoc, `updated_at` giam dan.
    /// Tra `(tong, cac muc cua trang)`; `page` bat dau tu 1.
    pub async fn recent(user: &User, page: u64) -> laravel::Result<(u64, Vec<Value>)> {
        let keys = Self::starred_keys(user.id).await?;
        let mut items = Self::accessible_items(user).await?;
        sort_recent(&mut items);
        let total = items.len() as u64;
        let offset = (page.max(1) - 1).saturating_mul(RECENT_PAGE_SIZE) as usize;
        let mut out = Vec::new();
        for item in items.iter().skip(offset).take(RECENT_PAGE_SIZE as usize) {
            out.push(item_json(user, item, Self::is_starred(&keys, item)).await?);
        }
        Ok((total, out))
    }

    /// Tap `(loai, id)` cua muc co Share_Link con hieu luc do nguoi KHAC tao.
    async fn linked_by_others(user_id: u64) -> laravel::Result<HashSet<(String, u64)>> {
        let now: Timestamp = laravel::now().into();
        let links = ShareLink::query()
            .filter(ShareLink::created_by.ne(user_id) & ShareLink::revoked_at.is_null())
            .get()
            .await?;
        Ok(links
            .into_iter()
            .filter(|l| is_active(l.expires_at, l.revoked_at, now))
            .map(|l| (l.shareable_type, l.shareable_id))
            .collect())
    }

    /// Shared with me (Req 9.4): muc user truy cap duoc qua role folder hoac
    /// qua Share_Link do nguoi khac tao.
    /// - File: do nguoi khac tai len, hoac co Share_Link cua nguoi khac.
    /// - Folder: folder goc cua cay ma user co role (cha khong nam trong tap
    ///   role cua user), hoac co Share_Link cua nguoi khac.
    pub async fn shared_with_me(user: &User) -> laravel::Result<Vec<Value>> {
        let keys = Self::starred_keys(user.id).await?;
        let linked = Self::linked_by_others(user.id).await?;
        let is_admin = user.has_role("admin").await?;
        let folders = Self::accessible_folders(user).await?;
        let ids: Vec<u64> = folders.iter().map(|f| f.id).collect();
        let id_set: HashSet<u64> = ids.iter().copied().collect();
        let mut files = Self::files_in(&ids).await?;
        let shared = Self::directly_shared_files(user.id).await?;
        let shared_ids: HashSet<u64> = shared.iter().map(|file| file.id).collect();
        files.retain(|file| !shared_ids.contains(&file.id));
        files.extend(shared);

        let mut items: Vec<Item> = Vec::new();
        for folder in folders {
            let has_link = linked.contains(&("folder".to_string(), folder.id));
            let shared_root = !is_admin && folder.folder_id.is_none_or(|parent| !id_set.contains(&parent));
            if has_link || shared_root {
                items.push(Item::Folder(folder));
            }
        }
        for file in files {
            let has_link = linked.contains(&("file".to_string(), file.id));
            if has_link || file.user_id != user.id || shared_ids.contains(&file.id) {
                items.push(Item::File(file));
            }
        }
        sort_recent(&mut items);
        let mut out = Vec::with_capacity(items.len());
        for item in &items {
            out.push(item_json(user, item, Self::is_starred(&keys, item)).await?);
        }
        Ok(out)
    }
}
