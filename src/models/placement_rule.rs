use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::{Folder, StorageDisk};

/// Quy tac dat file moi vao disk theo folder hoac Shared_Drive (Req 4.11).
/// Dung mot trong hai `folder_id` / `shared_drive_id`.
#[model(table = "placement_rules")]
pub struct PlacementRule {
    pub id: u64,
    pub folder_id: Option<u64>,
    pub shared_drive_id: Option<u64>,
    pub disk_id: u64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub disk: BelongsTo<StorageDisk>,
}

/// Default: rule for a new disk with neither key set; call `by_folder` or
/// `by_shared_drive` (and `for_(PlacementRule::disk, &disk)` to pick the disk).
#[factory(PlacementRule)]
pub struct PlacementRuleFactory;

impl PlacementRuleFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<PlacementRule> {
        create!(PlacementRule {
            folder_id: None::<u64>,
            shared_drive_id: None::<u64>,
            disk: StorageDisk::factory(),
        })
    }

    pub fn by_folder(self, folder: &Folder) -> Self {
        let id = folder.id;
        self.state(move |rule, _| rule.folder_id(Some(id)).shared_drive_id(None::<u64>))
    }

    /// `drive_id` comes from `support::shared_drive(..)` (shared drives are not models).
    pub fn by_shared_drive(self, drive_id: u64) -> Self {
        self.state(move |rule, _| rule.shared_drive_id(Some(drive_id)).folder_id(None::<u64>))
    }
}
