use super::horizon::ping_heartbeat;
use crate::{Check, CheckResult, Context, Result};
use serde_json::json;
use std::time::Duration;

pub const SCHEDULE_HEARTBEAT: &str = "health:checks:schedule:latestHeartbeatAt";
pub const QUEUE_HEARTBEAT: &str = "health:checks:queue:latestHeartbeatAt";

pub struct ScheduleCheck {
    pub cache_key: String,
    pub cache_store: Option<String>,
    pub heartbeat_max_age: Duration,
    pub heartbeat_url: Option<String>,
    pub ping_timeout: Duration,
    pub ping_retry_times: u32,
}
impl Default for ScheduleCheck {
    fn default() -> Self {
        Self {
            cache_key: SCHEDULE_HEARTBEAT.into(),
            cache_store: None,
            heartbeat_max_age: Duration::from_secs(60),
            heartbeat_url: None,
            ping_timeout: Duration::from_secs(3),
            ping_retry_times: 1,
        }
    }
}
impl ScheduleCheck {
    pub fn new() -> Self {
        Self::default()
    }
}
impl Check for ScheduleCheck {
    fn default_name(&self) -> &'static str {
        "Schedule"
    }
    fn schedule_heartbeat_keys(&self) -> Vec<String> {
        vec![self.cache_key.clone()]
    }
    fn heartbeat_cache_store(&self) -> Option<String> {
        self.cache_store.clone()
    }
    fn run(&self, ctx: &Context<'_>) -> Result<CheckResult> {
        let named;
        let cache = if let Some(name) = &self.cache_store {
            named = ctx.cache.store(name)?;
            &named
        } else {
            ctx.cache
        };
        let last = cache.get(&self.cache_key)?.and_then(|v| v.as_u64());
        if last.is_none_or(|last| ctx.now().saturating_sub(last) > self.heartbeat_max_age.as_secs())
        {
            return Ok(CheckResult::make().failed("The schedule did not run recently"));
        }
        let mut result = CheckResult::make();
        if let Some(url) = self.heartbeat_url.as_ref().or_else(|| {
            ctx.config
                .get::<crate::config::HealthConfig>()
                .and_then(|config| config.schedule_heartbeat_url.as_ref())
        }) {
            result = result.meta(json!({"heartbeat_delivered":ping_heartbeat(url, self.ping_timeout, self.ping_retry_times)}));
        }
        Ok(result)
    }
}

pub struct QueueCheck {
    pub queues: Vec<String>,
    pub cache_key: String,
    pub cache_store: Option<String>,
    pub maximum_age: Duration,
}
impl Default for QueueCheck {
    fn default() -> Self {
        Self {
            queues: vec![],
            cache_key: QUEUE_HEARTBEAT.into(),
            cache_store: None,
            maximum_age: Duration::from_secs(300),
        }
    }
}
impl QueueCheck {
    pub fn new() -> Self {
        Self::default()
    }

    /// An empty selection monitors the default connection's configured queue.
    pub fn queues<'a>(&'a self, config: &'a laravel::config::Config) -> Vec<&'a str> {
        if self.queues.is_empty() {
            vec![
                config
                    .queue
                    .connections
                    .get(&config.queue.default)
                    .map_or("default", |connection| connection.queue()),
            ]
        } else {
            let mut queues = vec![];
            for queue in &self.queues {
                if !queues.contains(&queue.as_str()) {
                    queues.push(queue.as_str());
                }
            }
            queues
        }
    }
}
impl Check for QueueCheck {
    fn default_name(&self) -> &'static str {
        "Queue"
    }
    fn queue_heartbeat_keys(&self, config: &laravel::config::Config) -> Vec<(String, String)> {
        self.queues(config)
            .into_iter()
            .map(|q| (q.to_owned(), format!("{}.{q}", self.cache_key)))
            .collect()
    }
    fn heartbeat_cache_store(&self) -> Option<String> {
        self.cache_store.clone()
    }
    fn run(&self, ctx: &Context<'_>) -> Result<CheckResult> {
        let named;
        let cache = if let Some(name) = &self.cache_store {
            named = ctx.cache.store(name)?;
            &named
        } else {
            ctx.cache
        };
        let mut failed = vec![];
        for queue in self.queues(ctx.config) {
            let last = cache
                .get(&format!("{}.{queue}", self.cache_key))?
                .and_then(|v| v.as_u64());
            if last.is_none_or(|last| ctx.now().saturating_sub(last) > self.maximum_age.as_secs()) {
                failed.push(queue);
            }
        }
        Ok(if failed.is_empty() {
            CheckResult::make()
        } else {
            CheckResult::make()
                .failed("Queue jobs are not running recently")
                .meta(json!({"queues":failed}))
        })
    }
}
