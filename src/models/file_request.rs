use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::{Timestamp, ToSpan};

use crate::models::{Folder, User};

/// File request (Req 14.4): link tai len cong khai vao dung mot folder.
/// Chi luu SHA-256 hex cua token (`token_hash`), giong `share_links`.
#[model(table = "file_requests")]
pub struct FileRequest {
    pub id: u64,
    pub folder_id: u64,
    pub token_hash: String,
    pub created_by: u64,
    pub expires_at: Option<Timestamp>,
    pub created_at: Option<Timestamp>,
    #[belongs_to]
    pub folder: BelongsTo<Folder>,
    #[belongs_to(foreign_key = "created_by")]
    pub creator: BelongsTo<User>,
}

#[factory(FileRequest)]
pub struct FileRequestFactory;

impl FileRequestFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<FileRequest> {
        create!(FileRequest {
            folder: Folder::factory(),
            token_hash: fake.unique().alphanumeric(64),
            creator: User::factory(),
            expires_at: None::<Timestamp>,
        })
    }

    pub fn expired(self) -> Self {
        self.state(|request, _| request.expires_at(Some(laravel::now() - 1.hour())))
    }
}
