//! Property test: shared drive rows map back to the stored values (Req 4.1).
//!
//! Stores a drive row with generated values, then reads it through
//! `SharedDriveService::find` and `SharedDriveService::list`, which both map
//! `laravel::db::Row` with `row_to_drive`. All cases run in one
//! `#[laravel::test]`, i.e. one rolled-back transaction; every case creates its
//! own user and folder and only asserts on the drive it inserted.
mod support;

use app::models::{Folder, User};
use app::services::shared_drives::SharedDriveService;
use laravel::db;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone)]
struct Case {
    name: String,
}

fn case() -> impl Strategy<Value = Case> {
    // Latin-1 only: the test database may use a single-byte encoding (WIN1252).
    prop_oneof!["[A-Za-z0-9 _.-]{1,60}", "[ -~¡-ÿ]{1,255}"].prop_map(|name| Case { name })
}

fn cases() -> Vec<Case> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = case();
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

async fn run_case(c: &Case) -> laravel::Result<()> {
    let creator = User::factory().admin().create().await?;
    let root = Folder::factory().root().create().await?;
    let (name, root_id, creator_id) = (c.name.clone(), root.id, creator.id);

    db::query!(
        "INSERT INTO shared_drives (name, root_folder_id, created_by, created_at, updated_at) \
         VALUES ({name}, {root_id}, {creator_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM shared_drives WHERE root_folder_id = {root_id}")
        .scalar::<u64>()
        .await?
        .ok_or_else(|| laravel::Error::msg("stored drive not found"))?;

    let found = SharedDriveService::find(id)
        .await?
        .ok_or_else(|| laravel::Error::msg("find returned None"))?;
    let listed = SharedDriveService::list()
        .await?
        .into_iter()
        .find(|d| d.id == id)
        .ok_or_else(|| laravel::Error::msg("list did not return the drive"))?;

    for (source, drive) in [("find", &found), ("list", &listed)] {
        let same =
            drive.id == id && drive.name == c.name && drive.root_folder_id == root_id && drive.created_by == creator_id;
        if !same {
            return Err(laravel::Error::msg(format!(
                "{source} returned {drive:?}, stored ({id}, {:?}, {root_id}, {creator_id})",
                c.name
            )));
        }
    }
    Ok(())
}

// Feature: rust-framework-upgrade, Property 10: Shared drive row mapping round trip
// **Validates: Requirements 4.1**
#[laravel::test]
async fn shared_drive_row_mapping_round_trips(_app: Application) -> laravel::Result<()> {
    for (n, c) in cases().iter().enumerate() {
        run_case(c)
            .await
            .map_err(|e| laravel::Error::msg(format!("case {n} failed: {e:?}\ncase: {c:#?}")))?;
    }
    Ok(())
}
