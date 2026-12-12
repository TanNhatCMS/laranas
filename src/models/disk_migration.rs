use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::StorageDisk;

/// Tien trinh di chuyen du lieu giua hai Storage_Disk (Req 5.2).
/// `status` = "queued" | "running" | "cancelled" | "completed" | "failed".
#[model(table = "disk_migrations")]
pub struct DiskMigration {
    pub id: u64,
    pub source_disk_id: u64,
    pub target_disk_id: u64,
    pub status: String,
    pub total_files: i64,
    pub moved_files: i64,
    pub failed_files: i64,
    pub bytes_moved: i64,
    pub started_at: Option<Timestamp>,
    pub finished_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to(foreign_key = "source_disk_id")]
    pub source: BelongsTo<StorageDisk>,
    #[belongs_to(foreign_key = "target_disk_id")]
    pub target: BelongsTo<StorageDisk>,
}

/// Default: `queued` migration between two new disks. Pick the disks with
/// `for_(DiskMigration::source, &a).for_(DiskMigration::target, &b)`.
#[factory(DiskMigration)]
pub struct DiskMigrationFactory;

impl DiskMigrationFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<DiskMigration> {
        create!(DiskMigration {
            source: StorageDisk::factory(),
            target: StorageDisk::factory(),
            status: "queued".to_string(),
            total_files: 0,
            moved_files: 0,
            failed_files: 0,
            bytes_moved: 0,
        })
    }

    pub fn running(self) -> Self {
        self.state(|migration, _| migration.status("running").started_at(Some(laravel::now())))
    }

    pub fn cancelled(self) -> Self {
        self.state(|migration, _| {
            migration
                .status("cancelled")
                .started_at(Some(laravel::now()))
                .finished_at(Some(laravel::now()))
        })
    }

    pub fn completed(self) -> Self {
        self.state(|migration, _| {
            migration
                .status("completed")
                .started_at(Some(laravel::now()))
                .finished_at(Some(laravel::now()))
        })
    }
}
