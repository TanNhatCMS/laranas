use crate::{Check, CheckResult, Context, Error, Result};
use serde_json::json;
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

#[derive(Default)]
#[must_use]
pub struct DebugModeCheck {
    expected: bool,
}

impl DebugModeCheck {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn expected_to_be(mut self, expected: bool) -> Self {
        self.expected = expected;
        self
    }
}

impl Check for DebugModeCheck {
    fn default_name(&self) -> &'static str {
        "DebugMode"
    }
    fn run(&self, ctx: &Context<'_>) -> Result<CheckResult> {
        let actual = ctx.config.app.debug;
        let result = CheckResult::make()
            .meta(json!({"actual":actual, "expected":self.expected}))
            .short_summary(actual.to_string());
        Ok(if actual == self.expected {
            result
        } else {
            result.failed(format!(
                "Debug mode was expected to be {}, but was {actual}",
                self.expected
            ))
        })
    }
}

#[must_use]
pub struct EnvironmentCheck {
    expected: String,
}

impl Default for EnvironmentCheck {
    fn default() -> Self {
        Self {
            expected: "production".into(),
        }
    }
}
impl EnvironmentCheck {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn expect_environment(mut self, expected: impl Into<String>) -> Self {
        self.expected = expected.into();
        self
    }
}
impl Check for EnvironmentCheck {
    fn default_name(&self) -> &'static str {
        "Environment"
    }
    fn run(&self, ctx: &Context<'_>) -> Result<CheckResult> {
        let actual = ctx.config.app.env.to_string();
        let result = CheckResult::make()
            .meta(json!({"actual": actual, "expected":self.expected}))
            .short_summary(&actual);
        Ok(if actual == self.expected {
            result
        } else {
            result.failed(format!(
                "Environment was expected to be {}, but was {actual}",
                self.expected
            ))
        })
    }
}

#[derive(Default)]
pub struct OptimizedAppCheck;

impl OptimizedAppCheck {
    pub fn new() -> Self {
        Self
    }
}
impl Check for OptimizedAppCheck {
    fn default_name(&self) -> &'static str {
        "OptimizedApp"
    }
    fn run(&self, _ctx: &Context<'_>) -> Result<CheckResult> {
        Err(Error::Invalid(
            "Laravel 0.1.0 does not expose PHP-style config, route or event cache status".into(),
        ))
    }
}

#[derive(Default)]
pub struct CacheCheck {
    pub store: Option<String>,
}
impl CacheCheck {
    pub fn new() -> Self {
        Self::default()
    }
}
impl Check for CacheCheck {
    fn default_name(&self) -> &'static str {
        "Cache"
    }
    fn run(&self, ctx: &Context<'_>) -> Result<CheckResult> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let named;
        let cache = if let Some(name) = &self.store {
            named = match ctx.cache.store(name) {
                Ok(cache) => cache,
                Err(_) => {
                    return Ok(
                        CheckResult::make().failed("Could not open the application cache store")
                    );
                }
            };
            &named
        } else {
            ctx.cache
        };
        let key = format!(
            "health:probe:{}:{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let expected = json!(format!("{}:{key}", ctx.now()));
        let probe = || -> Result<bool> {
            cache.put(&key, expected.clone(), Duration::from_secs(10))?;
            Ok(cache.get(&key)? == Some(expected))
        };
        let result = probe();
        let cleanup = cache.forget(&key);
        Ok(match (result, cleanup) {
            (Ok(true), Ok(())) => CheckResult::make(),
            _ => CheckResult::make()
                .failed("Could not write, read and remove an application cache value"),
        })
    }
}
