//! Scenarios adapted from spatie/laravel-health at b32359ae156dec69f531bc630a244406186f310e:
//! command, events, backup, notifications and result-store suites.
use laravel::{
    Application,
    config::database::{ConnectionConfig, SqliteOptions},
    testing::{MakesConsoleRequests, MakesHttpRequests, RunsJobs},
};
use spatie_health::{
    checks::*,
    config::{HealthConfig, StoreConfig},
    events::*,
    integration::*,
    stores::*,
    *,
};
use std::{sync::Arc, time::Duration};

fn application() -> Application {
    builder().create()
}

#[tokio::test]
async fn package_migrations_are_optional_without_disabling_the_factory() -> laravel::Result<()> {
    for skip in [false, true] {
        let app = Application::configure()
            .for_testing(env!("CARGO_MANIFEST_DIR"))
            .with_env("DB_CONNECTION", "sqlite")
            .with_env("DATABASE_URL", "sqlite::memory:")
            .with_providers(|providers| {
                let provider = service_provider(HealthFactory(Arc::new(|| Ok(Health::new()))));
                providers.add(if skip {
                    provider.without_migrations()
                } else {
                    provider
                });
            })
            .create();
        app.command("migrate --force --no-interaction")
            .await
            .assert_successful();
        app.scope(async || {
            assert_eq!(
                laravel::db::connection("sqlite")?
                    .schema()
                    .has_table("health_history")
                    .await?,
                !skip
            );
            Ok::<_, laravel::Error>(())
        })
        .await?;
        let factory = app.resolve::<HealthFactory>().await;
        assert!((factory.0)().is_ok());
        app.command("list")
            .await
            .assert_successful()
            .assert_output_contains("health:check");
    }
    Ok(())
}

fn builder() -> laravel::foundation::ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_DEBUG", "false"),
            ("HEALTH_NOTIFICATIONS_ENABLED", "false"),
            ("HEALTH_SECRET_TOKEN", "monitor"),
            ("HEALTH_JSON_RESULTS_FAILURE_STATUS", "503"),
        ])
        .with_config(|config, _| {
            let mut database = ConnectionConfig::sqlite(
                SqliteOptions::new()
                    .filename(format!(
                        "{}/health-test",
                        env!("CARGO_MANIFEST_DIR").replace('\\', "/")
                    ))
                    .in_memory(true),
            );
            database.max_connections = 1;
            config.database.default = "sqlite".into();
            config
                .database
                .connections
                .insert("sqlite".into(), database.clone());
            config
                .database
                .connections
                .insert("monitoring".into(), database);
            config
                .cache
                .add_store("monitoring", laravel::config::cache::StoreConfig::Memory);
        })
        .with_providers(|providers| {
            providers.add(service_provider(HealthFactory(Arc::new(|| {
                let mut health = Health::configured()?;
                health.checks([
                    DebugModeCheck::new().registered(),
                    CallbackCheck::new("Broken", |_: &Context<'_>| {
                        Err(Error::Invalid("private diagnostic".into()))
                    })
                    .registered(),
                    CacheCheck::new().registered().unless(|_| true),
                    QueueCheck {
                        queues: vec!["critical".into()],
                        cache_store: Some("monitoring".into()),
                        ..QueueCheck::new()
                    }
                    .registered(),
                    ScheduleCheck {
                        cache_store: Some("monitoring".into()),
                        ..ScheduleCheck::new()
                    }
                    .registered(),
                ])?;
                Ok(health)
            }))));
        })
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/health", web::json);
            });
        })
        .refresh_database()
}

#[laravel::test]
async fn dashboard_views_and_assets_support_application_overrides() {
    let root = tempfile::tempdir().unwrap();
    let configure = || {
        Application::configure()
            .for_testing(root.path())
            .with_providers(|providers| {
                providers.add(service_provider(HealthFactory(Arc::new(|| {
                    let mut health = Health::new();
                    health.checks([CallbackCheck::new("Cache", |_: &Context<'_>| {
                        Ok(CheckResult::make().failed("<script>offline</script>"))
                    })
                    .registered()])?;
                    Ok(health)
                }))));
            })
            .with_config(|config, _| {
                let options = config.section_mut::<web::EndpointOptions>();
                options.application = "<Acme>".into();
                options.theme = web::Theme::Dark;
            })
            .with_routing(|routing, _| {
                routing.web(|route| {
                    route.get("/health", web::page);
                });
            })
    };
    let app = configure().create();
    app.get("/health?fresh")
        .await
        .assert_ok()
        .assert_see("1 check needs attention")
        .assert_see("data-theme=\"dark\"")
        .assert_see("&lt;Acme&gt;")
        .assert_see("&lt;script&gt;offline&lt;/script&gt;")
        .assert_see("<strong>failed</strong>")
        .assert_dont_see_html("<script>");
    app.get("/vendor/health/dashboard.css")
        .await
        .assert_ok()
        .assert_header("content-type", "text/css");
    let views = root.path().join("resources/views/vendor/health");
    let assets = root.path().join("public/vendor/health");
    std::fs::create_dir_all(&views).unwrap();
    std::fs::create_dir_all(&assets).unwrap();
    std::fs::write(
        views.join("dashboard.html"),
        "<h1>{{ application }}</h1><p>{{ heading }}</p>{{ results[0].notificationMessage }}",
    )
    .unwrap();
    std::fs::write(assets.join("dashboard.css"), "body { color: red; }").unwrap();
    let app = configure().create();
    app.get("/health?fresh")
        .await
        .assert_ok()
        .assert_see("<h1>&lt;Acme&gt;</h1>")
        .assert_see("<p>1 check needs attention</p>")
        .assert_see("&lt;script&gt;offline&lt;/script&gt;")
        .assert_dont_see("wordmark");
    app.get("/vendor/health/dashboard.css")
        .await
        .assert_ok()
        .assert_see("body { color: red; }");
}

#[laravel::test(app = application)]
async fn executed_checks_emit_native_events_but_skipped_and_paused_checks_do_not(app: Application) {
    let events = laravel::event::fake();
    app.command("health:check --fail-command-on-failing-check")
        .await
        .assert_exit_code(1);
    events
        .assert_dispatched_times::<CheckStarting>(4)
        .assert_dispatched_times::<CheckEnded>(4)
        .assert_dispatched_where::<CheckEnded>(|event| {
            event.result.name == "Broken" && event.result.status == Status::Crashed
        })
        .assert_dispatched_where::<CheckEnded>(|event| {
            event.result.name == "DebugMode" && event.result.short_summary == "false"
        })
        .assert_not_dispatched_where::<CheckStarting>(|event| event.name == "Cache")
        .assert_dispatched_times::<HealthChecked>(1);
    app.command("health:pause 90").await.assert_successful();
    app.command("health:check").await.assert_successful();
    events.assert_dispatched_times::<CheckStarting>(4);
    app.travel(Duration::from_secs(90));
    app.command("health:check").await.assert_exit_code(0);
    events.assert_dispatched_times::<CheckStarting>(8);
}

#[laravel::test(app = application)]
async fn fresh_http_runs_emit_events_and_keep_failed_details_private(app: Application) {
    let events = laravel::event::fake();
    app.get("/health?fresh").await.assert_forbidden();
    events.assert_nothing_dispatched();
    app.get("/health?fresh")
        .header("X-Secret-Token", "monitor")
        .await
        .assert_status(503)
        .assert_dont_see("private diagnostic");
    events
        .assert_dispatched_times::<CheckStarting>(4)
        .assert_dispatched::<HealthChecked>();
    app.get("/health")
        .header("X-Secret-Token", "monitor")
        .await
        .assert_status(503);
    events.assert_dispatched_times::<CheckStarting>(4);
}

#[laravel::test(app = application)]
async fn heartbeat_jobs_and_scheduler_use_the_selected_cache_store(app: Application) {
    app.travel_to(
        "2034-05-06T07:08:09Z"
            .parse::<laravel::time::Timestamp>()
            .unwrap(),
    );
    let queue = laravel::queue::fake();
    app.command("health:queue-check-heartbeat")
        .await
        .assert_successful();
    queue
        .assert_pushed_times::<HeartbeatJob>(1)
        .assert_pushed_where::<HeartbeatJob>(|job| {
            job.queue() == "critical" && job.cache_store.as_deref() == Some("monitoring")
        });
    let key = format!("{QUEUE_HEARTBEAT}.critical");
    app.job(HeartbeatJob {
        cache_key: key.clone(),
        cache_store: Some("monitoring".into()),
    })
    .await
    .assert_succeeded();
    app.command("health:schedule-check-heartbeat")
        .await
        .assert_successful();
    let monitoring = laravel::cache::manager().store("monitoring").unwrap();
    assert_eq!(
        monitoring.get::<u64>(&key).await.unwrap(),
        Some(2_030_512_089)
    );
    assert_eq!(
        monitoring.get::<u64>(SCHEDULE_HEARTBEAT).await.unwrap(),
        Some(2_030_512_089)
    );
    assert_eq!(laravel::cache::get::<u64>(&key).await.unwrap(), None);
    let factory = app.resolve::<HealthFactory>().await;
    let report = run(&factory, RunOptions::default()).await.unwrap().unwrap();
    assert_eq!(report.check_results[3].status, Status::Ok);
    assert_eq!(report.check_results[4].status, Status::Ok);
}

#[derive(laravel::queue::Queueable)]
struct CustomHeartbeat {
    heartbeat: HeartbeatJob,
}
#[laravel::queue::job(tries = 7, timeout = Duration::from_secs(11))]
impl CustomHeartbeat {
    async fn handle(self) -> laravel::Result<()> {
        self.heartbeat.record().await
    }
}

fn custom_jobs() -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(service_provider(HealthFactory(Arc::new(|| {
                let mut health = Health::new();
                health.checks([QueueCheck {
                    queues: vec!["urgent".into(), "urgent".into()],
                    ..QueueCheck::new()
                }
                .registered()])?;
                Ok(health)
            }))));
        })
        .with_services(|services| {
            services.instance(HeartbeatDispatcher::using(|heartbeat| {
                CustomHeartbeat { heartbeat }
                    .dispatch()
                    .on_connection("discard")
            }));
        })
        .create()
}

#[laravel::test(app = custom_jobs)]
async fn custom_native_heartbeat_job_and_its_connection_are_used(app: Application) {
    use laravel::queue::Job;
    let queue = laravel::queue::fake();
    app.command("health:queue-check-heartbeat")
        .await
        .assert_successful();
    queue
        .assert_not_pushed::<HeartbeatJob>()
        .assert_pushed_times::<CustomHeartbeat>(1)
        .assert_pushed_where::<CustomHeartbeat>(|job| {
            job.connection() == "discard" && job.queue() == "urgent"
        });
    assert_eq!(CustomHeartbeat::options().tries, Some(7));
    app.job(CustomHeartbeat {
        heartbeat: HeartbeatJob {
            cache_key: "custom".into(),
            cache_store: None,
        },
    })
    .await
    .assert_succeeded();
    assert!(
        laravel::cache::get::<u64>("custom")
            .await
            .unwrap()
            .is_some()
    );
}

#[laravel::model::model(table = "custom_health", connection = "monitoring")]
struct CustomHistory {
    id: i64,
    finished_at: i64,
    snapshot: String,
    source: String,
}
impl HistoryModel for CustomHistory {
    fn query() -> laravel::db::Builder<Self> {
        Self::query()
    }
    async fn store(snapshot: &Snapshot) -> laravel::Result<()> {
        Self::create()
            .finished_at(snapshot.finished_at as i64)
            .snapshot(serde_json::to_string(snapshot)?)
            .source("custom model")
            .await?;
        Ok(())
    }
    fn snapshot(&self) -> Result<Snapshot> {
        Ok(serde_json::from_str(&self.snapshot)?)
    }
}

fn custom_models() -> Application {
    builder()
        .with_config(|config, _| {
            config.section_mut::<HealthConfig>().stores =
                vec![StoreConfig::model::<CustomHistory>(Duration::from_secs(10))];
        })
        .create()
}

#[laravel::test(app = custom_models)]
async fn configured_model_uses_custom_table_connection_and_columns(app: Application) {
    app.boot().await.unwrap();
    laravel::db::connection("monitoring")
        .unwrap()
        .schema()
        .create("custom_health", |table| {
            table.id();
            table.big_integer("finished_at");
            table.text("snapshot");
            table.string("source");
        })
        .await
        .unwrap();
    blocking(|| {
        let mut store = ModelStore::<CustomHistory>::new(Duration::from_secs(10))?;
        for time in [99, 100, 101, 110] {
            store.save(&Snapshot {
                finished_at: time,
                check_results: vec![],
            })?;
        }
        assert_eq!(
            store
                .history(0, 200, 0, 10)?
                .iter()
                .map(|s| s.finished_at)
                .collect::<Vec<_>>(),
            [100, 101, 110]
        );
        assert_eq!(store.history(101, 110, 1, 1)?[0].finished_at, 110);
        assert!(
            store
                .history(i64::MAX as u64, i64::MAX as u64, 0, 1)?
                .is_empty()
        );
        assert!(matches!(
            store.history(i64::MAX as u64 + 1, i64::MAX as u64 + 1, 0, 1),
            Err(Error::Integer(_))
        ));
        assert!(matches!(
            store.history(0, u64::MAX, 0, 1),
            Err(Error::Integer(_))
        ));
        assert_eq!(store.latest()?.unwrap().finished_at, 110);
        Ok(())
    })
    .await
    .unwrap();
    let rows = CustomHistory::query().get().await.unwrap();
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|row| row.source == "custom model"));
    app.command("health:check").await.assert_successful();
    let rows = CustomHistory::query().get().await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].source, "custom model");
    assert_eq!(rows[0].snapshot().unwrap().check_results.len(), 5);
    assert!(HealthHistory::query().get().await.unwrap().is_empty());
}

#[laravel::test(app = application)]
async fn backups_and_result_files_use_laravel_storage_fakes(app: Application) {
    let disk = laravel::storage::fake("local").unwrap();
    disk.put("backups/2026-11-20_09-30-00.zip", "backup")
        .await
        .unwrap();
    disk.put("backups/nested/ignored.zip", "nested")
        .await
        .unwrap();
    blocking(|| {
        let mut source = DiskBackups::new("local", "backups")?;
        source.modified_format = Some("%Y-%m-%d_%H-%M-%S".into());
        source.timezone = "Europe/Brussels".into();
        let files = source.files()?;
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].size, 6);
        assert_eq!(
            files[0].modified_at,
            "2026-11-20T08:30:00Z"
                .parse::<jiff::Timestamp>()
                .unwrap()
                .as_second() as u64
        );
        let mut store = DiskStore {
            disk: laravel::storage::disk("local")?,
            path: "health.json".into(),
            runtime: tokio::runtime::Handle::current(),
        };
        let snapshot = Snapshot {
            finished_at: 42,
            check_results: vec![],
        };
        store.save(&snapshot)?;
        assert_eq!(store.latest()?, Some(snapshot));
        Ok(())
    })
    .await
    .unwrap();
    disk.assert_exists("health.json").await;
    assert!(!app.config().section::<HealthConfig>().notifications_enabled);
}

fn default_queue() -> Application {
    builder()
        .with_env("QUEUE_CONNECTION", "database")
        .with_config(|config, _| {
            config.queue.add_connection(
                "database",
                laravel::config::queue::DatabaseQueue::new().queue("reports"),
            );
        })
        .with_services(|services| {
            services.instance(HealthFactory(Arc::new(|| {
                let mut health = Health::new();
                health.checks([QueueCheck::new().registered()])?;
                Ok(health)
            })));
        })
        .create()
}

#[laravel::test(app = default_queue)]
async fn default_queue_follows_framework_config_and_fresh_results_need_no_store(app: Application) {
    let queue = laravel::queue::fake();
    app.command("health:queue-check-heartbeat")
        .await
        .assert_successful();
    queue
        .assert_pushed_times::<HeartbeatJob>(1)
        .assert_pushed_where::<HeartbeatJob>(|job| job.queue() == "reports");
    app.get("/health?fresh")
        .header("X-Secret-Token", "monitor")
        .await
        .assert_status(503)
        .assert_see("failed");
    app.job(HeartbeatJob {
        cache_key: format!("{QUEUE_HEARTBEAT}.reports"),
        cache_store: None,
    })
    .await
    .assert_succeeded();
    app.get("/health?fresh")
        .header("X-Secret-Token", "monitor")
        .await
        .assert_ok()
        .assert_see("ok");
    let factory = app.resolve::<HealthFactory>().await;
    assert!(
        blocking(move || (factory.0)()?.latest())
            .await
            .unwrap()
            .is_none()
    );
}

fn configured_notifications() -> Application {
    builder()
        .with_envs([
            ("HEALTH_NOTIFICATIONS_ENABLED", "true"),
            ("HEALTH_NOTIFICATIONS_ONLY_ON_FAILURE", "true"),
            ("HEALTH_NOTIFICATION_THROTTLE_MINUTES", "2"),
            ("HEALTH_TO_ADDRESS", "ops@example.com, second@example.com, "),
            ("MAIL_FROM_ADDRESS", "monitor@example.com"),
            ("MAIL_FROM_NAME", "Application monitor"),
        ])
        .with_config(|config, _| {
            config.section_mut::<HealthConfig>().stores = vec![StoreConfig::Cache {
                store: Some("monitoring".into()),
                key: "health:results".into(),
                ttl: Duration::from_secs(3600),
            }];
        })
        .with_services(|services| {
            services.instance(HealthFactory(Arc::new(|| {
                let mut health = Health::configured()?;
                health.checks([
                    CallbackCheck::new("Warning", |_: &Context<'_>| {
                        Ok(CheckResult::make().warning("Ignore this warning"))
                    })
                    .registered(),
                    CallbackCheck::new("Failed", |_: &Context<'_>| {
                        Ok(CheckResult::make().failed("Queue unavailable"))
                    })
                    .registered(),
                ])?;
                Ok(health)
            })));
        })
        .create()
}

#[laravel::test(app = configured_notifications)]
async fn typed_configuration_wires_native_cache_mail_recipients_and_throttle(app: Application) {
    let mail = laravel::mail::fake();
    app.command("health:check").await.assert_successful();
    app.command("health:check").await.assert_successful();
    mail.assert_sent_times::<laravel::mail::Message>(2)
        .assert_sent_where::<laravel::mail::Message>(|message| {
            message.has_to("second@example.com")
                && message.from().email() == "monitor@example.com"
                && message.from().name() == Some("Application monitor")
                && message.text().is_some_and(|body| {
                    body.contains("Queue unavailable") && !body.contains("Ignore this warning")
                })
        });
    let stored: Snapshot = laravel::cache::manager()
        .store("monitoring")
        .unwrap()
        .get("health:results")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.check_results.len(), 2);
    assert!(
        laravel::cache::get::<Snapshot>("health:results")
            .await
            .unwrap()
            .is_none()
    );
    app.travel(Duration::from_secs(120));
    app.command("health:check").await.assert_successful();
    mail.assert_sent_times::<laravel::mail::Message>(4);
}

#[laravel::test(app = application)]
async fn named_cache_checks_report_missing_stores_as_failures(app: Application) {
    let events = laravel::event::fake();
    let snapshot = blocking(|| {
        let mut health = Health::new();
        health.checks([
            CacheCheck {
                store: Some("monitoring".into()),
            }
            .registered()
            .name("Working"),
            CacheCheck {
                store: Some("missing".into()),
            }
            .registered()
            .name("Missing"),
        ])?;
        let cache = Cache::new(laravel::cache::manager().default_store()?)?;
        health.run(
            &Context {
                config: &laravel::config(),
                cache: &cache,
                clock: &SystemClock,
            },
            RunOptions::default(),
        )
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(snapshot.check_results[0].status, Status::Ok);
    assert_eq!(snapshot.check_results[1].status, Status::Failed);
    events.assert_dispatched_where::<CheckEnded>(|event| {
        event.result.name == "Missing" && event.result == snapshot.check_results[1]
    });
    assert!(app.config().cache.stores.contains_key("monitoring"));
}

fn existing_history() -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_config(|config, _| {
            let mut database = ConnectionConfig::new("sqlite::memory:");
            database.max_connections = 1;
            config.database.default = "sqlite".into();
            config
                .database
                .connections
                .insert("sqlite".into(), database);
        })
        .with_providers(|providers| {
            providers.add(service_provider(HealthFactory(Arc::new(|| {
                Ok(Health::new())
            }))));
        })
        .create()
}

#[laravel::test(app = existing_history)]
async fn migration_adopts_existing_history_without_losing_results(app: Application) {
    app.boot().await.unwrap();
    laravel::db::default_connection()
        .unwrap()
        .schema()
        .create("health_history", |table| {
            table.id();
            table.big_integer("finished_at");
            table.text("snapshot");
        })
        .await
        .unwrap();
    let snapshot = Snapshot {
        finished_at: 17,
        check_results: vec![],
    };
    HealthHistory::create()
        .finished_at(17)
        .snapshot(serde_json::to_string(&snapshot).unwrap())
        .await
        .unwrap();
    app.command("migrate --force").await.assert_successful();
    assert_eq!(
        blocking(|| ModelStore::<HealthHistory>::new(Duration::from_secs(86400))?.latest())
            .await
            .unwrap(),
        Some(snapshot)
    );
}

#[laravel::test(app = application)]
async fn native_http_fakes_reach_synchronous_probes_and_webhook_channels(_app: Application) {
    use laravel::http::{Method, client};
    use spatie_health::notifications::{NotificationChannel, WebhookChannel, WebhookKind};

    let http = client::fake()
        .with(
            "https://spatie.be/health",
            client::sequence().push(503).push(204).push(503),
        )
        .with(
            "https://search.spatie.be/health",
            serde_json::json!({"status":"available"}),
        )
        .with(
            "https://hooks.example.com/health",
            client::sequence().push(200).push(503),
        )
        .prevent_stray_requests();

    blocking(|| {
        let cache = Cache::new(laravel::cache::manager().default_store()?)?;
        let config = laravel::config();
        let context = Context {
            config: &config,
            cache: &cache,
            clock: &SystemClock,
        };
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("x-monitor", "health".parse().unwrap());
        let ping = PingCheck::new("https://spatie.be/health")
            .method(Method::HEAD)
            .headers(headers)
            .retry_times(2);
        assert_eq!(ping.run(&context)?.status, Status::Ok);
        assert_eq!(
            PingCheck::new("https://spatie.be/health")
                .retry_times(0)
                .run(&context)?
                .status,
            Status::Failed
        );
        assert_eq!(
            MeilisearchCheck {
                url: "https://search.spatie.be/health".into(),
                token: Some("search-token".into()),
                ..MeilisearchCheck::new()
            }
            .run(&context)?
            .status,
            Status::Ok
        );
        let channel = WebhookChannel::new(WebhookKind::Slack, "https://hooks.example.com/health");
        let snapshot = Snapshot {
            finished_at: context.now(),
            check_results: vec![CheckResult::make().failed("Queue stalled")],
        };
        channel.send("spatie.be", &snapshot)?;
        assert!(channel.send("spatie.be", &snapshot).is_err());
        Ok(())
    })
    .await
    .unwrap();

    http.assert_sent_count(6);
    http.assert_sent(|request| {
        request.method() == Method::HEAD && request.has_header("x-monitor", "health")
    });
    http.assert_sent(|request| {
        request.url() == "https://search.spatie.be/health"
            && request.has_header("authorization", "Bearer search-token")
    });
    http.assert_sent(|request| {
        request.method() == Method::POST
            && request.data()["text"] == "spatie.be health check results"
    });
}
