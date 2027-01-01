//! Baseline reference data every test relies on: the global roles `admin` and
//! `manager`. `member` is not stored: a user with neither role is a member
//! (`RolePolicy`). System permissions are created when an admin opens the list
//! (`system_permissions::ensure_catalog`); `Folder.{id}.*` roles and permissions
//! are created per folder by `Folder::init_authored_folder`.
//!
//! Goes through the `permissions` service, the single writer of the Spatie tables.
use laravel::db::seeder;

use crate::services::permissions;

/// Idempotent, so it is safe next to `laranas:seed-admin`, which creates the same roles.
#[seeder]
pub async fn roles() -> laravel::Result<()> {
    for role in ["admin", "manager"] {
        permissions::ensure_role(role).await?;
    }
    Ok(())
}
