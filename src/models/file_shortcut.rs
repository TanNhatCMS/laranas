use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

#[model]
pub struct FileShortcut {
    pub id: i64,
    pub user_id: i64,
    pub file_id: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[factory(FileShortcut)]
pub struct FileShortcutFactory;

impl FileShortcutFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<FileShortcut> {
        create!(FileShortcut {
            user_id: fake.number(1..1000),
            file_id: fake.number(1..1000),
        })
    }
}
