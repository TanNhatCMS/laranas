//! Unit tests for the `health` module (Req 5.12, 5.14, 5.16, 5.17).
//!
//! `src/app.rs` does not mount the health routes or register the provider yet
//! (tasks 11.1, 11.2), so each test app wires them itself: provider, then
//! `health::configure`, then `health::routes::public`.
//!
//! HTTP and notification tests use a factory with one controllable probe, so the
//! outcome does not depend on the host's disk space or queue heartbeat. The probe
//! reads its outcome from the application cache (one cache per application), which
//! keeps parallel tests apart. The disk check tests use the real factory
//! (`health::provider()`).
//!
//! Notification counts come from `notification::fake()`. The library's mail
//! notification type is private, so the fake is counted through its `Debug` output.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use app::models::StorageDisk;
use app::modules::health::should_notify;
use laravel::notification::{self, NotificationFake};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use spatie_health::integration::{Cache, Clock, HealthFactory, blocking};
use spatie_health::{Check, CheckResult, Context, Health, RunOptions, Snapshot, Status};

const TOKEN: &str = "test-health-secret-token";
const BASE: u64 = 1_800_000_000;
const THROTTLE_MINUTES: u64 = 60;
const MINUTE: u64 = 60;
const MODE_KEY: &str = "health-test:probe-mode";

const OK: u64 = 0;
const WARNING: u64 = 1;
const FAILED: u64 = 2;
const CRASHED: u64 = 3;

/// One probe whose outcome the test stores in the application cache.
struct Probe;

impl Check for Probe {
    fn default_name(&self) -> &'static str {
        "Probe"
    }

    fn run(&self, context: &Context<'_>) -> spatie_health::Result<CheckResult> {
        let mode = context
            .cache
            .get(MODE_KEY)?
            .and_then(|value| value.as_u64())
            .unwrap_or(OK);
        Ok(match mode {
            WARNING => CheckResult::make().warning("probe warning"),
            FAILED => CheckResult::make().failed("probe failed"),
            CRASHED => return Err(spatie_health::Error::Invalid("probe crashed".into())),
            _ => CheckResult::make(),
        })
    }
}

fn probe_factory() -> HealthFactory {
    HealthFactory(Arc::new(|| {
        let mut health = Health::configured()?;
        health.checks([Probe.registered()])?;
        Ok(health)
    }))
}

async fn set_mode(mode: u64) -> laravel::Result<()> {
    laravel::cache::put(MODE_KEY, mode, 3650.days()).await
}

/// Probe clock the test moves by hand.
#[derive(Clone)]
struct TestClock(Arc<AtomicU64>);

impl TestClock {
    fn at(seconds: u64) -> Self {
        Self(Arc::new(AtomicU64::new(seconds)))
    }
}

impl Clock for TestClock {
    fn now(&self) -> Duration {
        Duration::from_secs(self.0.load(Ordering::SeqCst))
    }
}

/// App with the health routes and either the real provider (`None`) or one probe factory.
fn health_app(envs: &[(&str, &str)], factory: Option<HealthFactory>) -> Application {
    let envs: Vec<(String, String)> = envs.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
    app::testing::configure()
        .with_envs(envs)
        .with_providers(move |providers| {
            if let Some(factory) = factory.clone() {
                providers.add(spatie_health::integration::service_provider(factory).without_migrations());
            }
        })
        .create()
}

fn real_app() -> Application {
    health_app(&[], None)
}

fn probe_app() -> Application {
    health_app(&[], Some(probe_factory()))
}

fn blank_token_app() -> Application {
    health_app(&[("HEALTH_SECRET_TOKEN", "")], Some(probe_factory()))
}

fn notifying_app() -> Application {
    health_app(
        &[
            ("HEALTH_TO_ADDRESS", "ops@example.test"),
            ("HEALTH_NOTIFICATION_THROTTLE_MINUTES", "60"),
        ],
        Some(probe_factory()),
    )
}

fn unthrottled_app() -> Application {
    health_app(
        &[
            ("HEALTH_TO_ADDRESS", "ops@example.test"),
            ("HEALTH_NOTIFICATION_THROTTLE_MINUTES", "0"),
        ],
        Some(probe_factory()),
    )
}

/// Runs the registered checks once, with the probe clock set by the caller.
async fn run_health(app: &Application, clock: &TestClock) -> laravel::Result<Option<Snapshot>> {
    let factory: HealthFactory = (*app.resolve::<HealthFactory>().await).clone();
    let clock = clock.clone();
    blocking(move || {
        let cache = Cache::new(laravel::cache::manager().default_store()?)?;
        let config = laravel::config();
        let context = Context {
            config: &config,
            cache: &cache,
            clock: &clock,
        };
        (factory.0)()?.run(&context, RunOptions::default())
    })
    .await
}

async fn store_snapshot_with(app: &Application, mode: u64) -> laravel::Result<()> {
    set_mode(mode).await?;
    run_health(app, &TestClock::at(BASE))
        .await?
        .expect("checks are not paused");
    Ok(())
}

// ---------- GET /health and GET /health/json ----------

#[laravel::test(app = real_app)]
async fn health_is_503_before_the_first_run(app: Application) -> laravel::Result<()> {
    let response = app.get("/health").await;

    response.assert_status(503);
    assert_eq!(response.text(), r#"{"healthy":false}"#);
    Ok(())
}

#[laravel::test(app = probe_app)]
async fn health_is_200_with_a_healthy_snapshot(app: Application) -> laravel::Result<()> {
    store_snapshot_with(&app, OK).await?;

    let response = app.get("/health").await;

    response.assert_ok();
    assert_eq!(response.text(), r#"{"healthy":true}"#);
    Ok(())
}

#[laravel::test(app = probe_app)]
async fn health_is_503_when_a_check_failed_and_leaks_no_detail(app: Application) -> laravel::Result<()> {
    store_snapshot_with(&app, FAILED).await?;

    let response = app.get("/health").await;

    response.assert_status(503);
    assert_eq!(response.text(), r#"{"healthy":false}"#);
    Ok(())
}

#[laravel::test(app = probe_app)]
async fn health_ignores_fresh_and_needs_no_token(app: Application) -> laravel::Result<()> {
    store_snapshot_with(&app, OK).await?;
    set_mode(FAILED).await?;

    // `?fresh` would re-run the probe (now failing) if it were honoured.
    app.get("/health?fresh").await.assert_ok();
    app.get("/health").await.assert_ok();
    Ok(())
}

#[laravel::test(app = probe_app)]
async fn health_json_rejects_a_missing_or_wrong_token_without_detail(app: Application) -> laravel::Result<()> {
    store_snapshot_with(&app, FAILED).await?;

    for response in [
        app.get("/health/json").await,
        app.get("/health/json").header("X-Secret-Token", "wrong").await,
        app.get("/health/json").header("X-Secret-Token", "").await,
        app.get("/health/json?fresh").header("X-Secret-Token", "wrong").await,
    ] {
        response.assert_forbidden();
        assert_eq!(response.text(), r#"{"error":"Forbidden"}"#);
    }
    Ok(())
}

#[laravel::test(app = probe_app)]
async fn health_json_with_the_token_returns_the_snapshot(app: Application) -> laravel::Result<()> {
    store_snapshot_with(&app, FAILED).await?;

    let response = app.get("/health/json").header("X-Secret-Token", TOKEN).await;

    response.assert_ok();
    let body: serde_json::Value = serde_json::from_str(&response.text())?;
    assert_eq!(body["checkResults"][0]["name"], "Probe");
    assert_eq!(body["checkResults"][0]["status"], "failed");
    Ok(())
}

#[laravel::test(app = blank_token_app)]
async fn health_json_is_forbidden_for_everyone_when_the_token_is_blank(app: Application) -> laravel::Result<()> {
    app.get("/health/json").await.assert_forbidden();
    app.get("/health/json")
        .header("X-Secret-Token", "")
        .await
        .assert_forbidden();
    app.get("/health/json")
        .header("X-Secret-Token", " ")
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test(app = probe_app)]
async fn up_route_is_unchanged(app: Application) -> laravel::Result<()> {
    app.get("/up").await.assert_ok();
    Ok(())
}

// ---------- custom disk check ----------

async fn storage_disks_result(app: &Application) -> laravel::Result<CheckResult> {
    let snapshot = run_health(app, &TestClock::at(BASE))
        .await?
        .expect("checks are not paused");
    Ok(snapshot
        .check_results
        .into_iter()
        .find(|result| result.name == "StorageDisks")
        .expect("StorageDisks is registered"))
}

#[laravel::test(app = real_app)]
async fn disk_check_fails_for_an_enabled_offline_disk_and_names_it(app: Application) -> laravel::Result<()> {
    let offline = StorageDisk::factory().offline().create().await?;
    let online = StorageDisk::factory().create().await?;
    let disabled_offline = StorageDisk::factory().offline().disabled().create().await?;

    let result = storage_disks_result(&app).await?;

    assert_eq!(result.status, Status::Failed);
    assert!(result.notification_message.contains(&offline.name));
    assert!(!result.notification_message.contains(&online.name));
    assert!(!result.notification_message.contains(&disabled_offline.name));
    Ok(())
}

#[laravel::test(app = real_app)]
async fn disk_check_passes_when_no_enabled_disk_is_offline(app: Application) -> laravel::Result<()> {
    StorageDisk::factory().create().await?;
    StorageDisk::factory().offline().disabled().create().await?;

    let result = storage_disks_result(&app).await?;

    assert_eq!(result.status, Status::Ok);
    Ok(())
}

// ---------- notification throttling with a test clock ----------

/// A mail-notifying app, a test clock and the library's outcome, compared with
/// `should_notify` on every run.
struct Scenario {
    app: Application,
    clock: TestClock,
    notifications: NotificationFake,
    throttle_minutes: u64,
    last_sent_at: Option<u64>,
}

impl Scenario {
    fn new(app: Application, throttle_minutes: u64) -> Self {
        Self {
            app,
            clock: TestClock::at(BASE),
            notifications: notification::fake(),
            throttle_minutes,
            last_sent_at: None,
        }
    }

    fn sent(&self) -> usize {
        format!("{:?}", self.notifications).matches("mail to [").count()
    }

    /// Runs the checks `offset` seconds after `BASE` with the probe in `mode`, asserts the
    /// library notified exactly when `should_notify` says so, and returns whether it did.
    async fn run_at(&mut self, offset: u64, mode: u64) -> laravel::Result<bool> {
        let now = BASE + offset;
        self.clock.0.store(now, Ordering::SeqCst);
        // The cache expires throttle keys on the application's clock, so move it too.
        self.app
            .travel_to(laravel::time::Timestamp::from_second(now as i64).expect("timestamp"));
        set_mode(mode).await?;
        let any_failed = matches!(mode, FAILED | CRASHED);
        let expected = should_notify(any_failed, self.last_sent_at, now, self.throttle_minutes);

        let before = self.sent();
        run_health(&self.app, &self.clock)
            .await?
            .expect("checks are not paused");
        let sent = self.sent() - before;

        assert!(sent <= 1, "at +{offset}s sent {sent} notifications");
        assert_eq!(
            sent == 1,
            expected,
            "at +{offset}s (mode {mode}, last sent {:?}): library sent {sent}, should_notify says {expected}",
            self.last_sent_at.map(|sent| sent - BASE),
        );
        if sent == 1 {
            self.last_sent_at = Some(now);
        }
        Ok(sent == 1)
    }
}

#[laravel::test(app = notifying_app)]
async fn a_failing_check_sends_one_notification(app: Application) -> laravel::Result<()> {
    let mut scenario = Scenario::new(app, THROTTLE_MINUTES);

    assert!(scenario.run_at(0, FAILED).await?);

    assert_eq!(scenario.sent(), 1);
    Ok(())
}

#[laravel::test(app = notifying_app)]
async fn a_second_failing_run_inside_the_window_sends_none(app: Application) -> laravel::Result<()> {
    let mut scenario = Scenario::new(app, THROTTLE_MINUTES);

    assert!(scenario.run_at(0, FAILED).await?);
    assert!(!scenario.run_at(10 * MINUTE, FAILED).await?);
    assert!(!scenario.run_at(THROTTLE_MINUTES * MINUTE - 1, FAILED).await?);

    assert_eq!(scenario.sent(), 1);
    Ok(())
}

#[laravel::test(app = notifying_app)]
async fn a_failing_run_after_the_window_sends_again(app: Application) -> laravel::Result<()> {
    let mut scenario = Scenario::new(app, THROTTLE_MINUTES);

    assert!(scenario.run_at(0, FAILED).await?);
    assert!(!scenario.run_at(10 * MINUTE, FAILED).await?);
    assert!(scenario.run_at(THROTTLE_MINUTES * MINUTE + MINUTE, FAILED).await?);

    assert_eq!(scenario.sent(), 2);
    Ok(())
}

#[laravel::test(app = notifying_app)]
async fn the_window_ends_exactly_at_the_throttle_boundary(app: Application) -> laravel::Result<()> {
    let mut scenario = Scenario::new(app, THROTTLE_MINUTES);

    assert!(scenario.run_at(0, FAILED).await?);
    assert!(scenario.run_at(THROTTLE_MINUTES * MINUTE, FAILED).await?);

    assert_eq!(scenario.sent(), 2);
    Ok(())
}

#[laravel::test(app = notifying_app)]
async fn a_passing_run_never_notifies_and_does_not_start_a_window(app: Application) -> laravel::Result<()> {
    let mut scenario = Scenario::new(app, THROTTLE_MINUTES);

    assert!(!scenario.run_at(0, OK).await?);
    assert!(scenario.run_at(MINUTE, FAILED).await?);
    assert!(!scenario.run_at(2 * MINUTE, OK).await?);
    assert!(!scenario.run_at(3 * MINUTE, FAILED).await?);

    assert_eq!(scenario.sent(), 1);
    Ok(())
}

#[laravel::test(app = unthrottled_app)]
async fn a_zero_throttle_notifies_on_every_failing_run(app: Application) -> laravel::Result<()> {
    let mut scenario = Scenario::new(app, 0);

    assert!(scenario.run_at(0, FAILED).await?);
    assert!(scenario.run_at(1, FAILED).await?);
    assert!(!scenario.run_at(2, OK).await?);

    assert_eq!(scenario.sent(), 2);
    Ok(())
}

/// Requirement 5.14: only a failure notifies. The library notifies for any result
/// that carries a message unless `HEALTH_NOTIFICATIONS_ONLY_ON_FAILURE` is set.
#[laravel::test(app = notifying_app)]
async fn a_warning_only_run_never_notifies(app: Application) -> laravel::Result<()> {
    let mut scenario = Scenario::new(app, THROTTLE_MINUTES);

    assert!(!scenario.run_at(0, WARNING).await?);

    assert_eq!(scenario.sent(), 0);
    Ok(())
}

/// `should_notify` counts a crashed check as a failure.
#[laravel::test(app = notifying_app)]
async fn a_crashed_check_notifies_like_a_failed_one(app: Application) -> laravel::Result<()> {
    let mut scenario = Scenario::new(app, THROTTLE_MINUTES);

    assert!(scenario.run_at(0, CRASHED).await?);

    assert_eq!(scenario.sent(), 1);
    Ok(())
}
