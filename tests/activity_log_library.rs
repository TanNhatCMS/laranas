//! Write path of `ActivityLogService` through `spatie-laravel-activitylog`, on a
//! temporary SQLite database migrated with the application's migrations.
use app::services::activity_log::{
    ACTION_DELETED, ACTION_RENAMED, ActivityFilter, ActivityLogService, CAUSER_TYPE_USER, LOG_NAME, SUBJECT_TYPE_FILE,
};
use app::services::share_links::ShareableKind;
use laravel::db;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;
use spatie_activitylog::{ActivityLog, ModelRef};

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/activity-log-library");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "activity-library-test-secret-0123456789"),
        ])
        .create()
}

async fn count() -> laravel::Result<u64> {
    db::table("activity_log").count().await
}

#[tokio::test(flavor = "multi_thread")]
async fn recorded_action_writes_one_row_with_library_columns() -> laravel::Result<()> {
    let app = application();
    app.scope(async || {
        ActivityLogService::record(
            Some(7),
            ACTION_RENAMED,
            ShareableKind::File,
            42,
            Some(json!({ "from": "a", "to": "b" })),
        )
        .await;
        assert_eq!(count().await?, 1);
        let row = db::query!(
            "SELECT log_name, description, event, subject_type, subject_id, causer_type, causer_id, \
             properties, attribute_changes FROM activity_log"
        )
        .select()
        .await?
        .remove(0);
        assert_eq!(row.try_get::<String>("log_name")?, LOG_NAME);
        assert_eq!(row.try_get::<String>("description")?, ACTION_RENAMED);
        assert_eq!(row.try_get::<String>("event")?, ACTION_RENAMED);
        assert_eq!(row.try_get::<String>("subject_type")?, SUBJECT_TYPE_FILE);
        assert_eq!(row.try_get::<String>("subject_id")?, "42");
        assert_eq!(row.try_get::<String>("causer_type")?, CAUSER_TYPE_USER);
        assert_eq!(row.try_get::<String>("causer_id")?, "7");
        let properties: serde_json::Value = row.try_get("properties")?;
        assert_eq!(properties, json!({ "from": "a", "to": "b" }));
        Ok(())
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn anonymous_causer_and_missing_properties_are_readable() -> laravel::Result<()> {
    let app = application();
    app.scope(async || {
        ActivityLogService::record(None, ACTION_DELETED, ShareableKind::Folder, 3, None).await;
        let row = db::query!("SELECT causer_type, causer_id FROM activity_log")
            .select()
            .await?
            .remove(0);
        assert_eq!(row.try_get::<Option<String>>("causer_type")?, None);
        assert_eq!(row.try_get::<Option<String>>("causer_id")?, None);

        let page = ActivityLogService::query(&ActivityFilter::default(), 1, 10).await?;
        assert_eq!(page.entries.len(), 1);
        let entry = &page.entries[0];
        assert_eq!(entry.action, ACTION_DELETED);
        assert_eq!(entry.subject_id.as_deref(), Some("3"));
        assert!(entry.causer_id.is_none());
        Ok(())
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn migration_adds_event_and_attribute_changes_columns() -> laravel::Result<()> {
    let app = application();
    app.scope(async || {
        let connection = db::default_connection()?;
        assert!(connection.schema().has_column("activity_log", "event").await?);
        assert!(
            connection
                .schema()
                .has_column("activity_log", "attribute_changes")
                .await?
        );
        Ok(())
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn clean_keeps_rows_newer_than_retention() -> laravel::Result<()> {
    let app = application();
    app.scope(async || {
        let logger = laravel::resolve::<ActivityLog>().await?;
        assert_eq!(logger.config().clean_after_days, 3650);
        assert_eq!(logger.config().default_log_name.as_deref(), Some(LOG_NAME));
        let day = 86_400;
        let now = laravel::now().timestamp().as_second();
        for (age_days, description) in [(3000, "recent"), (4000, "ancient")] {
            let created = Timestamp::from_second(now - age_days * day).expect("timestamp");
            logger
                .activity()
                .performed_on(ModelRef::new(SUBJECT_TYPE_FILE, "1"))
                .caused_by_anonymous()
                .created_at(created)
                .log(description)
                .await
                .map_err(|e| laravel::Error::msg(e.to_string()))?;
        }
        Ok::<_, laravel::Error>(())
    })
    .await?;
    app.command("activitylog:clean").await.assert_successful();
    app.scope(async || {
        let left: Vec<String> = db::query!("SELECT description FROM activity_log")
            .select()
            .await?
            .iter()
            .map(|row| row.try_get("description"))
            .collect::<laravel::Result<_>>()?;
        assert_eq!(left, ["recent"]);
        Ok::<_, laravel::Error>(())
    })
    .await
}
