use crate::{Check, CheckResult, Context, Error, Result};
use serde_json::{Value, json};
use std::time::Duration;

pub struct FlareErrorOccurrenceCountCheck {
    pub project_id: u64,
    pub api_token: String,
    pub period: Duration,
    pub warning_threshold: u64,
    pub error_threshold: u64,
    pub base_url: String,
    pub client: reqwest::blocking::Client,
}
impl FlareErrorOccurrenceCountCheck {
    pub fn new(project_id: u64, api_token: impl Into<String>) -> Self {
        Self {
            project_id,
            api_token: api_token.into(),
            period: Duration::from_secs(3600),
            warning_threshold: 500,
            error_threshold: 1000,
            base_url: "https://flareapp.io/api".into(),
            client: reqwest::blocking::Client::new(),
        }
    }
}
impl Check for FlareErrorOccurrenceCountCheck {
    fn default_name(&self) -> &'static str {
        "FlareErrorOccurrenceCount"
    }
    fn run(&self, ctx: &Context<'_>) -> Result<CheckResult> {
        let date = |seconds: u64| -> Result<String> {
            Ok(jiff::Timestamp::from_second(i64::try_from(seconds)?)?
                .to_zoned_datetime(jiff::tz::TimeZone::UTC)
                .strftime("%Y-%m-%d %H:%M:%S")
                .to_string())
        };
        let body: Value = self
            .client
            .get(format!(
                "{}/projects/{}/error-occurrence-count",
                self.base_url, self.project_id
            ))
            .timeout(Duration::from_secs(10))
            .query(&[
                (
                    "start_date",
                    date(ctx.now().saturating_sub(self.period.as_secs()))?,
                ),
                ("end_date", date(ctx.now())?),
                ("api_token", self.api_token.clone()),
            ])
            .send()?
            .error_for_status()?
            .json()?;
        let count = body["count"]
            .as_u64()
            .ok_or_else(|| Error::Invalid("Flare response lacks count".into()))?;
        let summary = format!(
            "{count} errors in past {} minutes",
            self.period.as_secs() / 60
        );
        let result = CheckResult::make()
            .meta(json!({"count":count}))
            .short_summary(&summary);
        Ok(if count > self.error_threshold {
            result.failed(summary)
        } else if count > self.warning_threshold {
            result.warning(summary)
        } else {
            result
        })
    }
}
