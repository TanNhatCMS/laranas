use crate::{Check, CheckResult, Context, Result};
use serde_json::json;
use std::sync::Arc;

pub trait RedisDiagnostics: Send + Sync {
    fn ping(&self, connection: &str) -> Result<bool>;
    fn used_memory_bytes(&self, connection: &str) -> Result<u64>;
}

/// Uses the application's named Laravel Redis connections.
#[cfg(feature = "service-clients")]
#[derive(Default)]
pub struct LaravelRedis;

#[cfg(feature = "service-clients")]
impl RedisDiagnostics for LaravelRedis {
    fn ping(&self, name: &str) -> Result<bool> {
        let connection = laravel::redis::connection(name)?;
        let pong: String = tokio::runtime::Handle::current()
            .block_on(async { connection.command("PING").await })?;
        Ok(pong == "PONG")
    }
    fn used_memory_bytes(&self, name: &str) -> Result<u64> {
        let connection = laravel::redis::connection(name)?;
        let info: String = tokio::runtime::Handle::current()
            .block_on(async { connection.command("INFO").arg("memory").await })?;
        info.lines()
            .find_map(|line| line.trim().strip_prefix("used_memory:"))
            .and_then(|value| value.parse().ok())
            .ok_or_else(|| crate::Error::Invalid("Redis INFO lacks used_memory".into()))
    }
}

pub struct RedisCheck {
    pub probe: Arc<dyn RedisDiagnostics>,
    pub connection_name: String,
}
impl RedisCheck {
    pub fn new(probe: Arc<dyn RedisDiagnostics>) -> Self {
        Self {
            probe,
            connection_name: "default".into(),
        }
    }
}
impl Check for RedisCheck {
    fn default_name(&self) -> &'static str {
        "Redis"
    }
    fn run(&self, _: &Context<'_>) -> Result<CheckResult> {
        let result = CheckResult::make().meta(json!({"connection_name":self.connection_name}));
        Ok(if self.probe.ping(&self.connection_name).unwrap_or(false) {
            result
        } else {
            result.failed("Could not connect to Redis")
        })
    }
}
pub struct RedisMemoryUsageCheck {
    pub probe: Arc<dyn RedisDiagnostics>,
    pub connection_name: String,
    pub warn_when_above_mb: Option<f64>,
    pub fail_when_above_mb: f64,
}
impl RedisMemoryUsageCheck {
    pub fn new(probe: Arc<dyn RedisDiagnostics>) -> Self {
        Self {
            probe,
            connection_name: "default".into(),
            warn_when_above_mb: None,
            fail_when_above_mb: 500.0,
        }
    }
}
impl Check for RedisMemoryUsageCheck {
    fn default_name(&self) -> &'static str {
        "RedisMemoryUsage"
    }
    fn run(&self, _: &Context<'_>) -> Result<CheckResult> {
        let mb = (self.probe.used_memory_bytes(&self.connection_name)? as f64 / 1024.0 / 1024.0
            * 100.0)
            .round()
            / 100.0;
        let result = CheckResult::make()
            .meta(json!({"memory_usage":mb,"connection_name":self.connection_name}))
            .short_summary(format!("{mb} MB used"));
        Ok(if mb >= self.fail_when_above_mb {
            result.failed(format!("Redis memory usage is {mb} MB"))
        } else if self.warn_when_above_mb.is_some_and(|w| mb >= w) {
            result.warning(format!("Redis memory usage is {mb} MB"))
        } else {
            result
        })
    }
}
