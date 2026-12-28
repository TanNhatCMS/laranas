use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::{File, User};

/// Dấu đã đọc bình luận của một user trên một file (docs/spec-nextcloud-compat.md NC-17).
#[model(table = "comment_read_markers")]
pub struct CommentReadMarker {
    pub id: u64,
    pub user_id: u64,
    pub file_id: u64,
    pub read_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to]
    pub file: BelongsTo<File>,
}

#[factory(CommentReadMarker)]
pub struct CommentReadMarkerFactory;

impl CommentReadMarkerFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<CommentReadMarker> {
        create!(CommentReadMarker {
            read_at: Timestamp::from(laravel::now()),
            user: User::factory(),
            file: File::factory(),
        })
    }
}
