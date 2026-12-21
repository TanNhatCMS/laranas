use crate::{Check, CheckResult, Context, Result};
use serde_json::json;
use std::{sync::Arc, time::Duration};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupervisorStatus {
    Running,
    Paused,
    Stopped,
}
pub trait Supervisor: Send + Sync {
    fn status(&self) -> Result<SupervisorStatus>;
}
pub struct HorizonCheck {
    pub supervisor: Arc<dyn Supervisor>,
    pub heartbeat_url: Option<String>,
    pub ping_timeout: Duration,
    pub ping_retry_times: u32,
}
impl HorizonCheck {
    pub fn new(supervisor: Arc<dyn Supervisor>) -> Self {
        Self {
            supervisor,
            heartbeat_url: None,
            ping_timeout: Duration::from_secs(3),
            ping_retry_times: 1,
        }
    }
}
impl Check for HorizonCheck {
    fn default_name(&self) -> &'static str {
        "Horizon"
    }
    fn run(&self, ctx: &Context<'_>) -> Result<CheckResult> {
        Ok(match self.supervisor.status()? {
            SupervisorStatus::Stopped => CheckResult::make()
                .failed("Horizon is not running")
                .short_summary("Not running"),
            SupervisorStatus::Paused => CheckResult::make()
                .warning("Horizon is paused")
                .short_summary("Paused"),
            SupervisorStatus::Running => {
                let mut result = CheckResult::make().short_summary("Running");
                if let Some(url) = self.heartbeat_url.as_ref().or_else(|| {
                    ctx.config
                        .get::<crate::config::HealthConfig>()
                        .and_then(|config| config.horizon_heartbeat_url.as_ref())
                }) {
                    result = result.meta(json!({"heartbeat_delivered":ping_heartbeat(url, self.ping_timeout, self.ping_retry_times)}));
                }
                result
            }
        })
    }
}

pub(super) fn ping_heartbeat(url: &str, timeout: Duration, attempts: u32) -> bool {
    if timeout.is_zero() {
        return false;
    }
    let client = reqwest::blocking::Client::new();
    (0..attempts.max(1)).any(|_| {
        client
            .get(url)
            .timeout(timeout)
            .send()
            .is_ok_and(|r| r.status().is_success())
    })
}
