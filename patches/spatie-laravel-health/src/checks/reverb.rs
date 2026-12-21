use crate::{Check, CheckResult, Context, Error, Result};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};

/// Implement with the application's authenticated broadcasting client, not an unauthenticated ping.
pub trait Broadcaster: Send + Sync {
    fn channels(&self, connection: &str, timeout: Duration) -> Result<Value>;
}
pub struct ReverbCheck {
    pub broadcaster: Arc<dyn Broadcaster>,
    pub connection_name: String,
    pub timeout: Duration,
}
impl ReverbCheck {
    pub fn new(broadcaster: Arc<dyn Broadcaster>) -> Self {
        Self {
            broadcaster,
            connection_name: "reverb".into(),
            timeout: Duration::from_secs(1),
        }
    }
}
impl Check for ReverbCheck {
    fn default_name(&self) -> &'static str {
        "Reverb"
    }
    fn run(&self, _: &Context<'_>) -> Result<CheckResult> {
        if self.timeout < Duration::from_secs(1) {
            return Err(Error::Invalid(
                "Reverb timeout must be at least one second".into(),
            ));
        }
        let result = CheckResult::make().meta(json!({"connection_name":self.connection_name}));
        Ok(
            match self
                .broadcaster
                .channels(&self.connection_name, self.timeout)
            {
                Ok(body) if body["channels"].is_object() || body["channels"].is_array() => {
                    result.short_summary("Connected")
                }
                Ok(_) => result
                    .failed("Reverb did not return a channel listing")
                    .short_summary("Unexpected response"),
                Err(_) => result
                    .failed("Could not query Reverb channels")
                    .short_summary("Unreachable"),
            },
        )
    }
}
