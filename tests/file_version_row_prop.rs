//! Property test: file version row mapping round trip (Req 4.2).
//!
//! `row_to_version` reads a `laravel::db::Row` and must return a `FileVersion`
//! whose fields equal the stored columns. Each case inserts `file_versions`
//! rows with generated values, then reads them back through
//! `FileVersionService::find` and `FileVersionService::list` (both map rows
//! with `row_to_version`) and compares every field with what was stored.
//!
//! Cases are drawn outside the test body and replayed inside the single
//! rolled-back transaction of `#[laravel::test]` (see `tests/support/mod.rs`).
//! Each case creates its own file and user and asserts only on its own rows.

mod support;

use std::collections::BTreeSet;

use app::models::{File, User};
use app::services::file_versions::{FileVersion, FileVersionService};
use laravel::db;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone)]
struct StoredVersion {
    version_number: i64,
    size: String,
    content_hash: String,
    storage_path: String,
}

#[derive(Debug, Clone)]
struct Case {
    versions: Vec<StoredVersion>,
}

fn stored_version(version_number: i64) -> impl Strategy<Value = StoredVersion> {
    (0i64..=i64::MAX, "[0-9a-f]{64}", "versions/[a-z0-9_./-]{1,60}").prop_map(
        move |(size, content_hash, storage_path)| StoredVersion {
            version_number,
            size: size.to_string(),
            content_hash,
            storage_path,
        },
    )
}

fn case() -> impl Strategy<Value = Case> {
    prop::collection::btree_set(1i64..1_000_000, 1..5)
        .prop_flat_map(|numbers: BTreeSet<i64>| numbers.into_iter().map(stored_version).collect::<Vec<_>>())
        .prop_map(|versions| Case { versions })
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

fn same(label: &str, got: &FileVersion, want: &FileVersion) -> Result<(), String> {
    if got == want {
        Ok(())
    } else {
        Err(format!("{label}: got {got:?}, want {want:?}"))
    }
}

async fn check_case(c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let file = File::factory().create().await.map_err(e)?;
    let creator = User::factory().create().await.map_err(e)?;
    let file_id = file.id;
    let created_by = creator.id;

    let mut expected = Vec::new();
    for v in &c.versions {
        let number = v.version_number;
        let size = v.size.clone();
        let hash = v.content_hash.clone();
        let path = v.storage_path.clone();
        let _ = db::query!(
            "INSERT INTO file_versions (file_id, version_number, size, content_hash, storage_path, created_by) \
             VALUES ({file_id}, {number}, {size}, {hash}, {path}, {created_by})"
        )
        .insert()
        .await
        .map_err(e)?;

        // `id` and `created_at` are assigned by the database: read them raw.
        let row = db::query!(
            "SELECT id, created_at FROM file_versions WHERE file_id = {file_id} AND version_number = {number}"
        )
        .select_one()
        .await
        .map_err(e)?
        .ok_or("inserted row not found")?;
        let id: u64 = row.try_get("id").map_err(e)?;
        let created_at: Timestamp = row.try_get("created_at").map_err(e)?;

        expected.push(FileVersion {
            id,
            file_id,
            version_number: number,
            size: v.size.clone(),
            content_hash: v.content_hash.clone(),
            storage_path: Some(v.storage_path.clone()),
            chunked: false,
            created_by,
            created_at,
        });
    }

    for want in &expected {
        let got = FileVersionService::find(file_id, want.version_number)
            .await
            .map_err(e)?
            .ok_or_else(|| format!("find: version {} missing", want.version_number))?;
        same("find", &got, want)?;
    }

    // `list` is ordered by version_number descending.
    expected.sort_by_key(|a| std::cmp::Reverse(a.version_number));
    let listed = FileVersionService::list(file_id).await.map_err(e)?;
    if listed.len() != expected.len() {
        return Err(format!("list: got {} rows, want {}", listed.len(), expected.len()));
    }
    for (got, want) in listed.iter().zip(&expected) {
        same("list", got, want)?;
    }
    Ok(())
}

// Feature: rust-framework-upgrade, Property 11: File version row mapping round trip
// **Validates: Requirements 4.2**
#[laravel::test]
async fn file_version_row_mapping_round_trips(_app: Application) -> laravel::Result<()> {
    for (n, c) in cases().iter().enumerate() {
        if let Err(message) = check_case(c).await {
            panic!("case {n} failed: {message}\ncase: {c:#?}");
        }
    }
    Ok(())
}
