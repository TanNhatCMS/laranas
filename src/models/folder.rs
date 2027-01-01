use laravel::db::{self, col, values};
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::User;
use crate::services::access_grants::{self, FolderPermissions, Object, Relation};

pub const PERMISSIONS: [&str; 4] = ["create", "read", "update", "delete"];
pub const ROLES: [&str; 3] = ["admin", "editor", "viewer"];

#[model]
pub struct Folder {
    pub id: u64,
    pub name: String,
    #[default]
    pub permission: String,
    pub folder_id: Option<u64>,
    /// "Gioi han truy cap": quan he cua cac thu muc cha khong di qua day, tru `admin`.
    #[default]
    pub is_restricted: bool,
    pub deleted_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Ket qua `Folder::members()`: user theo tung role cua folder.
#[derive(Debug, Default)]
pub struct Members {
    pub admin: Vec<User>,
    pub editors: Vec<User>,
    pub viewers: Vec<User>,
}

impl Folder {
    /// Name the seeder gives the top-level folder.
    pub const HOME_NAME: &'static str = "Home";

    /// The Home folder: the live root (folder_id IS NULL) named Home, lowest id first.
    /// Shared drive roots and other folders always have a parent, so they never match.
    /// Production seeds it as id 1, but nothing else may assume that.
    pub async fn home() -> laravel::Result<Option<Self>> {
        Self::query()
            .filter(Self::deleted_at.is_null() & Self::folder_id.is_null() & Self::name.eq(Self::HOME_NAME))
            .order_by(Self::id)
            .first()
            .await
    }

    /// Id of the Home folder (see `home`).
    pub async fn home_id() -> laravel::Result<Option<u64>> {
        Ok(Self::home().await?.map(|home| home.id))
    }

    pub async fn find_alive(id: u64) -> laravel::Result<Option<Self>> {
        Self::query()
            .filter(Self::deleted_at.is_null() & Self::id.eq(id))
            .first()
            .await
    }

    pub async fn find_with_trashed(id: u64) -> laravel::Result<Option<Self>> {
        Self::find(id).await
    }

    pub async fn find_trashed(id: u64) -> laravel::Result<Option<Self>> {
        Self::query()
            .filter(Self::deleted_at.is_not_null() & Self::id.eq(id))
            .first()
            .await
    }

    /// Tat ca folder con truc tiep (chua xoa mem).
    pub async fn children_alive(parent_id: u64) -> laravel::Result<Vec<Self>> {
        Self::query()
            .filter(Self::deleted_at.is_null() & Self::folder_id.eq(parent_id))
            .order_by(Self::id)
            .get()
            .await
    }

    /// Tat ca folder con truc tiep, ke ca da xoa mem.
    pub async fn children_with_trashed(parent_id: u64) -> laravel::Result<Vec<Self>> {
        Self::query()
            .filter(Self::folder_id.eq(parent_id))
            .order_by(Self::id)
            .get()
            .await
    }

    /// Tat ca folder con truc tiep da xoa mem.
    pub async fn children_trashed(parent_id: u64) -> laravel::Result<Vec<Self>> {
        Self::query()
            .filter(Self::deleted_at.is_not_null() & Self::folder_id.eq(parent_id))
            .order_by(Self::id)
            .get()
            .await
    }

    pub async fn parent(&self) -> laravel::Result<Option<Self>> {
        match self.folder_id {
            Some(id) => Self::find_alive(id).await,
            None => Ok(None),
        }
    }

    /// So luong file chua xoa mem trong folder.
    pub async fn files_count(&self) -> laravel::Result<u64> {
        crate::models::File::count_alive_in_folder(self.id).await
    }

    /// So luong folder con chua xoa mem.
    pub async fn children_count(&self) -> laravel::Result<u64> {
        Self::query()
            .filter(Self::deleted_at.is_null() & Self::folder_id.eq(self.id))
            .count()
            .await
    }

    pub fn is_trashed(&self) -> bool {
        self.deleted_at.is_some()
    }

    /// Soft-delete: `UPDATE folders SET deleted_at = now()`.
    pub async fn soft_delete(&mut self) -> laravel::Result<()> {
        let now: Timestamp = laravel::now().into();
        db::table("folders")
            .filter(col("id").eq(self.id))
            .update(values! { deleted_at: now })
            .await?;
        self.deleted_at = Some(now);
        Ok(())
    }

    /// Khoi phuc tu thung rac.
    pub async fn restore(&mut self) -> laravel::Result<()> {
        db::table("folders")
            .filter(col("id").eq(self.id))
            .update(values! { deleted_at: None::<Timestamp> })
            .await?;
        self.deleted_at = None;
        Ok(())
    }

    /// Xoa that khoi DB (khong dong den storage — goi
    /// `delete_files_in_storage` truoc neu can).
    pub async fn force_delete(&self) -> laravel::Result<()> {
        self.clone().delete().await?;
        Ok(())
    }

    /// Quyen cap qua quan he (`services::access_grants`); khong tinh admin toan cuc.
    pub async fn has_permission(&self, user: &User, permission: &str) -> laravel::Result<bool> {
        Ok(self
            .relation_of(user)
            .await?
            .is_some_and(|relation| relation.permissions().allows(permission)))
    }

    /// Quan he hieu luc cua user (cap thang hoac ke thua) dung bang `role`.
    pub async fn has_role(&self, user: &User, role: &str) -> laravel::Result<bool> {
        Ok(self
            .relation_of(user)
            .await?
            .is_some_and(|relation| relation.as_str() == role))
    }

    pub async fn relation_of(&self, user: &User) -> laravel::Result<Option<Relation>> {
        access_grants::folder_relation(user.id, self.id).await
    }

    /// Bo 4 quyen cua user tren folder nay (admin toan cuc pass het).
    pub async fn folder_permission(&self, user: &User) -> laravel::Result<FolderPermissions> {
        access_grants::folder_permissions(user.id, self.id).await
    }

    /// Moi nguoi vao duoc folder nay, ke ca nho ke thua, theo quan he hieu luc.
    pub async fn members(&self) -> laravel::Result<Members> {
        let mut members = Members::default();
        for member in access_grants::folder_members(self.id).await? {
            match member.relation {
                Relation::Admin => members.admin.push(member.user),
                Relation::Editor => members.editors.push(member.user),
                Relation::Viewer => members.viewers.push(member.user),
            }
        }
        Ok(members)
    }

    /// Chia se folder cho user: mot quan he tai day, ca cay ben duoi ke thua. Giu nguyen khi user
    /// da duoc cap thang quan he bang hoac manh hon.
    pub async fn assign_roles_to_user(&self, user: &User, role: &str) -> laravel::Result<()> {
        access_grants::add(Object::Folder(self.id), user.id, Self::parse_role(role)?).await
    }

    /// Go quan he `role` cap thang cho user tren folder nay va tren moi muc ben duoi.
    pub async fn remove_roles_from_user(&self, user: &User, role: &str) -> laravel::Result<()> {
        access_grants::revoke_tree(self.id, user.id, Some(Self::parse_role(role)?)).await
    }

    fn parse_role(role: &str) -> laravel::Result<Relation> {
        Relation::parse(role).ok_or_else(|| laravel::Error::msg(format!("vai tro thu muc khong hop le: {role}")))
    }

    /// Nguoi tao folder la admin cua no; da ke thua `admin` thi khong can them quan he.
    pub async fn grant_author(&self, author: &User) -> laravel::Result<()> {
        if self.relation_of(author).await? == Some(Relation::Admin) {
            return Ok(());
        }
        access_grants::add(Object::Folder(self.id), author.id, Relation::Admin).await
    }

    /// Sau khi chuyen folder sang cha khac: nguoi ke thua tu cha cu tu mat quyen, nguoi cua cha moi
    /// tu co quyen. Rieng nguoi chuyen giu it nhat quan he ho co truoc do (`before`).
    pub async fn keep_mover_access(&self, mover: &User, before: Option<Relation>) -> laravel::Result<()> {
        match before {
            Some(before) if self.relation_of(mover).await? < Some(before) => {
                access_grants::add(Object::Folder(self.id), mover.id, before).await
            }
            _ => Ok(()),
        }
    }

    /// Doi cot `permission` (CSV) cua folder nay + de quy xuong con.
    pub async fn update_children_permission(&self, permission: &str) -> laravel::Result<()> {
        let mut stack = vec![self.id];
        while let Some(folder_id) = stack.pop() {
            db::table("folders")
                .filter(col("id").eq(folder_id))
                .update(db::values! { permission: permission })
                .await?;
            for child in Self::children_with_trashed(folder_id).await? {
                stack.push(child.id);
            }
        }
        Ok(())
    }

    /// Xoa mem tat ca file + folder con (de quy).
    pub async fn delete_children(&self) -> laravel::Result<()> {
        let mut stack = vec![self.id];
        while let Some(folder_id) = stack.pop() {
            for mut file in crate::models::File::alive_in_folder(folder_id).await? {
                file.soft_delete().await?;
            }
            for mut child in Self::children_alive(folder_id).await? {
                child.soft_delete().await?;
                stack.push(child.id);
            }
        }
        Ok(())
    }

    /// Khoi phuc tat ca file + folder con da xoa mem (de quy).
    pub async fn restore_children(&self) -> laravel::Result<()> {
        let mut stack = vec![self.id];
        while let Some(folder_id) = stack.pop() {
            for mut file in crate::models::File::trashed_in_folder(folder_id).await? {
                file.restore().await?;
            }
            for mut child in Self::children_trashed(folder_id).await? {
                child.restore().await?;
                stack.push(child.id);
            }
        }
        Ok(())
    }

    /// Xoa object khoi storage cho moi file (ke ca file da xoa mem) trong
    /// cay folder nay. LECH SO VOI GOC (co chu y): ban PHP chi xoa file
    /// chua xoa mem (`$this->files` bo qua file trashed) nen file cua
    /// folder da vao thung rac khong bao gio bi xoa khoi storage — ro ri
    /// object. Ban nay xoa ca file trashed de xoa vinh vien that su hoat
    /// dong; Reviewer xac nhan.
    pub async fn delete_files_in_storage(&self) -> laravel::Result<()> {
        let mut stack = vec![self.id];
        while let Some(folder_id) = stack.pop() {
            for file in crate::models::File::all_in_folder(folder_id).await? {
                if file.file_type != "link" && file.path.is_some() {
                    // Boxed: opening the file's disk makes this future too big for a debug stack.
                    Box::pin(crate::services::storage::delete_object_for_file(&file)).await?;
                }
            }
            for child in Self::children_with_trashed(folder_id).await? {
                stack.push(child.id);
            }
        }
        Ok(())
    }

    /// Ten cac folder tu goc toi folder nay (khong gom ten folder goc),
    /// dung cho `breadcrumb` — giong `displayBreadcrumb()` goc.
    pub async fn display_breadcrumb(&self) -> laravel::Result<Vec<String>> {
        let mut names = Vec::new();
        let mut current = self.clone();
        while let Some(parent) = current.parent().await? {
            names.push(current.name.clone());
            current = parent;
        }
        names.reverse();
        Ok(names)
    }

    /// Duong dan day du dang `A/B/C` (khong gom ten folder goc).
    pub async fn full_path(&self) -> laravel::Result<String> {
        Ok(self.display_breadcrumb().await?.join("/"))
    }

    /// Tat ca folder con cua `parent_id` (Home: `Folder::home_id()`), moi
    /// node kem `childrens` de quy. Dung cho `foldersHome`.
    pub async fn get_all_children(parent_id: u64) -> laravel::Result<Vec<Self>> {
        Self::children_alive(parent_id).await
    }
}

#[factory(Folder)]
pub struct FolderFactory;

impl FolderFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Folder> {
        create!(Folder {
            name: fake.unique().name(),
            folder_id: None::<u64>,
        })
    }
}

impl FolderFactory {
    /// Home folder: top of the tree, no parent. Tests must not assume its id is 1.
    pub fn root(self) -> Self {
        self.state(|folder, _| folder.name("Home").folder_id(None::<u64>))
    }

    pub fn child_of(self, parent: &Folder) -> Self {
        let parent_id = parent.id;
        self.state(move |folder, _| folder.folder_id(Some(parent_id)))
    }

    /// "Gioi han truy cap" dang bat.
    pub fn restricted(self) -> Self {
        self.state(|folder, _| folder.is_restricted(true))
    }

    pub fn trashed(self) -> Self {
        self.state(|folder, _| folder.deleted_at(laravel::now()))
    }

    /// Like a folder made through the API: `author` is its folder admin.
    pub fn authored(self, author: &User) -> Self {
        let author = author.clone();
        self.after_creating(move |folder| {
            let author = author.clone();
            async move { folder.grant_author(&author).await }
        })
    }
}
