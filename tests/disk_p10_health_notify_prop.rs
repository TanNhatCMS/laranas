//! Property 10: a notification is sent only when the health state changes from
//! `online` to `offline`/`degraded` (Req 3.7).
//! **Validates: Requirements 3.7**
use app::models::StorageDisk;
use app::services::disk_health::{DiskHealthService, HealthStatus, should_notify};
use app::services::disk_registry::{CreateDiskInput, DiskConfig, DiskRegistry, LocalDiskConfig};
use laravel::db::{self, col, values};
use proptest::prelude::*;

fn status() -> impl Strategy<Value = HealthStatus> {
    prop_oneof![
        Just(HealthStatus::Online),
        Just(HealthStatus::Degraded),
        Just(HealthStatus::Offline),
    ]
}

/// Independent reference: count transitions by name, not by calling `should_notify`.
fn reference_count(start: HealthStatus, seq: &[HealthStatus]) -> usize {
    let mut states = vec![start];
    states.extend_from_slice(seq);
    states
        .windows(2)
        .filter(|w| {
            matches!(
                (w[0], w[1]),
                (HealthStatus::Online, HealthStatus::Degraded | HealthStatus::Offline)
            )
        })
        .count()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn notifications_equal_online_to_unhealthy_transitions(
        start in status(),
        seq in proptest::collection::vec(status(), 0..40),
    ) {
        let mut prev = start;
        let mut sent = 0;
        for next in &seq {
            if should_notify(prev, *next) {
                sent += 1;
            }
            prev = *next;
        }
        prop_assert_eq!(sent, reference_count(start, &seq));
    }

    #[test]
    fn no_notification_without_leaving_online(prev in status(), next in status()) {
        if prev == next || prev != HealthStatus::Online {
            prop_assert!(!should_notify(prev, next));
        } else {
            prop_assert!(should_notify(prev, next));
        }
    }
}

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/disk-p10");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "disk-p10-test-secret-0123456789abc"),
        ])
        .create()
}

async fn health_rows(id: u64) -> i64 {
    let id = id.to_string();
    db::query!(
        "SELECT COUNT(*) FROM activity_log WHERE subject_id = {id} AND subject_type = 'StorageDisk' \
         AND description LIKE 'disk_health_%'"
    )
    .scalar()
    .await
    .unwrap()
    .unwrap()
}

/// The disk is registered on a real directory, then its mount_path is pointed at a
/// regular file so the probe fails. Nothing is deleted.
#[test]
fn check_one_logs_once_on_online_to_offline_and_not_again() {
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let dir = std::env::temp_dir()
                .join("laranas-disk-p10-it")
                .join(uuid::Uuid::new_v4().to_string());
            std::fs::create_dir_all(&dir).unwrap();
            let mount = dir.to_string_lossy().into_owned();
            let disk = DiskRegistry::create(CreateDiskInput {
                name: "P10 Disk".to_string(),
                read_only: false,
                config: DiskConfig::Local(LocalDiskConfig { mount_path: mount }),
            })
            .await
            .unwrap();
            let id = disk.id;

            let file = dir.join("not-a-dir");
            std::fs::write(&file, b"x").unwrap();
            let broken = serde_json::json!({ "mount_path": file.to_string_lossy() });
            db::table("storage_disks")
                .filter(col("id").eq(id))
                .update(values! { health_status: "online".to_string(), config: broken })
                .await
                .unwrap();

            let before = StorageDisk::find(id).await.unwrap().unwrap();
            assert_eq!(health_rows(id).await, 0);
            let first = DiskHealthService::check_one(&before).await.unwrap();
            assert_eq!(first.status, HealthStatus::Offline);
            assert_eq!(health_rows(id).await, 1);

            let after = StorageDisk::find(id).await.unwrap().unwrap();
            assert_eq!(after.health_status, "offline");
            let second = DiskHealthService::check_one(&after).await.unwrap();
            assert_eq!(second.status, HealthStatus::Offline);
            assert_eq!(health_rows(id).await, 1);
        }));
}
