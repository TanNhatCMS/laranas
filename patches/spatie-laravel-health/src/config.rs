//! Typed application settings. Set sections in `with_config` after provider defaults.
use crate::{Health, Result, integration::Cache, notifications::*, stores::*};
use laravel::config::Env;
use std::{sync::Arc, time::Duration};

#[derive(Clone)]
pub enum StoreConfig {
    Memory,
    Model {
        make: fn(Duration) -> Result<Box<dyn ResultStore>>,
        keep_history: Duration,
    },
    Cache {
        store: Option<String>,
        key: String,
        ttl: Duration,
    },
    Disk {
        disk: String,
        path: String,
    },
}

impl StoreConfig {
    pub fn model<M: HistoryModel>(keep_history: Duration) -> Self {
        Self::Model {
            make: |duration| Ok(Box::new(ModelStore::<M>::new(duration)?)),
            keep_history,
        }
    }
}

#[derive(Clone)]
pub struct HealthConfig {
    pub stores: Vec<StoreConfig>,
    pub notifications_enabled: bool,
    pub only_on_failure: bool,
    pub throttle: Duration,
    pub throttle_key: String,
    pub mail_to: Vec<String>,
    pub mail_from: String,
    pub mail_from_name: Option<String>,
    pub slack_webhook: Option<String>,
    pub slack: SlackOptions,
    pub teams_webhook: Option<String>,
    pub schedule_heartbeat_url: Option<String>,
    pub horizon_heartbeat_url: Option<String>,
}

impl Default for HealthConfig {
    fn default() -> Self {
        Self::from_env(&Env::default())
    }
}

impl HealthConfig {
    pub fn from_env(env: &Env) -> Self {
        Self {
            stores: vec![StoreConfig::model::<HealthHistory>(Duration::from_secs(
                5 * 86400,
            ))],
            notifications_enabled: env.get("HEALTH_NOTIFICATIONS_ENABLED").unwrap_or(true),
            only_on_failure: env
                .get("HEALTH_NOTIFICATIONS_ONLY_ON_FAILURE")
                .unwrap_or(false),
            throttle: Duration::from_secs(
                env.get::<u64>("HEALTH_NOTIFICATION_THROTTLE_MINUTES")
                    .unwrap_or(60)
                    .saturating_mul(60),
            ),
            throttle_key: "health:latestNotificationSentAt:".into(),
            mail_to: env
                .get::<String>("HEALTH_TO_ADDRESS")
                .map(|addresses| {
                    addresses
                        .split(',')
                        .map(str::trim)
                        .filter(|address| !address.is_empty())
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
            mail_from: env
                .get("MAIL_FROM_ADDRESS")
                .unwrap_or_else(|| "hello@example.com".into()),
            mail_from_name: env.get("MAIL_FROM_NAME"),
            slack_webhook: env.get("HEALTH_SLACK_WEBHOOK_URL"),
            slack: SlackOptions::default(),
            teams_webhook: env.get("HEALTH_TEAMS_WEBHOOK_URL"),
            schedule_heartbeat_url: env.get("SCHEDULE_HEARTBEAT_URL"),
            horizon_heartbeat_url: env.get("HORIZON_HEARTBEAT_URL"),
        }
    }
}

impl Health {
    /// Build stores and notification channels from the application's typed configuration.
    /// Call inside a blocking probe boundary, such as the provider's factory.
    pub fn configured() -> Result<Self> {
        let config = laravel::config();
        let settings = config.section::<HealthConfig>();
        let mut health = Self::new();
        for store in &settings.stores {
            health.stores.push(match store {
                StoreConfig::Memory => Box::<InMemoryStore>::default(),
                StoreConfig::Model { make, keep_history } => make(*keep_history)?,
                StoreConfig::Cache { store, key, ttl } => {
                    let manager = laravel::cache::manager();
                    let repository = match store {
                        Some(name) => manager.store(name)?,
                        None => manager.default_store()?,
                    };
                    Box::new(CacheStore {
                        cache: Arc::new(Cache::new(repository)?),
                        key: key.clone(),
                        ttl: *ttl,
                    })
                }
                StoreConfig::Disk { disk, path } => Box::new(DiskStore {
                    disk: laravel::storage::disk(disk)?,
                    path: path.clone(),
                    runtime: tokio::runtime::Handle::current(),
                }),
            });
        }
        health.notifications = Notifications {
            enabled: settings.notifications_enabled,
            only_on_failure: settings.only_on_failure,
            throttle: settings.throttle,
            throttle_key: settings.throttle_key.clone(),
            application: config.app.name.clone(),
            channels: vec![],
        };
        if !settings.mail_to.is_empty() {
            health.notifications.channels.push(Box::new(MailChannel {
                mailer: Arc::new(LaravelMailer),
                from: settings.mail_from.clone(),
                to: settings.mail_to.clone(),
            }));
        }
        for (kind, url) in [
            (WebhookKind::Slack, &settings.slack_webhook),
            (WebhookKind::Teams, &settings.teams_webhook),
        ] {
            if let Some(url) = url {
                let mut channel = WebhookChannel::new(kind, url);
                channel.slack = settings.slack.clone();
                health.notifications.channels.push(Box::new(channel));
            }
        }
        Ok(health)
    }
}
