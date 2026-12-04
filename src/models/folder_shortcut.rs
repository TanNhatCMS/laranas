use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

#[model]
pub struct FolderShortcut {
    pub id: u64,
    pub user_id: u64,
    pub folder_id: u64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[factory(FolderShortcut)]
pub struct FolderShortcutFactory;

impl FolderShortcutFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<FolderShortcut> {
        create!(FolderShortcut {
            user_id: fake.number(1..1000),
            folder_id: fake.number(1..1000),
        })
    }
}
