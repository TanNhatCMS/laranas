use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::{Timestamp, ToSpan};

use crate::models::{Folder, User};

/// Phien upload chia manh (Req 11). `status`: `in_progress` | `completed` |
/// `expired`. `last_activity_at` la moc de quet het han 24 gio.
#[model(table = "upload_sessions")]
pub struct UploadSession {
    pub id: u64,
    pub user_id: u64,
    pub folder_id: u64,
    pub file_name: String,
    pub declared_size: i64,
    pub part_size: i64,
    pub status: String,
    pub last_activity_at: Timestamp,
    /// Khoa cua `uploads/{user}/{key}` khi phien den tu WebDAV kieu Nextcloud;
    /// NULL voi phien cua API LaraNAS.
    #[default]
    pub dav_key: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to]
    pub folder: BelongsTo<Folder>,
}

/// Default: `in_progress` session for a 1 KiB file in 512-byte parts.
#[factory(UploadSession)]
pub struct UploadSessionFactory;

impl UploadSessionFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<UploadSession> {
        create!(UploadSession {
            user: User::factory(),
            folder: Folder::factory(),
            file_name: format!("{}.bin", fake.unique().slug()),
            declared_size: 1024i64,
            part_size: 512i64,
            status: "in_progress".to_string(),
            last_activity_at: laravel::now(),
        })
    }

    pub fn completed(self) -> Self {
        self.state(|session, _| session.status("completed"))
    }

    /// Inactive for more than the 24 h window, status set to `expired`.
    pub fn expired(self) -> Self {
        self.state(|session, _| session.status("expired").last_activity_at(laravel::now() - 25.hours()))
    }
}
