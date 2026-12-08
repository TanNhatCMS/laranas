use laravel::auth::{Authenticatable, RememberToken};
use laravel::hash::PasswordHash;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::services::permissions;

#[model(morph = "App\\Models\\User")]
#[derive(Authenticatable)]
pub struct User {
    pub id: u64,
    pub name: String,
    #[auth(username)]
    pub username: String,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl User {
    /// Spatie `hasRole` — query truc tiep 5 bang spatie (khong co cache
    /// permission nhu ban PHP; xem ke-hoach §2.1).
    pub async fn has_role(&self, role: &str) -> laravel::Result<bool> {
        permissions::has_role(self.id, role).await
    }

    /// Spatie `hasPermissionTo` / `can` — quyen truc tiep hoac qua role.
    pub async fn has_permission_to(&self, permission: &str) -> laravel::Result<bool> {
        permissions::has_permission(self.id, permission).await
    }

    pub async fn assign_role(&self, role: &str) -> laravel::Result<()> {
        permissions::assign_role(self.id, role).await
    }

    pub async fn remove_role(&self, role: &str) -> laravel::Result<()> {
        permissions::remove_role(self.id, role).await
    }

    /// Spatie `getRoleNames()`.
    pub async fn role_names(&self) -> laravel::Result<Vec<String>> {
        permissions::role_names(self.id).await
    }

    /// Bo 4 quyen cua user tren mot folder.
    pub async fn folder_permissions(&self, folder_id: u64) -> laravel::Result<permissions::FolderPermissions> {
        permissions::folder_permissions(self.id, folder_id).await
    }
}

#[factory(User)]
pub struct UserFactory;

impl UserFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<User> {
        create!(User {
            name: fake.name(),
            username: fake.unique().user_name(),
            password: "1234",
            remember_token: Some(RememberToken::from(fake.alphanumeric(10))),
        })
    }
}

#[cfg(test)]
mod tests {
    use laravel::model::Model;

    use super::User;
    use crate::services::{activity_log, permissions};

    #[test]
    fn user_morph_matches_permission_and_activity_log_types() {
        assert_eq!(User::META.morph, "App\\Models\\User");
        assert_eq!(User::META.morph, permissions::MODEL_TYPE);
        assert_eq!(User::META.morph, activity_log::CAUSER_TYPE_USER);
    }
}
