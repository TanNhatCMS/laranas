use std::sync::Arc;

use serde_json::json;
use spatie_health::checks::{
    CacheCheck, DatabaseCheck, DebugModeCheck, LaravelDatabase, QueueCheck, RedisCheck, RedisDiagnostics,
    UsedDiskSpaceCheck,
};
use spatie_health::integration::{HealthFactory, blocking};
use spatie_health::{Check, CheckResult, Context, Health, Snapshot};

use super::config::HealthSettings;
use crate::config::redis_enabled;
use crate::models::StorageDisk;

pub fn factory() -> HealthFactory {
    HealthFactory(Arc::new(build_health))
}

fn build_health() -> spatie_health::Result<Health> {
    let settings = laravel::config().section::<HealthSettings>().clone();
    let mut health = Health::configured()?;
    let mut checks = vec![
        UsedDiskSpaceCheck::new()
            .warn_when_used_space_is_above_percentage(70)
            .fail_when_used_space_is_above_percentage(90)
            .registered(),
        DatabaseCheck::new(Arc::new(LaravelDatabase)).registered(),
        CacheCheck::new().registered(),
        QueueCheck::new().registered(),
        DebugModeCheck::new()
            .expected_to_be(settings.debug_mode_expected)
            .registered(),
    ];
    if redis_enabled() {
        checks.push(RedisCheck::new(Arc::new(LaravelRedisProbe)).registered());
    }
    checks.push(StorageDisksCheck.registered());
    health.checks(checks)?;
    Ok(health)
}

/// Redis probe on the application connection; the library's own is behind the
/// `service-clients` feature.
pub struct LaravelRedisProbe;

impl RedisDiagnostics for LaravelRedisProbe {
    fn ping(&self, name: &str) -> spatie_health::Result<bool> {
        let connection = laravel::redis::connection(name)?;
        let pong: String = tokio::runtime::Handle::current().block_on(async { connection.command("PING").await })?;
        Ok(pong == "PONG")
    }

    fn used_memory_bytes(&self, name: &str) -> spatie_health::Result<u64> {
        let connection = laravel::redis::connection(name)?;
        let info: String =
            tokio::runtime::Handle::current().block_on(async { connection.command("INFO").arg("memory").await })?;
        info.lines()
            .find_map(|line| line.trim().strip_prefix("used_memory:"))
            .and_then(|value| value.parse().ok())
            .ok_or_else(|| spatie_health::Error::Invalid("Redis INFO lacks used_memory".into()))
    }
}

/// Fails when an enabled disk was last recorded `offline` by `DiskHealthCheckJob`.
/// Only disk names are reported, never the `config` JSON.
pub struct StorageDisksCheck;

impl Check for StorageDisksCheck {
    fn default_name(&self) -> &'static str {
        "StorageDisks"
    }

    fn run(&self, _: &Context<'_>) -> spatie_health::Result<CheckResult> {
        let disks = tokio::runtime::Handle::current().block_on(
            StorageDisk::query()
                .filter(StorageDisk::is_enabled.eq(true))
                .filter(StorageDisk::health_status.eq("offline"))
                .get(),
        )?;
        let names: Vec<&str> = disks.iter().map(|disk| disk.name.as_str()).collect();
        let result = CheckResult::make().meta(json!({ "offline_disks": names }));
        Ok(if names.is_empty() {
            result
        } else {
            result
                .short_summary(format!("{} offline", names.len()))
                .failed(format!("Storage disks offline: {}", names.join(", ")))
        })
    }
}

pub async fn latest_snapshot() -> laravel::Result<Option<Snapshot>> {
    if !super::provider_registered() {
        crate::modules::warn_missing_provider("health");
        return Ok(None);
    }
    blocking(|| build_health()?.latest()).await
}

/// Notify only when a check failed or crashed and no throttle window is active.
/// Times are seconds since the Unix epoch; a throttle of 0 minutes means no window.
pub fn should_notify(any_failed: bool, last_sent_at: Option<u64>, now: u64, throttle_minutes: u64) -> bool {
    if !any_failed {
        return false;
    }
    let throttled = throttle_minutes > 0
        && last_sent_at.is_some_and(|sent| now < sent.saturating_add(throttle_minutes.saturating_mul(60)));
    !throttled
}
