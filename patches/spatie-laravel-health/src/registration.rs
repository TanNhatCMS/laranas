use crate::{Check, CheckResult, Context, Error, Result, Status};
use jiff::{Timestamp, tz::TimeZone};
use serde_json::json;
use std::{str::FromStr, time::Duration};

type Condition = Box<dyn Fn(&Context<'_>) -> bool + Send + Sync>;

/// A probe with its name, schedule, execution conditions and failure grace period.
#[must_use]
pub struct RegisteredCheck {
    /// Unique name used for registration, fakes and failure tracking.
    pub name: String,
    /// Human-readable label used in results and notifications.
    pub label: String,
    custom_label: bool,
    pub(crate) check: Box<dyn Check>,
    schedule: croner::Cron,
    timezone: TimeZone,
    conditions: Vec<Condition>,
    grace: Duration,
}

impl std::fmt::Debug for RegisteredCheck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RegisteredCheck")
            .field("name", &self.name)
            .field("label", &self.label)
            .field("schedule", &self.schedule)
            .field("timezone", &self.timezone)
            .field("grace", &self.grace)
            .finish_non_exhaustive()
    }
}

impl RegisteredCheck {
    /// Register a probe to run every minute in UTC, without conditions or grace.
    pub fn new(check: impl Check + 'static) -> Self {
        let name = check.default_name().to_owned();
        let label = default_label(&name);
        Self {
            name,
            label,
            custom_label: false,
            check: Box::new(check),
            schedule: croner::Cron::from_str("* * * * *").expect("valid built-in cron"),
            timezone: TimeZone::UTC,
            conditions: vec![],
            grace: Duration::ZERO,
        }
    }

    /// Set the unique name, updating the default label unless a custom label was set.
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        if !self.custom_label {
            self.label = default_label(&self.name);
        }
        self
    }

    /// Set a display label that subsequent name changes will preserve.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self.custom_label = true;
        self
    }

    /// Set a five-field cron expression and IANA timezone.
    ///
    /// # Errors
    /// Returns an error for an invalid expression, field count or timezone.
    pub fn cron(mut self, expression: &str, timezone: &str) -> Result<Self> {
        if expression.split_whitespace().count() != 5 {
            return Err(Error::CronFieldCount);
        }
        self.schedule = croner::Cron::from_str(expression)?;
        self.timezone = TimeZone::get(timezone)?;
        Ok(self)
    }

    /// Run only when this condition and all previously registered conditions pass.
    pub fn only_if(
        mut self,
        condition: impl Fn(&Context<'_>) -> bool + Send + Sync + 'static,
    ) -> Self {
        self.conditions.push(Box::new(condition));
        self
    }

    /// Skip when the condition is true.
    pub fn unless(self, condition: impl Fn(&Context<'_>) -> bool + Send + Sync + 'static) -> Self {
        self.only_if(move |context| !condition(context))
    }

    /// Report failures as warnings until the grace period has elapsed.
    pub fn fail_after(mut self, grace: Duration) -> Self {
        self.grace = grace;
        self
    }

    fn due(&self, context: &Context<'_>) -> Result<bool> {
        let seconds = i64::try_from(context.now())?;
        let now = Timestamp::from_second(seconds - seconds % 60)?;
        Ok(self
            .schedule
            .is_time_matching(&now.to_zoned_datetime(self.timezone.clone()))?
            && self.conditions.iter().all(|condition| condition(context)))
    }

    pub(crate) fn run(&self, context: &Context<'_>) -> Result<CheckResult> {
        let due = self.due(context)?;
        let mut result = if due {
            context
                .cache
                .wait(laravel::event::dispatch(crate::events::CheckStarting {
                    name: self.name.clone(),
                    label: self.label.clone(),
                }))?;
            let mut result = match self.check.run(context) {
                Ok(result) => result,
                Err(error) => {
                    laravel::report(error);
                    CheckResult {
                        status: Status::Crashed,
                        ..CheckResult::make().short_summary("Check did not complete")
                    }
                }
            };
            let key = format!("health:first-failure:{}", self.name);
            if result.status == Status::Failed && !self.grace.is_zero() {
                let first = context.cache.get(&key)?.and_then(|value| value.as_u64());
                if first.is_none() {
                    context.cache.put(
                        &key,
                        json!(context.now()),
                        Duration::from_secs(86400 * 365),
                    )?;
                }
                if first
                    .is_none_or(|first| context.now().saturating_sub(first) < self.grace.as_secs())
                {
                    result.status = Status::Warning;
                }
            } else if result.status == Status::Ok {
                context.cache.forget(&key)?;
            }
            result
        } else {
            CheckResult {
                status: Status::Skipped,
                ..CheckResult::make()
            }
        };
        result.name.clone_from(&self.name);
        result.label.clone_from(&self.label);
        if result.short_summary.is_empty() {
            result.short_summary = result.status.as_str().into();
        }
        if due {
            context
                .cache
                .wait(laravel::event::dispatch(crate::events::CheckEnded {
                    result: result.clone(),
                }))?;
        }
        Ok(result)
    }
}

fn default_label(name: &str) -> String {
    name.chars()
        .enumerate()
        .fold(String::new(), |mut label, (index, character)| {
            if index > 0 && character.is_uppercase() {
                label.push(' ');
            }
            label.push(character);
            label
        })
}
