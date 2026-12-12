//! BIGINT keys of the permission tables on PostgreSQL (Task 3.25;
//! Requirements 21.19, 21.40).
//!
//! The `library::` functions are called directly.

use app::services::permissions::library;
use laravel::db;
use laravel::testing::prelude::*;

const BIGINT_COLUMNS: [(&str, &str); 8] = [
    ("roles", "id"),
    ("permissions", "id"),
    ("role_has_permissions", "role_id"),
    ("role_has_permissions", "permission_id"),
    ("model_has_roles", "role_id"),
    ("model_has_roles", "model_id"),
    ("model_has_permissions", "permission_id"),
    ("model_has_permissions", "model_id"),
];

const EDGE_IDS: [u64; 2] = [0, i64::MAX as u64];

/// **Validates: Requirements 21.19, 21.40**
#[laravel::test]
async fn permission_keys_are_bigint(_app: Application) -> laravel::Result<()> {
    for (table, column) in BIGINT_COLUMNS {
        let data_type = db::query!(
            "SELECT data_type FROM information_schema.columns \
             WHERE table_schema = current_schema() AND table_name = {table} AND column_name = {column}"
        )
        .scalar::<String>()
        .await?;
        assert_eq!(data_type.as_deref(), Some("bigint"), "{table}.{column}");
    }
    Ok(())
}

/// **Validates: Requirements 21.19, 21.40**
#[laravel::test]
async fn library_backend_handles_zero_and_i64_max_model_ids(_app: Application) -> laravel::Result<()> {
    for id in EDGE_IDS {
        assert!(!library::has_role(id, "bigint-library").await?, "id {id} before");
        library::assign_role(id, "bigint-library").await?;
        assert!(library::has_role(id, "bigint-library").await?, "id {id}");
        assert!(!library::has_role(id, "bigint-other").await?, "id {id} other role");
    }
    // The two ids do not alias each other.
    library::remove_role(0, "bigint-library").await?;
    assert!(!library::has_role(0, "bigint-library").await?);
    assert!(library::has_role(i64::MAX as u64, "bigint-library").await?);
    Ok(())
}
