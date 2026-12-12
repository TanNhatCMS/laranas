use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::{Timestamp, ToSpan};

use crate::models::{File, Folder, User};

/// Mot Share_Link (Req 6). Chi luu SHA-256 hex cua token (`token_hash`).
/// `revoked_at` NULL = con hieu luc. `shareable_type` = "file" | "folder".
#[model(table = "share_links")]
pub struct ShareLink {
    pub id: u64,
    pub token_hash: String,
    pub shareable_type: String,
    pub shareable_id: u64,
    pub role: String,
    pub expires_at: Option<Timestamp>,
    pub block_download: bool,
    pub created_by: u64,
    pub revoked_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to(foreign_key = "created_by")]
    pub creator: BelongsTo<User>,
}

/// Default: active, `viewer` link to a new folder? No: `shareable_*` point at id 0 until
/// you call `of_file` or `of_folder`, because the target is polymorphic.
#[factory(ShareLink)]
pub struct ShareLinkFactory;

impl ShareLinkFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<ShareLink> {
        create!(ShareLink {
            token_hash: fake.unique().alphanumeric(64),
            shareable_type: "folder".to_string(),
            shareable_id: 0u64,
            role: "viewer".to_string(),
            expires_at: None::<Timestamp>,
            block_download: false,
            creator: User::factory(),
            revoked_at: None::<Timestamp>,
        })
    }

    pub fn of_file(self, file: &File) -> Self {
        let id = file.id;
        self.state(move |link, _| link.shareable_type("file").shareable_id(id))
    }

    pub fn of_folder(self, folder: &Folder) -> Self {
        let id = folder.id;
        self.state(move |link, _| link.shareable_type("folder").shareable_id(id))
    }

    /// Stores the SHA-256 of `token`, so the test can resolve the link with the plain token.
    pub fn with_token(self, token: &str) -> Self {
        let hash = crate::services::share_links::hash_token(token);
        self.state(move |link, _| link.token_hash(hash.as_str()))
    }

    pub fn editor(self) -> Self {
        self.state(|link, _| link.role("editor"))
    }

    pub fn block_download(self) -> Self {
        self.state(|link, _| link.block_download(true))
    }

    pub fn expired(self) -> Self {
        self.state(|link, _| link.expires_at(Some(laravel::now() - 1.hour())))
    }

    pub fn revoked(self) -> Self {
        self.state(|link, _| link.revoked_at(Some(laravel::now())))
    }
}
