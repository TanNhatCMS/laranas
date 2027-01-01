//! Quan hệ giữa một người và một thư mục hoặc tệp (ReBAC), bảng `access_grants`. Đây là nơi duy nhất
//! quyết định ai làm được gì với thư mục và tệp (docs/superpowers/specs/2026-12-30-rebac-thu-muc-design.md).
//!
//! Quan hệ lưu một lần tại nơi chia sẻ; thư mục con và tệp kế thừa theo cây lúc kiểm tra:
//! - quan hệ hiệu lực là quan hệ mạnh nhất trên đường từ đối tượng lên các thư mục cha;
//! - qua một thư mục `is_restricted` thì chỉ `admin` của phía trên còn đi xuống được;
//! - thư mục gốc (không có cha, tức Home) không truyền quyền xuống;
//! - quan hệ hết hạn coi như không có.
//!
//! Các hàm ở đây không xét admin toàn cục; `folder_permissions`/`file_permissions` thì có.

use std::collections::{HashMap, HashSet};

use laravel::db;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::models::{File, User};
use crate::services::permissions;

/// Bốn quyền trên một thư mục hoặc tệp, tính cho một người cụ thể.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct FolderPermissions {
    pub create: bool,
    pub read: bool,
    pub update: bool,
    pub delete: bool,
}

impl FolderPermissions {
    pub const NONE: Self = Self {
        create: false,
        read: false,
        update: false,
        delete: false,
    };

    pub fn all_true() -> Self {
        Self {
            create: true,
            read: true,
            update: true,
            delete: true,
        }
    }

    pub fn from_csv(csv: &str) -> Self {
        let parts: Vec<&str> = csv.split(',').map(str::trim).collect();
        Self {
            create: parts.contains(&"create"),
            read: parts.contains(&"read"),
            update: parts.contains(&"update"),
            delete: parts.contains(&"delete"),
        }
    }

    /// `create` | `read` | `update` | `delete`; tên lạ là không có quyền.
    pub fn allows(&self, permission: &str) -> bool {
        match permission {
            "create" => self.create,
            "read" => self.read,
            "update" => self.update,
            "delete" => self.delete,
            _ => false,
        }
    }
}

/// Xếp từ yếu đến mạnh: `Ord` là thứ tự quyền.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Relation {
    Viewer,
    Editor,
    Admin,
}

impl Relation {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "viewer" => Some(Self::Viewer),
            "editor" => Some(Self::Editor),
            "admin" => Some(Self::Admin),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Viewer => "viewer",
            Self::Editor => "editor",
            Self::Admin => "admin",
        }
    }

    pub fn permissions(self) -> FolderPermissions {
        FolderPermissions {
            read: true,
            create: self >= Self::Editor,
            update: self >= Self::Editor,
            delete: self == Self::Admin,
        }
    }

    fn from_db(value: &str) -> laravel::Result<Self> {
        Self::parse(value).ok_or_else(|| laravel::Error::msg(format!("quan hệ lạ trong access_grants: {value}")))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Object {
    Folder(u64),
    File(u64),
}

impl Object {
    /// `(folder_id, file_id)`: đúng một cột có giá trị.
    fn columns(self) -> (Option<u64>, Option<u64>) {
        match self {
            Self::Folder(id) => (Some(id), None),
            Self::File(id) => (None, Some(id)),
        }
    }
}

/// Một quan hệ đang có hiệu lực, cấp thẳng trên đối tượng.
#[derive(Debug, Clone)]
pub struct Grant {
    pub user_id: u64,
    pub relation: Relation,
    pub expires_at: Option<Timestamp>,
    pub created_at: Option<Timestamp>,
}

/// Một người vào được đối tượng: quan hệ hiệu lực, quan hệ cấp thẳng và nơi kế thừa.
#[derive(Debug, Clone)]
pub struct Member {
    pub user: User,
    pub relation: Relation,
    pub direct: Option<Grant>,
    /// Thư mục cho quan hệ kế thừa mạnh nhất; `None` khi chỉ có quan hệ cấp thẳng.
    pub inherited_from: Option<Inherited>,
}

#[derive(Debug, Clone)]
pub struct Inherited {
    pub folder_id: u64,
    pub folder_name: String,
    pub relation: Relation,
}

fn now() -> Timestamp {
    laravel::now().into()
}

/// Quan hệ hiệu lực của một người trên một thư mục, kể cả thư mục trong thùng rác.
pub async fn folder_relation(user_id: u64, folder_id: u64) -> laravel::Result<Option<Relation>> {
    let now = now();
    db::query!(
        "WITH RECURSIVE up(id, parent_id, closed, restricted) AS ( \
           SELECT id, folder_id, FALSE, is_restricted FROM folders WHERE id = {folder_id} \
           UNION \
           SELECT p.id, p.folder_id, up.closed OR up.restricted, p.is_restricted \
           FROM up JOIN folders p ON p.id = up.parent_id WHERE p.folder_id IS NOT NULL) \
         SELECT DISTINCT g.relation AS relation FROM up JOIN access_grants g ON g.folder_id = up.id \
         WHERE g.user_id = {user_id} AND (g.expires_at IS NULL OR g.expires_at > {now}) \
           AND (NOT up.closed OR g.relation = 'admin')"
    )
    .select()
    .await?
    .iter()
    .map(|row| Relation::from_db(&row.try_get::<String>("relation")?))
    .try_fold(None, |best, relation| Ok(best.max(Some(relation?))))
}

/// Mọi thư mục một người vào được và quan hệ hiệu lực ở đó, bằng một truy vấn.
pub async fn folder_relations(user_id: u64) -> laravel::Result<HashMap<u64, Relation>> {
    let now = now();
    let rows = db::query!(
        "WITH RECURSIVE down(id, relation) AS ( \
           SELECT folder_id, relation FROM access_grants \
           WHERE user_id = {user_id} AND folder_id IS NOT NULL AND (expires_at IS NULL OR expires_at > {now}) \
           UNION \
           SELECT c.id, down.relation FROM down \
           JOIN folders p ON p.id = down.id AND p.folder_id IS NOT NULL \
           JOIN folders c ON c.folder_id = p.id \
           WHERE NOT c.is_restricted OR down.relation = 'admin') \
         SELECT id, relation FROM down"
    )
    .select()
    .await?;
    let mut relations = HashMap::new();
    for row in &rows {
        let relation = Relation::from_db(&row.try_get::<String>("relation")?)?;
        let held = relations.entry(row.try_get::<u64>("id")?).or_insert(relation);
        *held = relation.max(*held);
    }
    Ok(relations)
}

/// Các tệp được chia sẻ thẳng cho một người.
pub async fn file_relations(user_id: u64) -> laravel::Result<HashMap<u64, Relation>> {
    let now = now();
    db::query!(
        "SELECT file_id, relation FROM access_grants \
         WHERE user_id = {user_id} AND file_id IS NOT NULL AND (expires_at IS NULL OR expires_at > {now})"
    )
    .select()
    .await?
    .iter()
    .map(|row| {
        Ok((
            row.try_get("file_id")?,
            Relation::from_db(&row.try_get::<String>("relation")?)?,
        ))
    })
    .collect()
}

/// Quan hệ mạnh nhất giữa thư mục chứa tệp và quan hệ cấp thẳng trên tệp.
pub async fn file_relation(user_id: u64, file: &File) -> laravel::Result<Option<Relation>> {
    let direct = grant_of(Object::File(file.id), user_id)
        .await?
        .map(|grant| grant.relation);
    Ok(direct.max(folder_relation(user_id, file.folder_id).await?))
}

/// Quyền hiệu lực trên thư mục; admin toàn cục có đủ bốn quyền.
pub async fn folder_permissions(user_id: u64, folder_id: u64) -> laravel::Result<FolderPermissions> {
    if permissions::has_role(user_id, "admin").await? {
        return Ok(FolderPermissions::all_true());
    }
    Ok(folder_relation(user_id, folder_id)
        .await?
        .map_or(FolderPermissions::NONE, Relation::permissions))
}

/// Quyền hiệu lực trên tệp; admin toàn cục có đủ bốn quyền.
pub async fn file_permissions(user_id: u64, file: &File) -> laravel::Result<FolderPermissions> {
    if permissions::has_role(user_id, "admin").await? {
        return Ok(FolderPermissions::all_true());
    }
    Ok(file_relation(user_id, file)
        .await?
        .map_or(FolderPermissions::NONE, Relation::permissions))
}

/// Quan hệ còn hiệu lực cấp thẳng cho một người trên đối tượng.
pub async fn grant_of(object: Object, user_id: u64) -> laravel::Result<Option<Grant>> {
    Ok(grants_on(object)
        .await?
        .into_iter()
        .find(|grant| grant.user_id == user_id))
}

/// Mọi quan hệ còn hiệu lực cấp thẳng trên đối tượng.
pub async fn grants_on(object: Object) -> laravel::Result<Vec<Grant>> {
    let now = now();
    let (folder_id, file_id) = object.columns();
    db::query!(
        "SELECT user_id, relation, expires_at, created_at FROM access_grants \
         WHERE (folder_id = {folder_id} OR file_id = {file_id}) AND (expires_at IS NULL OR expires_at > {now}) \
         ORDER BY user_id"
    )
    .select()
    .await?
    .iter()
    .map(|row| {
        Ok(Grant {
            user_id: row.try_get("user_id")?,
            relation: Relation::from_db(&row.try_get::<String>("relation")?)?,
            expires_at: row.try_get("expires_at")?,
            created_at: row.try_get("created_at")?,
        })
    })
    .collect()
}

/// Quan hệ cấp thẳng trên các thư mục của một người, kèm ngày cấp.
pub async fn direct_folder_grants(user_id: u64) -> laravel::Result<Vec<(u64, Relation, Option<Timestamp>)>> {
    let now = now();
    db::query!(
        "SELECT folder_id, relation, created_at FROM access_grants \
         WHERE user_id = {user_id} AND folder_id IS NOT NULL AND (expires_at IS NULL OR expires_at > {now}) \
         ORDER BY folder_id"
    )
    .select()
    .await?
    .iter()
    .map(|row| {
        Ok((
            row.try_get("folder_id")?,
            Relation::from_db(&row.try_get::<String>("relation")?)?,
            row.try_get("created_at")?,
        ))
    })
    .collect()
}

/// Những người vào được thư mục (không kể admin toàn cục), xếp theo quan hệ mạnh trước rồi id.
pub async fn folder_members(folder_id: u64) -> laravel::Result<Vec<Member>> {
    let now = now();
    let rows = db::query!(
        "WITH RECURSIVE up(id, parent_id, name, closed, restricted) AS ( \
           SELECT id, folder_id, name, FALSE, is_restricted FROM folders WHERE id = {folder_id} \
           UNION \
           SELECT p.id, p.folder_id, p.name, up.closed OR up.restricted, p.is_restricted \
           FROM up JOIN folders p ON p.id = up.parent_id WHERE p.folder_id IS NOT NULL) \
         SELECT up.id AS folder_id, up.name AS folder_name, g.user_id, g.relation \
         FROM up JOIN access_grants g ON g.folder_id = up.id \
         WHERE up.id <> {folder_id} AND (g.expires_at IS NULL OR g.expires_at > {now}) \
           AND (NOT up.closed OR g.relation = 'admin')"
    )
    .select()
    .await?;
    let mut inherited: HashMap<u64, Inherited> = HashMap::new();
    for row in &rows {
        let found = Inherited {
            folder_id: row.try_get("folder_id")?,
            folder_name: row.try_get("folder_name")?,
            relation: Relation::from_db(&row.try_get::<String>("relation")?)?,
        };
        let user_id: u64 = row.try_get("user_id")?;
        if inherited
            .get(&user_id)
            .is_none_or(|held| held.relation < found.relation)
        {
            inherited.insert(user_id, found);
        }
    }
    members(grants_on(Object::Folder(folder_id)).await?, inherited).await
}

/// Những người vào được tệp: từ thư mục chứa nó và được chia sẻ thẳng.
pub async fn file_members(file: &File) -> laravel::Result<Vec<Member>> {
    let folder_name = crate::models::Folder::find_with_trashed(file.folder_id)
        .await?
        .map(|folder| folder.name)
        .unwrap_or_default();
    let inherited = folder_members(file.folder_id)
        .await?
        .into_iter()
        .map(|member| {
            // Nêu đúng thư mục nơi quan hệ được cấp, không phải thư mục chứa tệp.
            let source = match (member.inherited_from, member.direct) {
                (Some(from), direct) if direct.as_ref().is_none_or(|grant| grant.relation <= from.relation) => from,
                _ => Inherited {
                    folder_id: file.folder_id,
                    folder_name: folder_name.clone(),
                    relation: member.relation,
                },
            };
            (member.user.id, source)
        })
        .collect();
    members(grants_on(Object::File(file.id)).await?, inherited).await
}

async fn members(direct: Vec<Grant>, mut inherited: HashMap<u64, Inherited>) -> laravel::Result<Vec<Member>> {
    let mut direct: HashMap<u64, Grant> = direct.into_iter().map(|grant| (grant.user_id, grant)).collect();
    let ids: Vec<u64> = direct
        .keys()
        .chain(inherited.keys())
        .copied()
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let users = User::query()
        .filter(User::id.is_in(&ids))
        .order_by(User::id)
        .get()
        .await?;
    let mut out: Vec<Member> = users
        .into_iter()
        .filter_map(|user| {
            let direct = direct.remove(&user.id);
            let inherited_from = inherited.remove(&user.id);
            let relation = direct
                .as_ref()
                .map(|grant| grant.relation)
                .max(inherited_from.as_ref().map(|from| from.relation))?;
            Some(Member {
                user,
                relation,
                direct,
                inherited_from,
            })
        })
        .collect();
    out.sort_by_key(|member| std::cmp::Reverse(member.relation));
    Ok(out)
}

/// Người giữ một trong các quan hệ cấp thẳng trên ít nhất một thư mục trong `folder_ids`.
pub async fn user_ids_on_folders(folder_ids: &[u64], relations: &[Relation]) -> laravel::Result<HashSet<u64>> {
    if folder_ids.is_empty() || relations.is_empty() {
        return Ok(HashSet::new());
    }
    let now = now();
    let names: Vec<String> = relations.iter().map(|relation| relation.as_str().to_owned()).collect();
    db::query!(
        "SELECT DISTINCT user_id FROM access_grants WHERE folder_id IN ({...folder_ids}) \
         AND relation IN ({...names}) AND (expires_at IS NULL OR expires_at > {now})"
    )
    .select()
    .await?
    .iter()
    .map(|row| row.try_get("user_id"))
    .collect()
}

/// Đặt quan hệ cấp thẳng của một người trên đối tượng, thay quan hệ cũ nếu có.
pub async fn set(
    object: Object,
    user_id: u64,
    relation: Relation,
    granted_by: Option<u64>,
    expires_at: Option<Timestamp>,
) -> laravel::Result<()> {
    let now = now();
    let (folder_id, file_id) = object.columns();
    let relation = relation.as_str();
    match object {
        Object::Folder(_) => {
            db::query!(
                "INSERT INTO access_grants (folder_id, file_id, user_id, relation, granted_by, expires_at, created_at, updated_at) \
                 VALUES ({folder_id}, {file_id}, {user_id}, {relation}, {granted_by}, {expires_at}, {now}, {now}) \
                 ON CONFLICT (folder_id, user_id) DO UPDATE SET relation = excluded.relation, \
                 granted_by = excluded.granted_by, expires_at = excluded.expires_at, updated_at = excluded.updated_at"
            )
            .insert()
            .await?;
        }
        Object::File(_) => {
            db::query!(
                "INSERT INTO access_grants (folder_id, file_id, user_id, relation, granted_by, expires_at, created_at, updated_at) \
                 VALUES ({folder_id}, {file_id}, {user_id}, {relation}, {granted_by}, {expires_at}, {now}, {now}) \
                 ON CONFLICT (file_id, user_id) DO UPDATE SET relation = excluded.relation, \
                 granted_by = excluded.granted_by, expires_at = excluded.expires_at, updated_at = excluded.updated_at"
            )
            .insert()
            .await?;
        }
    }
    Ok(())
}

/// Cấp thêm: giữ nguyên khi người đó đã có quan hệ cấp thẳng bằng hoặc mạnh hơn.
pub async fn add(object: Object, user_id: u64, relation: Relation) -> laravel::Result<()> {
    if grant_of(object, user_id)
        .await?
        .is_some_and(|grant| grant.relation >= relation)
    {
        return Ok(());
    }
    set(object, user_id, relation, None, None).await
}

/// Gỡ quan hệ cấp thẳng của một người trên đúng đối tượng này.
pub async fn revoke(object: Object, user_id: u64) -> laravel::Result<()> {
    let (folder_id, file_id) = object.columns();
    db::query!(
        "DELETE FROM access_grants WHERE user_id = {user_id} AND (folder_id = {folder_id} OR file_id = {file_id})"
    )
    .update()
    .await?;
    Ok(())
}

/// Gỡ một người khỏi cả cây: thư mục, mọi thư mục con và mọi tệp trong đó. `only` giới hạn ở một quan hệ.
pub async fn revoke_tree(folder_id: u64, user_id: u64, only: Option<Relation>) -> laravel::Result<()> {
    let only = only.map(|relation| relation.as_str().to_owned()).unwrap_or_default();
    db::query!(
        "WITH RECURSIVE tree(id) AS ( \
           SELECT id FROM folders WHERE id = {folder_id} \
           UNION SELECT c.id FROM folders c JOIN tree ON c.folder_id = tree.id) \
         DELETE FROM access_grants WHERE user_id = {user_id} \
           AND (CAST({only} AS TEXT) = '' OR relation = {only}) \
           AND (folder_id IN (SELECT id FROM tree) \
             OR file_id IN (SELECT f.id FROM files f JOIN tree ON tree.id = f.folder_id))"
    )
    .update()
    .await?;
    Ok(())
}

/// Đổi quan hệ của một người trên thư mục. Khi hạ quyền, các quan hệ mạnh hơn cấp riêng ở bên dưới (ví
/// dụ thư mục con do họ tạo) cũng hạ theo, để hạ quyền là hạ thật.
pub async fn replace(
    folder_id: u64,
    user_id: u64,
    relation: Relation,
    granted_by: Option<u64>,
    expires_at: Option<Timestamp>,
) -> laravel::Result<()> {
    db::transaction(async |_tx| {
        let before = grant_of(Object::Folder(folder_id), user_id)
            .await?
            .map(|grant| grant.relation);
        set(Object::Folder(folder_id), user_id, relation, granted_by, expires_at).await?;
        if before.is_none_or(|before| before <= relation) {
            return Ok(());
        }
        let stronger: Vec<String> = [Relation::Viewer, Relation::Editor, Relation::Admin]
            .into_iter()
            .filter(|other| *other > relation)
            .map(|other| other.as_str().to_owned())
            .collect();
        let name = relation.as_str();
        db::query!(
            "WITH RECURSIVE tree(id) AS ( \
               SELECT id FROM folders WHERE id = {folder_id} \
               UNION SELECT c.id FROM folders c JOIN tree ON c.folder_id = tree.id) \
             UPDATE access_grants SET relation = {name} WHERE user_id = {user_id} \
               AND relation IN ({...stronger}) \
               AND (folder_id IN (SELECT id FROM tree) \
                 OR file_id IN (SELECT f.id FROM files f JOIN tree ON tree.id = f.folder_id))"
        )
        .update()
        .await?;
        Ok(())
    })
    .await
}

/// Bật hoặc tắt "Giới hạn truy cập" của thư mục.
pub async fn set_restricted(folder_id: u64, restricted: bool) -> laravel::Result<()> {
    let now = now();
    db::query!("UPDATE folders SET is_restricted = {restricted}, updated_at = {now} WHERE id = {folder_id}")
        .update()
        .await?;
    Ok(())
}

/// Xóa hẳn các quan hệ đã hết hạn. Trả số dòng đã xóa.
pub async fn prune_expired() -> laravel::Result<u64> {
    let now = now();
    db::query!("DELETE FROM access_grants WHERE expires_at IS NOT NULL AND expires_at <= {now}")
        .update()
        .await
}
