use laravel::db::{self, col, values};
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::User;
use crate::services::permissions::{self, FolderPermissions};

pub const PERMISSIONS: [&str; 4] = ["create", "read", "update", "delete"];
pub const ROLES: [&str; 3] = ["admin", "editor", "viewer"];

#[model]
pub struct Folder {
    pub id: u64,
    pub name: String,
    #[default]
    pub permission: String,
    pub folder_id: Option<u64>,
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

    pub async fn has_permission(&self, user: &User, permission: &str) -> laravel::Result<bool> {
        user.has_permission_to(&format!("Folder.{}.{}", self.id, permission))
            .await
    }

    pub async fn has_role(&self, user: &User, role: &str) -> laravel::Result<bool> {
        user.has_role(&format!("Folder.{}.{}", self.id, role)).await
    }

    /// Bo 4 quyen cua user tren folder nay (admin toan cuc pass het).
    pub async fn folder_permission(&self, user: &User) -> laravel::Result<FolderPermissions> {
        user.folder_permissions(self.id).await
    }

    pub async fn members(&self) -> laravel::Result<Members> {
        Ok(Members {
            admin: permissions::users_with_role(&format!("Folder.{}.admin", self.id)).await?,
            editors: permissions::users_with_role(&format!("Folder.{}.editor", self.id)).await?,
            viewers: permissions::users_with_role(&format!("Folder.{}.viewer", self.id)).await?,
        })
    }

    /// Tao 4 permission + 3 role `Folder.{id}.*` cho folder moi, gan quyen
    /// theo dung ban goc: admin=4 quyen, editor=create/read/update,
    /// viewer=read.
    pub async fn init_authored_folder(&self) -> laravel::Result<()> {
        for permission in PERMISSIONS {
            permissions::ensure_permission(&format!("Folder.{}.{}", self.id, permission)).await?;
        }
        for role in ROLES {
            let role_id = permissions::ensure_role(&format!("Folder.{}.{}", self.id, role)).await?;
            let granted: &[&str] = match role {
                "admin" => &["create", "read", "update", "delete"],
                "editor" => &["create", "read", "update"],
                _ => &["read"],
            };
            for permission in granted {
                let perm_id = permissions::ensure_permission(&format!("Folder.{}.{}", self.id, permission)).await?;
                permissions::give_permission_to_role(role_id, perm_id).await?;
            }
        }
        Ok(())
    }

    /// Gan role cho user tren folder nay + de quy xuong tat ca folder con.
    pub async fn assign_roles_to_user(&self, user: &User, role: &str) -> laravel::Result<()> {
        let mut stack = vec![self.id];
        while let Some(folder_id) = stack.pop() {
            user.assign_role(&format!("Folder.{folder_id}.{role}")).await?;
            for child in Self::children_with_trashed(folder_id).await? {
                stack.push(child.id);
            }
        }
        Ok(())
    }

    /// Go role khoi user tren folder nay + de quy xuong tat ca folder con.
    pub async fn remove_roles_from_user(&self, user: &User, role: &str) -> laravel::Result<()> {
        let mut stack = vec![self.id];
        while let Some(folder_id) = stack.pop() {
            user.remove_role(&format!("Folder.{folder_id}.{role}")).await?;
            for child in Self::children_with_trashed(folder_id).await? {
                stack.push(child.id);
            }
        }
        Ok(())
    }

    /// Sau khi tao folder con: ke thua role cua cac member cua folder cha
    /// (chi khi cha khong phai folder goc — goc co `folder_id = null`).
    pub async fn assign_role_after_create(&self, parent: &Folder) -> laravel::Result<()> {
        if parent.folder_id.is_none() {
            return Ok(());
        }
        let members = parent.members().await?;
        for user in &members.admin {
            self.assign_roles_to_user(user, "admin").await?;
        }
        for user in &members.editors {
            self.assign_roles_to_user(user, "editor").await?;
        }
        for user in &members.viewers {
            self.assign_roles_to_user(user, "viewer").await?;
        }
        Ok(())
    }

    /// Khi chuyen folder khoi `old_parent`: go role ma user cung co tren cha cu (coi la ke
    /// thua) khoi ca cay. DB khong ghi nguon cua role, nen role cap rieng trung voi cha cu
    /// cung bi go; role khac cha cu va moi role cua `mover` duoc giu. Cha la folder goc thi
    /// khong go gi, vi `assign_role_after_create` cung khong ke thua tu folder goc.
    pub async fn drop_inherited_roles(&self, old_parent: &Folder, mover: &User) -> laravel::Result<()> {
        if old_parent.folder_id.is_none() {
            return Ok(());
        }
        let members = old_parent.members().await?;
        for (role, users) in [
            ("admin", &members.admin),
            ("editor", &members.editors),
            ("viewer", &members.viewers),
        ] {
            for user in users.iter().filter(|user| user.id != mover.id) {
                self.remove_roles_from_user(user, role).await?;
            }
        }
        Ok(())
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

    pub fn trashed(self) -> Self {
        self.state(|folder, _| folder.deleted_at(laravel::now()))
    }

    /// Like a folder made through the API: creates the `Folder.{id}.*` roles and
    /// permissions and makes `author` its folder admin.
    pub fn authored(self, author: &User) -> Self {
        let author = author.clone();
        self.after_creating(move |folder| {
            let author = author.clone();
            async move {
                folder.init_authored_folder().await?;
                folder.assign_roles_to_user(&author, "admin").await
            }
        })
    }
}
