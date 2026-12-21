use laravel::{Application, config::Config, testing::MakesConsoleRequests};
use serde_json::{Value, json};
use spatie_health::{checks::*, integration::*, notifications::*, stores::*, web::*, *};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

struct TestClock(AtomicU64, Application);
impl TestClock {
    fn set(&self, seconds: u64) {
        self.0.store(seconds, Ordering::SeqCst);
        self.1
            .travel_to(laravel::time::Timestamp::from_second(seconds as i64).unwrap());
    }
}
impl Clock for TestClock {
    fn now(&self) -> Duration {
        Duration::from_secs(self.0.load(Ordering::SeqCst))
    }
}

struct Fixture {
    config: Config,
    cache: Arc<Cache>,
    clock: Arc<TestClock>,
    app: Application,
    runtime: tokio::runtime::Runtime,
    _directory: tempfile::TempDir,
}
impl Fixture {
    fn new() -> Self {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let directory = tempfile::tempdir().unwrap();
        let app = Application::configure()
            .for_testing(directory.path())
            .create();
        let clock = Arc::new(TestClock(AtomicU64::new(1_700_000_000), app.clone()));
        clock.set(1_700_000_000);
        let cache = runtime.block_on(app.scope(async || {
            Cache::new(laravel::cache::manager().default_store().unwrap()).unwrap()
        }));
        Self {
            config: {
                let mut config = app.config().clone();
                config.app.debug = false;
                config
            },
            cache: Arc::new(cache),
            clock,
            app,
            runtime,
            _directory: directory,
        }
    }
    fn ctx(&self) -> Context<'_> {
        Context {
            config: &self.config,
            cache: self.cache.as_ref(),
            clock: self.clock.as_ref(),
        }
    }
}

fn snapshot(status: Status, time: u64) -> Snapshot {
    let mut result = CheckResult::make().short_summary("Storage available");
    result.name = "Storage".into();
    result.label = "Storage".into();
    result.status = status;
    result.notification_message = if status == Status::Ok {
        ""
    } else {
        "Storage needs attention"
    }
    .into();
    Snapshot {
        finished_at: time,
        check_results: vec![result],
    }
}

struct Sequence(Mutex<VecDeque<CheckResult>>);
impl Check for Sequence {
    fn default_name(&self) -> &'static str {
        "Sequence"
    }
    fn run(&self, _: &Context<'_>) -> Result<CheckResult> {
        Ok(self
            .0
            .lock()
            .unwrap()
            .pop_front()
            .expect("sequence exhausted"))
    }
}

#[test]
fn registration_rejects_empty_and_duplicate_names_without_adding_checks() -> Result<()> {
    let mut health = Health::new();
    health.checks([CacheCheck::new().registered()])?;

    assert!(matches!(
        health.checks([
            DebugModeCheck::new().registered(),
            CacheCheck::new().registered(),
        ]),
        Err(Error::DuplicateCheckName(name)) if name == "Cache"
    ));
    assert!(matches!(
        health.checks([
            DebugModeCheck::new().registered(),
            DebugModeCheck::new().registered(),
        ]),
        Err(Error::DuplicateCheckName(name)) if name == "DebugMode"
    ));
    assert!(matches!(
        health.checks([DebugModeCheck::new().registered().name(" \t")]),
        Err(Error::EmptyCheckName)
    ));
    assert_eq!(health.registered_checks().len(), 1);
    Ok(())
}

#[test]
fn invalid_schedules_return_typed_errors() {
    assert!(matches!(
        CacheCheck::new().registered().cron("* * * *", "UTC"),
        Err(Error::CronFieldCount)
    ));
    assert!(matches!(
        CacheCheck::new().registered().cron("60 * * * *", "UTC"),
        Err(Error::Cron(_))
    ));
    assert!(matches!(
        CacheCheck::new()
            .registered()
            .cron("* * * * *", "not/a/timezone"),
        Err(Error::Date(_))
    ));
}

#[test]
fn disk_space_thresholds_can_be_configured_fluently() -> Result<()> {
    let fixture = Fixture::new();
    for (warning, failure, expected) in [(0, 100, Status::Warning), (100, 0, Status::Failed)] {
        let result = UsedDiskSpaceCheck::new()
            .filesystem_name(fixture._directory.path())
            .warn_when_used_space_is_above_percentage(warning)
            .fail_when_used_space_is_above_percentage(failure)
            .run(&fixture.ctx())?;
        assert_eq!(result.status, expected);
    }
    Ok(())
}

#[test]
fn runs_keep_registration_order_and_isolate_probe_errors() -> Result<()> {
    let f = Fixture::new();
    let mut health = Health::new();
    health.checks([
        DebugModeCheck::new().registered(),
        EnvironmentCheck::new()
            .expect_environment("staging")
            .registered(),
        CallbackCheck::new("Broken", |_: &Context<'_>| {
            Err(Error::Invalid("private failure".into()))
        })
        .registered(),
        CacheCheck::new().registered().unless(|_| true),
        OptimizedAppCheck::new().registered(),
    ])?;
    assert_eq!(health.registered_checks().len(), 5);
    let report = health.run(&f.ctx(), RunOptions::default())?.unwrap();
    assert_eq!(
        report
            .check_results
            .iter()
            .map(|r| r.status)
            .collect::<Vec<_>>(),
        [
            Status::Ok,
            Status::Failed,
            Status::Crashed,
            Status::Skipped,
            Status::Crashed
        ]
    );
    assert_eq!(report.check_results[2].name, "Broken");
    assert!(!serde_json::to_string(&report)?.contains("private failure"));
    assert!(report.command_failed());
    assert!(!report.all_checks_ok(false));
    assert_eq!(
        CacheCheck::new().registered().name("PrimaryCache").label,
        "Primary Cache"
    );
    assert_eq!(
        CacheCheck::new()
            .registered()
            .label("Explicit")
            .name("Primary")
            .label,
        "Explicit"
    );
    Ok(())
}

#[test]
fn grace_recovery_pause_and_no_store_boundaries() -> Result<()> {
    let f = Fixture::new();
    let mut health = Health::new();
    health.stores.push(Box::<InMemoryStore>::default());
    health.checks([Sequence(Mutex::new(VecDeque::from([
        CheckResult::make().failed("bad"),
        CheckResult::make().failed("bad"),
        CheckResult::make().failed("bad"),
        CheckResult::make(),
        CheckResult::make().failed("bad"),
    ])))
    .registered()
    .fail_after(Duration::from_secs(120))])?;
    let start = f.ctx().now();
    for (elapsed, status) in [
        (0, Status::Warning),
        (119, Status::Warning),
        (120, Status::Failed),
        (121, Status::Ok),
        (122, Status::Warning),
    ] {
        f.clock.set(start + elapsed);
        let report = health.run(&f.ctx(), RunOptions::default())?.unwrap();
        assert_eq!(report.check_results[0].status, status);
    }
    let latest = health.latest()?;
    Health::pause(&f.ctx(), Duration::from_secs(30))?;
    assert!(health.run(&f.ctx(), RunOptions::default())?.is_none());
    f.clock.set(start + 151);
    assert!(health.run(&f.ctx(), RunOptions::default())?.is_none());
    f.clock.set(start + 152);
    health.clear_checks();
    health.run(
        &f.ctx(),
        RunOptions {
            do_not_store_results: true,
            ..RunOptions::default()
        },
    )?;
    assert_eq!(health.latest()?, latest);
    Health::resume(&f.ctx())?;
    assert!(health.run(&f.ctx(), RunOptions::default())?.is_some());
    Ok(())
}

#[test]
fn cron_uses_php_weekdays_day_or_rules_timezone_and_minute_precision() -> Result<()> {
    let f = Fixture::new();
    let mut health = Health::new();
    health.checks([
        CacheCheck::new()
            .registered()
            .name("friday")
            .cron("0 9 * * 5", "Europe/Brussels")?,
        CacheCheck::new()
            .registered()
            .name("sunday")
            .cron("0 9 * * 0", "Europe/Brussels")?,
        CacheCheck::new()
            .registered()
            .name("day_or_friday")
            .cron("0 9 13 * 5", "Europe/Brussels")?,
    ])?;
    // Friday 20 November 2026, 09:00:43 in Brussels, not the 13th.
    f.clock.set(
        "2026-11-20T08:00:43Z"
            .parse::<jiff::Timestamp>()
            .unwrap()
            .as_second() as u64,
    );
    let result = health.run(&f.ctx(), RunOptions::default())?.unwrap();
    assert_eq!(
        result
            .check_results
            .iter()
            .map(|r| r.status)
            .collect::<Vec<_>>(),
        [Status::Ok, Status::Skipped, Status::Ok]
    );
    assert!(
        CacheCheck::new()
            .registered()
            .cron("not cron", "UTC")
            .is_err()
    );
    Ok(())
}

#[test]
fn memory_file_cache_and_disk_stores_roundtrip() -> Result<()> {
    let f = Fixture::new();
    let directory = tempfile::tempdir()?;
    let mut stores: Vec<Box<dyn ResultStore>> = vec![
        Box::<InMemoryStore>::default(),
        Box::new(JsonFileStore(directory.path().join("nested/results.json"))),
        Box::new(CacheStore {
            cache: f.cache.clone(),
            key: "results".into(),
            ttl: Duration::from_secs(100),
        }),
        Box::new(DiskStore {
            disk: f.runtime.block_on(
                f.app
                    .scope(async || laravel::storage::default_disk().unwrap()),
            ),
            path: "health.json".into(),
            runtime: f.runtime.handle().clone(),
        }),
    ];
    f.runtime.block_on(f.app.scope(async || {
        tokio::task::block_in_place(|| -> Result<()> {
            for store in &mut stores {
                assert_eq!(store.latest()?, None);
                store.save(&snapshot(Status::Warning, 100))?;
                store.save(&snapshot(Status::Ok, 110))?;
                assert_eq!(store.latest()?, Some(snapshot(Status::Ok, 110)));
            }
            Ok(())
        })
    }))?;
    Ok(())
}

#[test]
fn laravel_cache_expires_at_deadline_and_atomic_add_has_one_winner() -> Result<()> {
    let f = Fixture::new();
    let cache = f.cache.clone();
    let now = f.ctx().now();
    cache.put("key", json!("old"), Duration::from_secs(10))?;
    #[expect(
        clippy::needless_collect,
        reason = "spawn all contenders before joining any thread"
    )]
    let handles: Vec<_> = (0..8)
        .map(|_| {
            let c = cache.clone();
            std::thread::spawn(move || c.add("claim", json!(1), Duration::from_secs(10)).unwrap())
        })
        .collect();
    assert_eq!(
        handles
            .into_iter()
            .map(|h| u8::from(h.join().unwrap()))
            .sum::<u8>(),
        1
    );
    f.clock.set(now + 9);
    assert_eq!(cache.get("key")?, Some(json!("old")));
    f.clock.set(now + 10);
    assert_eq!(cache.get("key")?, None);
    assert!(cache.add("claim", json!(2), Duration::from_secs(10))?);
    Ok(())
}

struct RecordingChannel {
    name: &'static str,
    sent: Arc<Mutex<Vec<Snapshot>>>,
    fail: bool,
}
impl NotificationChannel for RecordingChannel {
    fn name(&self) -> &str {
        self.name
    }
    fn send(&self, _: &str, results: &Snapshot) -> Result<()> {
        if self.fail {
            return Err(Error::Delivery("unavailable".into()));
        }
        self.sent.lock().unwrap().push(results.clone());
        Ok(())
    }
}

#[test]
fn notifications_filter_by_message_and_throttle_per_channel_with_retry_after_failure() -> Result<()>
{
    let f = Fixture::new();
    let sent = Arc::new(Mutex::new(vec![]));
    let mut notifications = Notifications {
        throttle: Duration::from_secs(60),
        ..Notifications::default()
    };
    for name in ["mail", "slack"] {
        notifications.channels.push(Box::new(RecordingChannel {
            name,
            sent: sent.clone(),
            fail: false,
        }));
    }
    let warning = snapshot(Status::Warning, f.ctx().now());
    notifications.only_on_failure = true;
    notifications.send(&f.ctx(), &warning)?;
    assert!(sent.lock().unwrap().is_empty());
    notifications.only_on_failure = false;
    notifications.send(&f.ctx(), &warning)?;
    notifications.send(&f.ctx(), &warning)?;
    assert_eq!(sent.lock().unwrap().len(), 2);
    f.clock.set(warning.finished_at + 60);
    notifications.send(&f.ctx(), &warning)?;
    assert_eq!(sent.lock().unwrap().len(), 4);
    notifications.channels = vec![Box::new(RecordingChannel {
        name: "broken",
        sent: sent.clone(),
        fail: true,
    })];
    assert!(notifications.send(&f.ctx(), &warning).is_err());
    notifications.channels = vec![Box::new(RecordingChannel {
        name: "broken",
        sent: sent.clone(),
        fail: false,
    })];
    notifications.send(&f.ctx(), &warning)?;
    assert_eq!(sent.lock().unwrap().len(), 5);
    notifications.channels = vec![Box::new(RecordingChannel {
        name: "outage",
        sent,
        fail: true,
    })];
    let mut health = Health::new();
    health.notifications = notifications;
    health.stores.push(Box::<InMemoryStore>::default());
    health.checks([CallbackCheck::new("Failure", |_: &Context<'_>| {
        Ok(CheckResult::make().failed("Down"))
    })
    .registered()])?;
    assert!(health.run(&f.ctx(), RunOptions::default()).is_err());
    assert_eq!(
        health.latest()?.unwrap().check_results[0].status,
        Status::Failed
    );
    Ok(())
}

#[test]
fn endpoints_authorize_before_running_and_simple_does_not_leak_details() -> Result<()> {
    let f = Fixture::new();
    let mut health = Health::new();
    health.checks([EnvironmentCheck::new()
        .expect_environment("staging")
        .registered()])?;
    health.stores.push(Box::<InMemoryStore>::default());
    let options = EndpointOptions {
        oh_dear_secret: Some("example-secret".into()),
        failure_status: 503,
        ..EndpointOptions::default()
    };
    let mut request = Request {
        fresh: true,
        ..Request::default()
    };
    assert_eq!(
        handle(Endpoint::OhDear, &request, &options, &mut health, &f.ctx())?.status,
        403
    );
    assert_eq!(health.latest()?, None);
    for secret in ["", "required-token"] {
        let protected = EndpointOptions {
            secret_token: Some(secret.into()),
            ..EndpointOptions::default()
        };
        assert_eq!(
            handle(Endpoint::Json, &request, &protected, &mut health, &f.ctx())?.status,
            403
        );
        assert_eq!(health.latest()?, None);
    }
    request.headers.insert(
        "OH-DEAR-HEALTH-CHECK-SECRET".into(),
        "example-secret".into(),
    );
    let response = handle(Endpoint::OhDear, &request, &options, &mut health, &f.ctx())?;
    assert_eq!(response.status, 503);
    let wire: Value = serde_json::from_str(&response.body)?;
    assert_eq!(wire["checkResults"][0]["status"], "failed");
    assert!(wire["finishedAt"].is_u64());
    let response = handle(
        Endpoint::Simple,
        &Request::default(),
        &options,
        &mut health,
        &f.ctx(),
    )?;
    assert_eq!(response.status, 503);
    assert_eq!(response.body, r#"{"healthy":false}"#);
    assert_eq!(
        response.headers["Cache-Control"],
        "no-store, no-cache, must-revalidate"
    );
    let mut skipped = snapshot(Status::Skipped, 100);
    assert!(!skipped.all_checks_ok(true));
    assert!(skipped.all_checks_ok(false));
    skipped.check_results[0].label = "<script>alert(1)</script>".into();
    let html = dashboard(Some(&skipped), &options);
    assert!(!html.contains("<script>"));
    assert!(html.contains("&lt;script&gt;"));
    Ok(())
}

#[test]
fn fresh_list_uses_unstored_results_and_keeps_the_previous_snapshot() -> Result<()> {
    let f = Fixture::new();
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("results.json");
    JsonFileStore(path.clone()).save(&snapshot(Status::Ok, 100))?;
    let stored_path = path.clone();
    let provider = service_provider(HealthFactory(Arc::new(move || {
        let mut health = Health::new();
        health.checks([EnvironmentCheck::new()
            .expect_environment("staging")
            .registered()])?;
        health
            .stores
            .push(Box::new(JsonFileStore(stored_path.clone())));
        Ok(health)
    })));
    let app = Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(move |p| {
            p.add(provider);
        })
        .create();
    f.runtime.block_on(async {
        app.command("health:list --fresh --do-not-store-results --no-notification --fail-command-on-failing-check").await
            .assert_exit_code(1).assert_output_contains("Environment\tfailed");
    });
    assert_eq!(
        JsonFileStore(path).latest()?,
        Some(snapshot(Status::Ok, 100))
    );
    Ok(())
}

#[test]
fn provider_commands_schedule_and_worker_use_real_framework() -> Result<()> {
    let f = Fixture::new();
    let dir = tempfile::tempdir()?;
    let result_path = dir.path().join("results.json");
    let provider = service_provider(HealthFactory(Arc::new(move || {
        let mut h = Health::new();
        h.checks([
            ScheduleCheck::new().registered(),
            QueueCheck::new().registered(),
        ])?;
        h.stores.push(Box::new(JsonFileStore(result_path.clone())));
        Ok(h)
    })));
    let url = format!(
        "sqlite://{}?mode=rwc",
        dir.path().join("app.sqlite").display()
    );
    let app = Application::configure()
        .for_testing(dir.path())
        .with_config(move |config, _| {
            config.database.default = "sqlite".into();
            config.database.connections.insert(
                "sqlite".into(),
                laravel::config::database::ConnectionConfig::new(url),
            );
            config.queue.default = "database".into();
            config.cache.default = "database".into();
        })
        .with_providers(move |p| {
            p.add(provider);
        })
        .with_schedule(|s, _| register_schedule(s))
        .create();
    f.runtime.block_on(async {
        app.scope(async || {
            laravel::db::default_connection().unwrap().query("CREATE TABLE jobs (id INTEGER PRIMARY KEY AUTOINCREMENT, queue VARCHAR(255) NOT NULL, payload TEXT NOT NULL, attempts INTEGER NOT NULL DEFAULT 0, reserved_at TIMESTAMP(6), available_at TIMESTAMP(6) NOT NULL, created_at TIMESTAMP(6) NOT NULL)").statement().await.unwrap();
            laravel::db::default_connection().unwrap().query("CREATE TABLE cache (key VARCHAR(255) PRIMARY KEY, value TEXT NOT NULL, expiration TIMESTAMP(6) NOT NULL)").statement().await.unwrap();
        }).await;
        app.command("health:check --fail-command-on-failing-check --json").await.assert_exit_code(1);
        app.command("health:queue-check").await.assert_successful();
        app.scope(async || {
            assert_eq!(laravel::cache::get::<u64>(&format!("{QUEUE_HEARTBEAT}.default")).await.unwrap(), None);
            let pending = laravel::db::default_connection().unwrap().query("SELECT COUNT(*) AS count FROM jobs").select_one().await.unwrap().unwrap();
            assert_eq!(pending.try_get::<i64>("count").unwrap(), 1);
        }).await;
        app.command("queue:work --stop-when-empty").await.assert_successful();
        app.command("health:schedule-check-heartbeat").await.assert_successful();
        app.command("health:check --fail-command-on-failing-check").await.assert_successful();
        app.command("health:list").await.assert_output_contains("Schedule\tok");
        app.command("health:pause").await.assert_successful();
        app.command("health:check --json").await.assert_output_contains("null");
        app.command("health:resume").await.assert_successful();
        app.scope(async || {
            laravel::cache::forget(SCHEDULE_HEARTBEAT).await.unwrap();
            laravel::cache::forget(&format!("{QUEUE_HEARTBEAT}.default")).await.unwrap();
        }).await;
        app.command("schedule:run").await.assert_successful();
        app.command("health:list").await
            .assert_output_contains("Schedule\tok")
            .assert_output_contains("Queue\tfailed");
        app.scope(async || {
            let pending = laravel::db::default_connection().unwrap().query("SELECT COUNT(*) AS count FROM jobs").select_one().await.unwrap().unwrap();
            assert_eq!(pending.try_get::<i64>("count").unwrap(), 1);
            assert_eq!(laravel::cache::get::<u64>(&format!("{QUEUE_HEARTBEAT}.default")).await.unwrap(), None);
        }).await;
        app.command("queue:work --stop-when-empty").await.assert_successful();
        app.command("health:check --fail-command-on-failing-check").await.assert_successful();
        app.command("health:check --unknown").await.assert_failed();
    });
    Ok(())
}

struct Diagnostics {
    count: u64,
    db_mb: f64,
    table_mb: f64,
    redis_bytes: u64,
}
impl DatabaseDiagnostics for Diagnostics {
    fn ping(&self, _: &str) -> Result<()> {
        Ok(())
    }
    fn database_size_mb(&self, _: &str) -> Result<f64> {
        Ok(self.db_mb)
    }
    fn table_size_mb(&self, _: &str, _: &str) -> Result<f64> {
        Ok(self.table_mb)
    }
    fn connection_count(&self, _: &str) -> Result<u64> {
        Ok(self.count)
    }
}
impl RedisDiagnostics for Diagnostics {
    fn ping(&self, _: &str) -> Result<bool> {
        Ok(true)
    }
    fn used_memory_bytes(&self, _: &str) -> Result<u64> {
        Ok(self.redis_bytes)
    }
}

#[test]
fn numeric_checks_preserve_strict_and_inclusive_php_thresholds() -> Result<()> {
    let f = Fixture::new();
    for (count, expected) in [
        (49, Status::Ok),
        (50, Status::Ok),
        (51, Status::Warning),
        (61, Status::Failed),
    ] {
        let p = Arc::new(Diagnostics {
            count,
            db_mb: 1000.0,
            table_mb: 20.0,
            redis_bytes: 500 * 1024 * 1024,
        });
        assert_eq!(
            DatabaseConnectionCountCheck::new(p.clone())
                .warn_when_more_connections_than(50)
                .fail_when_more_connections_than(60)
                .run(&f.ctx())?
                .status,
            expected
        );
        assert_eq!(
            DatabaseSizeCheck::new(p.clone()).run(&f.ctx())?.status,
            Status::Failed
        );
        assert_eq!(
            DatabaseTableSizeCheck::new(p.clone())
                .table("items", 20.0)
                .run(&f.ctx())?
                .status,
            Status::Ok
        );
        assert_eq!(
            RedisMemoryUsageCheck::new(p.clone()).run(&f.ctx())?.status,
            Status::Failed
        );
        assert_eq!(RedisCheck::new(p.clone()).run(&f.ctx())?.status, Status::Ok);
        assert_eq!(DatabaseCheck::new(p).run(&f.ctx())?.status, Status::Ok);
    }
    Ok(())
}

struct Files(Vec<BackupFile>);
impl BackupSource for Files {
    fn files(&self) -> Result<Vec<BackupFile>> {
        Ok(self.0.clone())
    }
}

#[test]
fn backup_globs_filter_files_and_parse_filename_dates_in_the_selected_timezone() -> Result<()> {
    let directory = tempfile::tempdir()?;
    std::fs::write(directory.path().join("2026-11-20_09-30-00.zip"), b"backup")?;
    std::fs::write(directory.path().join("ignore.txt"), b"not a backup")?;
    std::fs::create_dir(directory.path().join("directory.zip"))?;
    let mut source = GlobBackups::new(format!("{}/*.zip", directory.path().display()));
    source.modified_format = Some("%Y-%m-%d_%H-%M-%S".into());
    source.timezone = "Europe/Brussels".into();
    let files = source.files()?;
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].size, 6);
    let expected: jiff::Timestamp = "2026-11-20T08:30:00Z".parse().unwrap();
    assert_eq!(files[0].modified_at, expected.as_second() as u64);
    std::fs::write(directory.path().join("invalid.zip"), b"bad date")?;
    assert!(matches!(source.files(), Err(Error::Date(_))));
    source.pattern = format!("{}/*.missing", directory.path().display());
    assert!(source.files()?.is_empty());
    source.pattern = "[".into();
    assert!(matches!(source.files(), Err(Error::GlobPattern(_))));
    Ok(())
}

#[test]
fn backups_preserve_date_boundaries_and_php_any_large_file_rule() -> Result<()> {
    let f = Fixture::new();
    let files = Arc::new(Files(vec![
        BackupFile {
            path: "old".into(),
            size: 0,
            modified_at: 100,
        },
        BackupFile {
            path: "middle".into(),
            size: 2 * 1024 * 1024,
            modified_at: 150,
        },
        BackupFile {
            path: "new".into(),
            size: 0,
            modified_at: 200,
        },
    ]));
    let mut check = BackupsCheck::new(files);
    check.minimum_size_mb = 1;
    assert_eq!(check.run(&f.ctx())?.status, Status::Ok);
    check.only_check_size_on_first_and_last = true;
    assert_eq!(check.run(&f.ctx())?.status, Status::Failed);
    check.minimum_size_mb = 0;
    check.youngest_newer_than = Some(200);
    assert_eq!(
        check.run(&f.ctx())?.notification_message,
        "The youngest backup was too old"
    );
    check.youngest_newer_than = Some(199);
    check.oldest_older_than = Some(100);
    assert_eq!(
        check.run(&f.ctx())?.notification_message,
        "The oldest backup was too young"
    );
    check.oldest_older_than = Some(101);
    assert_eq!(check.run(&f.ctx())?.status, Status::Ok);
    Ok(())
}

#[test]
fn named_fakes_keep_conditions_and_termination_hooks_receive_host_context() -> Result<()> {
    struct RequestCheck(Arc<AtomicU64>);
    impl Check for RequestCheck {
        fn default_name(&self) -> &'static str {
            "Request"
        }
        fn run(&self, _: &Context<'_>) -> Result<CheckResult> {
            Ok(CheckResult::make())
        }
        fn on_terminate(&self, request: &Value, response: &Value) -> Result<()> {
            assert_eq!(request["path"], "/orders");
            self.0
                .store(response["status"].as_u64().unwrap(), Ordering::SeqCst);
            Ok(())
        }
    }
    let f = Fixture::new();
    let terminated = Arc::new(AtomicU64::new(0));
    let mut health = Health::new();
    health.checks([
        CacheCheck::new()
            .registered()
            .name("Primary")
            .label("Primary cache"),
        CacheCheck::new()
            .registered()
            .name("Skipped")
            .unless(|_| true),
        RequestCheck(terminated.clone()).registered(),
    ])?;
    for name in ["Primary", "Skipped"] {
        health.fake(
            name,
            CallbackCheck::new("Fake", |_: &Context<'_>| {
                Ok(CheckResult::make().failed("Offline"))
            }),
        )?;
    }
    let snapshot = health.run(&f.ctx(), RunOptions::default())?.unwrap();
    assert_eq!(snapshot.check_results[0].name, "Primary");
    assert_eq!(snapshot.check_results[0].label, "Primary cache");
    assert_eq!(snapshot.check_results[0].status, Status::Failed);
    assert_eq!(snapshot.check_results[1].status, Status::Skipped);
    assert!(
        matches!(health.fake("missing", CacheCheck::new()), Err(Error::UnknownCheck(name)) if name == "missing")
    );
    health.terminate(&json!({"path":"/orders"}), &json!({"status":201}))?;
    assert_eq!(terminated.load(Ordering::SeqCst), 201);
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn laravel_routes_run_real_database_and_cache_checks_and_persist_results() {
    use std::sync::atomic::AtomicBool;
    let directory = tempfile::tempdir().unwrap();
    let url = format!(
        "sqlite://{}?mode=rwc",
        directory.path().join("health.sqlite").display()
    );
    let expected = Arc::new(AtomicBool::new(false));
    let expected_check = expected.clone();
    let app = Application::configure()
        .for_testing(directory.path())
        .with_config(move |config, _| {
            config.app.debug = true;
            config.database.default = "sqlite".into();
            config.database.connections.insert(
                "sqlite".into(),
                laravel::config::database::ConnectionConfig::new(url),
            );
            config.set(EndpointOptions {
                secret_token: Some("test-secret".into()),
                failure_status: 503,
                ..EndpointOptions::default()
            });
        })
        .with_providers(move |p| {
            p.add(service_provider(HealthFactory(Arc::new(move || {
                let mut health = Health::new();
                health.checks([
                    CacheCheck::new().registered(),
                    DatabaseCheck::new(Arc::new(LaravelDatabase)).registered(),
                    DebugModeCheck::new()
                        .expected_to_be(expected_check.load(Ordering::SeqCst))
                        .registered(),
                ])?;
                health
                    .stores
                    .push(Box::new(ModelStore::<HealthHistory>::new(
                        Duration::from_secs(86400),
                    )?));
                Ok(health)
            }))));
        })
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/health", simple);
                route.get("/health.json", json);
                route.get("/dashboard", page);
            });
        })
        .create();
    app.command("migrate --force").await.assert_successful();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let router = app.clone().into_router();
    let server = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    let client = reqwest::Client::new();
    let denied = client
        .get(format!("{origin}/health.json?fresh"))
        .send()
        .await
        .unwrap();
    assert_eq!(denied.status(), 403);
    app.scope(async || {
        let rows = laravel::db::default_connection()
            .unwrap()
            .query("SELECT COUNT(*) AS count FROM health_history")
            .select_one()
            .await
            .unwrap()
            .unwrap();
        assert_eq!(rows.try_get::<i64>("count").unwrap(), 0);
    })
    .await;
    let failed = client
        .get(format!("{origin}/health.json?fresh"))
        .header("X-Secret-Token", "test-secret")
        .send()
        .await
        .unwrap();
    assert_eq!(failed.status(), 503);
    assert_eq!(
        failed.headers()["cache-control"],
        "no-store, no-cache, must-revalidate"
    );
    let body: Value = failed.json().await.unwrap();
    assert_eq!(body["checkResults"][0]["status"], "ok");
    assert_eq!(body["checkResults"][1]["status"], "ok");
    assert_eq!(body["checkResults"][2]["status"], "failed");
    expected.store(true, Ordering::SeqCst);
    let healthy = client
        .get(format!("{origin}/health?fresh"))
        .header("X-Secret-Token", "test-secret")
        .send()
        .await
        .unwrap();
    assert_eq!(healthy.status(), 200);
    assert_eq!(
        healthy.json::<Value>().await.unwrap(),
        serde_json::json!({"healthy": true})
    );
    let stored = client
        .get(format!("{origin}/health.json"))
        .header("X-Secret-Token", "test-secret")
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(stored["checkResults"][2]["status"], "ok");
    let dashboard = client
        .get(format!("{origin}/dashboard"))
        .header("X-Secret-Token", "test-secret")
        .send()
        .await
        .unwrap();
    assert_eq!(dashboard.status(), 200);
    assert!(
        dashboard
            .text()
            .await
            .unwrap()
            .contains("All checks are healthy")
    );
    app.scope(async || {
        let rows = laravel::db::default_connection()
            .unwrap()
            .query("SELECT COUNT(*) AS count FROM health_history")
            .select_one()
            .await
            .unwrap()
            .unwrap();
        assert_eq!(rows.try_get::<i64>("count").unwrap(), 2);
        assert!(
            tokio::task::block_in_place(|| LaravelDatabase.database_size_mb("default")).unwrap()
                > 0.0
        );
    })
    .await;
    server.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn health_notifications_use_laravel_mail_transport_and_cache_throttle() {
    let app = Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|p| {
            p.add(service_provider(HealthFactory(Arc::new(|| {
                let mut health = Health::new();
                health.checks([CallbackCheck::new("Storage", |_: &Context<'_>| {
                    Ok(CheckResult::make().failed("Disk unavailable"))
                })
                .registered()])?;
                health.notifications.channels.push(Box::new(MailChannel {
                    mailer: Arc::new(LaravelMailer),
                    from: "monitor@example.com".into(),
                    to: vec!["ops@example.com".into()],
                }));
                Ok(health)
            }))));
        })
        .create();
    app.scope(async || {
        let mail = laravel::mail::fake();
        app.command("health:check").await.assert_successful();
        app.command("health:check").await.assert_successful();
        mail.assert_sent_times::<laravel::mail::Message>(1)
            .assert_sent_where::<laravel::mail::Message>(|message| {
                message.has_to("ops@example.com")
                    && message.subject().contains("health check results")
            });
    })
    .await;
}
