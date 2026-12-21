use crate::{Check, CheckResult, Context, Result};
use laravel::http::client::{Client, reqwest};
use serde_json::Value;
use std::time::Duration;

#[must_use]
pub struct PingCheck {
    pub url: String,
    pub method: reqwest::Method,
    pub headers: reqwest::header::HeaderMap,
    pub timeout: Duration,
    pub retry_times: u32,
    pub failure_message: Option<String>,
    pub client: Client,
}
impl PingCheck {
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            method: reqwest::Method::GET,
            headers: Default::default(),
            timeout: Duration::from_secs(1),
            retry_times: 1,
            failure_message: None,
            client: Client::new()
                .configure_transport(|transport| transport.retry(reqwest::retry::never())),
        }
    }
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
    pub fn retry_times(mut self, count: u32) -> Self {
        self.retry_times = count;
        self
    }
    pub fn method(mut self, method: reqwest::Method) -> Self {
        self.method = method;
        self
    }
    pub fn headers(mut self, headers: reqwest::header::HeaderMap) -> Self {
        self.headers = headers;
        self
    }
    pub fn failure_message(mut self, message: impl Into<String>) -> Self {
        self.failure_message = Some(message.into());
        self
    }
}
impl Check for PingCheck {
    fn default_name(&self) -> &'static str {
        "Ping"
    }
    fn run(&self, context: &Context<'_>) -> Result<CheckResult> {
        let headers = self
            .headers
            .iter()
            .map(|(name, value)| {
                value
                    .to_str()
                    .map(|value| (name.as_str(), value))
                    .map_err(|_| {
                        crate::Error::Invalid("ping headers must contain visible ASCII".into())
                    })
            })
            .collect::<Result<Vec<_>>>()?;
        for _ in 0..self.retry_times.max(1) {
            if context
                .cache
                .wait(
                    self.client
                        .request(self.method.clone(), &self.url)
                        .headers(headers.iter().copied())
                        .timeout(self.timeout.max(Duration::from_nanos(1)))
                        .stream(),
                )
                .is_ok_and(|response| response.status().is_success())
            {
                return Ok(CheckResult::make().short_summary("Reachable"));
            }
        }
        Ok(CheckResult::make()
            .failed(
                self.failure_message
                    .as_deref()
                    .unwrap_or("Pinging the service failed"),
            )
            .short_summary("Unreachable"))
    }
}

pub struct MeilisearchCheck {
    pub url: String,
    pub token: Option<String>,
    pub timeout: Duration,
    pub client: Client,
}
impl Default for MeilisearchCheck {
    fn default() -> Self {
        Self {
            url: "http://127.0.0.1:7700/health".into(),
            token: None,
            timeout: Duration::from_secs(1),
            client: Client::new()
                .configure_transport(|transport| transport.retry(reqwest::retry::never())),
        }
    }
}
impl MeilisearchCheck {
    pub fn new() -> Self {
        Self::default()
    }
}
impl Check for MeilisearchCheck {
    fn default_name(&self) -> &'static str {
        "Meilisearch"
    }
    fn run(&self, context: &Context<'_>) -> Result<CheckResult> {
        let mut request = self
            .client
            .get(&self.url)
            .timeout(self.timeout.max(Duration::from_nanos(1)));
        if let Some(token) = &self.token {
            request = request.token(token);
        }
        let Ok(response) = context.cache.wait(request.send()) else {
            return Ok(CheckResult::make()
                .failed("Could not reach Meilisearch")
                .short_summary("Unreachable"));
        };
        if !response.status().is_success() {
            return Ok(CheckResult::make().failed("Meilisearch returned an HTTP error"));
        }
        let body: Value = response.json().map_err(laravel::Error::from)?;
        let status = body["status"].as_str().unwrap_or("missing status");
        let result = CheckResult::make().short_summary(status);
        Ok(if matches!(status, "available" | "running") {
            result
        } else {
            result.failed(format!("Meilisearch returned {status}"))
        })
    }
}
