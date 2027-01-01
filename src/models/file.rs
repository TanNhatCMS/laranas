use laravel::db::{self, col, values};
use laravel::model::{BelongsTo, Faker, IntoCreate, Model, create, factory, model};
use laravel::time::Timestamp;

use crate::models::{Folder, StorageDisk, User};
use crate::services::access_grants::{self, FolderPermissions};
use spatie_medialibrary::{Collection, HasMedia, ModelRef};

pub const TYPES: [&str; 6] = ["link", "document", "image", "video", "audio", "file"];
pub const IMAGE_MIME: [&str; 6] = [
    "image/jpeg",
    "image/png",
    "image/gif",
    "image/bmp",
    "image/svg+xml",
    "image/webp",
];
pub const VIDEO_MIME: [&str; 3] = ["video/mp4", "video/ogg", "video/webm"];
pub const AUDIO_MIME: [&str; 3] = ["audio/mpeg", "audio/ogg", "audio/wav"];
pub const DOCUMENT_MIME: [&str; 11] = [
    "application/pdf",
    "application/msword",
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    "application/vnd.ms-excel",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    "application/vnd.ms-powerpoint",
    "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    "application/zip",
    "application/x-7z-compressed",
    "application/x-tar",
    "application/x-gzip",
];

/// MIME duoc phep upload (goc: chi image + document; video/audio bi chan
/// o buoc MIME check trong `store()` du `determineFileType` van phan biet
/// chung — giu dung hanh vi nay).
pub fn is_uploadable_mime(mime: &str) -> bool {
    IMAGE_MIME.contains(&mime) || DOCUMENT_MIME.contains(&mime)
}

/// Port `FileController::determineFileType` goc.
pub fn determine_file_type(mime: &str) -> &'static str {
    if IMAGE_MIME.contains(&mime) {
        "image"
    } else if VIDEO_MIME.contains(&mime) {
        "video"
    } else if AUDIO_MIME.contains(&mime) {
        "audio"
    } else if DOCUMENT_MIME.contains(&mime) {
        "document"
    } else {
        "file"
    }
}

#[model]
pub struct File {
    pub id: u64,
    pub name: Option<String>,
    pub path: Option<String>,
    #[column("type")]
    pub file_type: String,
    pub size: i64,
    pub folder_id: u64,
    pub user_id: u64,
    pub disk_id: Option<u64>,
    /// Etag cho optimistic lock: tang moi lan file doi (`services::changes`).
    #[default]
    pub version: i64,
    /// SHA-256 cua noi dung hien tai (NULL voi file cu chua tinh).
    pub checksum_sha256: Option<String>,
    pub deleted_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub folder: BelongsTo<Folder>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

impl File {
    pub async fn find_alive(id: u64) -> laravel::Result<Option<Self>> {
        Self::query()
            .filter(Self::deleted_at.is_null() & Self::id.eq(id))
            .first()
            .await
    }

    pub async fn find_with_trashed(id: u64) -> laravel::Result<Option<Self>> {
        Self::find(id).await
    }

    /// File chua xoa mem trong mot folder.
    pub async fn alive_in_folder(folder_id: u64) -> laravel::Result<Vec<Self>> {
        Self::query()
            .filter(Self::deleted_at.is_null() & Self::folder_id.eq(folder_id))
            .order_by(Self::id)
            .get()
            .await
    }

    /// File da xoa mem trong mot folder.
    pub async fn trashed_in_folder(folder_id: u64) -> laravel::Result<Vec<Self>> {
        Self::query()
            .filter(Self::deleted_at.is_not_null() & Self::folder_id.eq(folder_id))
            .order_by(Self::id)
            .get()
            .await
    }

    /// Tat ca file trong mot folder (ke ca da xoa mem).
    pub async fn all_in_folder(folder_id: u64) -> laravel::Result<Vec<Self>> {
        Self::query()
            .filter(Self::folder_id.eq(folder_id))
            .order_by(Self::id)
            .get()
            .await
    }

    pub async fn count_alive_in_folder(folder_id: u64) -> laravel::Result<u64> {
        Self::query()
            .filter(Self::deleted_at.is_null() & Self::folder_id.eq(folder_id))
            .count()
            .await
    }

    pub fn is_trashed(&self) -> bool {
        self.deleted_at.is_some()
    }

    pub async fn soft_delete(&mut self) -> laravel::Result<()> {
        let now: Timestamp = laravel::now().into();
        db::table("files")
            .filter(col("id").eq(self.id))
            .update(values! { deleted_at: now })
            .await?;
        self.deleted_at = Some(now);
        Ok(())
    }

    pub async fn restore(&mut self) -> laravel::Result<()> {
        db::table("files")
            .filter(col("id").eq(self.id))
            .update(values! { deleted_at: None::<Timestamp> })
            .await?;
        self.deleted_at = None;
        Ok(())
    }

    pub async fn force_delete(&self) -> laravel::Result<()> {
        self.clone().delete().await?;
        Ok(())
    }

    pub async fn has_permission(&self, user: &User, permission: &str) -> laravel::Result<bool> {
        Ok(self.file_permissions(user).await?.allows(permission))
    }

    /// Quyen tu thu muc chua file va tu quan he cap thang tren file (admin toan cuc pass het).
    pub async fn file_permissions(&self, user: &User) -> laravel::Result<FolderPermissions> {
        access_grants::file_permissions(user.id, self).await
    }

    /// Ten nguoi upload (dung cho field dong `upload_by`).
    pub async fn upload_by_name(&self) -> laravel::Result<String> {
        match User::find(self.user_id).await? {
            Some(user) => Ok(user.name),
            None => Ok(String::new()),
        }
    }
}

/// Media collection holding the file's generated thumbnail (one PNG).
pub const THUMBNAIL_COLLECTION: &str = "thumbnail";

pub fn thumbnail_collection() -> Collection {
    Collection::new(THUMBNAIL_COLLECTION).single_file()
}

impl File {
    /// Media owner of file `id`; the media key is `i64`, so ids above `i64::MAX` are rejected.
    pub fn media_owner_for(id: u64) -> spatie_medialibrary::Result<ModelRef> {
        let key = i64::try_from(id)
            .map_err(|_| spatie_medialibrary::Error::Invalid(format!("file id {id} does not fit a media owner key")))?;
        Ok(ModelRef::new(Self::META.morph, key))
    }
}

impl HasMedia for File {
    fn media_owner(&self) -> spatie_medialibrary::Result<ModelRef> {
        Self::media_owner_for(self.id)
    }

    fn media_collections(&self) -> Vec<Collection> {
        vec![thumbnail_collection()]
    }
}

#[factory(File)]
pub struct FileFactory;

impl FileFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<File> {
        create!(File {
            name: Some(fake.unique().name()),
            path: Some(fake.url()),
            file_type: fake.pick(&TYPES).to_string(),
            size: fake.number(0..100000),
            folder: Folder::factory(),
            user: User::factory(),
        })
    }

    /// Image file with a `.png` name.
    pub fn image(self) -> Self {
        self.state(|file, fake| {
            file.file_type("image")
                .name(Some(format!("{}.png", fake.unique().slug())))
        })
    }

    /// Object path on the disk. The default is a fake URL, which no disk can store.
    pub fn with_path(self, path: impl Into<String>) -> Self {
        let path = path.into();
        self.state(move |file, _| file.path(Some(path.clone())))
    }

    pub fn trashed(self) -> Self {
        self.state(|file, _| file.deleted_at(laravel::now()))
    }

    pub fn on_disk(self, disk: &StorageDisk) -> Self {
        let disk_id = disk.id;
        self.state(move |file, _| file.disk_id(Some(disk_id)))
    }
}
