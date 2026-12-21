//! Registration and execution of application health checks.

use crate::integration::{Cache, Clock};
pub use crate::registration::RegisteredCheck;
pub use crate::results::{CheckResult, Snapshot, Status};
use crate::{Error, Result, notifications::Notifications, stores::ResultStore};
use laravel::config::Config;
use serde_json::{Value, json};
use std::{collections::HashSet, time::Duration};

/// The clock returns time since the Unix epoch. Cache TTLs may use a separate clock.
pub struct Context<'a> {
    /// Application configuration read by probes.
    pub config: &'a Config,
    /// Shared application cache used for heartbeats, grace periods and pauses.
    pub cache: &'a Cache,
    /// Probe clock, expressed as time since the Unix epoch.
    pub clock: &'a dyn Clock,
}

impl Context<'_> {
    /// Current time in whole seconds since the Unix epoch.
    pub fn now(&self) -> u64 {
        self.clock.now().as_secs()
    }

    /// Record the current time under a cache key for one year.
    pub fn heartbeat(&self, key: &str) -> Result<()> {
        self.cache
            .put(key, json!(self.now()), Duration::from_secs(86400 * 365))?;
        Ok(())
    }
}

/// A synchronous health probe. Run framework-backed probes on a blocking thread.
pub trait Check: Send + Sync {
    /// Default registration name, which must be unique within a runner.
    fn default_name(&self) -> &'static str;
    /// Inspect the service, returning a status or an error if the probe could not complete.
    fn run(&self, context: &Context<'_>) -> Result<CheckResult>;
    /// Optional application-owned request-termination hook.
    fn on_terminate(&self, _request: &Value, _response: &Value) -> Result<()> {
        Ok(())
    }
    /// Scheduler heartbeat keys to record before running the checks.
    fn schedule_heartbeat_keys(&self) -> Vec<String> {
        vec![]
    }
    /// Queue names and heartbeat keys for the dispatcher.
    fn queue_heartbeat_keys(&self, _config: &Config) -> Vec<(String, String)> {
        vec![]
    }
    /// Named cache store for heartbeats, or `None` for the default store.
    fn heartbeat_cache_store(&self) -> Option<String> {
        None
    }
    /// Wrap this probe with its registration, schedule and execution conditions.
    fn registered(self) -> RegisteredCheck
    where
        Self: Sized + 'static,
    {
        RegisteredCheck::new(self)
    }
}

/// Per-run options. Both persistence and notifications are enabled by default.
#[derive(Debug, Clone, Copy, Default)]
pub struct RunOptions {
    /// Skip all result stores for this run.
    pub do_not_store_results: bool,
    /// Skip all notification channels for this run.
    pub no_notification: bool,
}

/// An ordered set of checks, result stores and notification channels.
#[derive(Default)]
pub struct Health {
    checks: Vec<RegisteredCheck>,
    /// Stores written in order; the first store supplies the latest results.
    pub stores: Vec<Box<dyn ResultStore>>,
    /// Delivery channels and throttling settings.
    pub notifications: Notifications,
}

impl Health {
    /// Create a runner without checks, stores or notification channels.
    pub fn new() -> Self {
        Self::default()
    }

    /// Append a batch of checks in order, rejecting the entire batch on error.
    ///
    /// # Errors
    /// Returns [`Error::EmptyCheckName`] or [`Error::DuplicateCheckName`] without
    /// modifying the registered checks.
    pub fn checks(
        &mut self,
        checks: impl IntoIterator<Item = RegisteredCheck>,
    ) -> Result<&mut Self> {
        let incoming: Vec<_> = checks.into_iter().collect();
        let mut names: HashSet<_> = self.checks.iter().map(|c| c.name.as_str()).collect();
        for check in &incoming {
            if check.name.trim().is_empty() {
                return Err(Error::EmptyCheckName);
            }
            if !names.insert(&check.name) {
                return Err(Error::DuplicateCheckName(check.name.clone()));
            }
        }
        self.checks.extend(incoming);
        Ok(self)
    }

    /// Remove all probes, leaving stores and notification settings unchanged.
    pub fn clear_checks(&mut self) {
        self.checks.clear();
    }

    /// Replace only the probe, retaining its name, label, schedule and conditions.
    ///
    /// # Errors
    /// Returns [`Error::UnknownCheck`] if the name is not registered.
    pub fn fake(&mut self, name: &str, replacement: impl Check + 'static) -> Result<()> {
        let registered = self
            .checks
            .iter_mut()
            .find(|check| check.name == name)
            .ok_or_else(|| Error::UnknownCheck(name.into()))?;
        registered.check = Box::new(replacement);
        Ok(())
    }

    /// Invoke from the host's request-termination middleware, after sending its response.
    pub fn terminate(&self, request: &Value, response: &Value) -> Result<()> {
        for check in &self.checks {
            check.check.on_terminate(request, response)?;
        }
        Ok(())
    }

    /// Inspect checks in registration order.
    pub fn registered_checks(&self) -> &[RegisteredCheck] {
        &self.checks
    }

    /// Collect scheduler heartbeat keys without cache-store selections.
    pub fn schedule_heartbeat_keys(&self) -> Vec<String> {
        self.checks
            .iter()
            .flat_map(|c| c.check.schedule_heartbeat_keys())
            .collect()
    }

    /// Collect queue names and heartbeat keys without cache-store selections.
    pub fn queue_heartbeat_keys(&self, config: &Config) -> Vec<(String, String)> {
        self.checks
            .iter()
            .flat_map(|c| c.check.queue_heartbeat_keys(config))
            .collect()
    }

    /// Collect scheduler heartbeat keys with their optional named cache stores.
    pub fn schedule_heartbeats(&self) -> Vec<(String, Option<String>)> {
        self.checks
            .iter()
            .flat_map(|c| {
                c.check
                    .schedule_heartbeat_keys()
                    .into_iter()
                    .map(|key| (key, c.check.heartbeat_cache_store()))
            })
            .collect()
    }

    /// Collect queue names, heartbeat keys and optional named cache stores.
    pub fn queue_heartbeats(&self, config: &Config) -> Vec<(String, String, Option<String>)> {
        self.checks
            .iter()
            .flat_map(|c| {
                c.check
                    .queue_heartbeat_keys(config)
                    .into_iter()
                    .map(|(queue, key)| (queue, key, c.check.heartbeat_cache_store()))
            })
            .collect()
    }

    /// Pause runs until the shared cache marker expires or [`Self::resume`] is called.
    pub fn pause(ctx: &Context<'_>, duration: Duration) -> Result<()> {
        ctx.cache.put("health:paused", json!(true), duration)?;
        Ok(())
    }

    /// Clear the shared pause marker.
    pub fn resume(ctx: &Context<'_>) -> Result<()> {
        ctx.cache.forget("health:paused")?;
        Ok(())
    }

    /// Returns `None` when paused; the previous stored results remain unchanged.
    ///
    /// Probe errors become crashed results. Panics are not caught. Cache, event,
    /// store and notification failures stop the run and return an error.
    pub fn run(&mut self, ctx: &Context<'_>, options: RunOptions) -> Result<Option<Snapshot>> {
        if ctx.cache.get("health:paused")?.is_some() {
            return Ok(None);
        }
        let results = self
            .checks
            .iter()
            .map(|check| check.run(ctx))
            .collect::<Result<_>>()?;
        let snapshot = Snapshot {
            finished_at: ctx.now(),
            check_results: results,
        };
        if !options.do_not_store_results {
            for store in &mut self.stores {
                store.save(&snapshot)?;
            }
        }
        if !options.no_notification {
            self.notifications.send(ctx, &snapshot)?;
        }
        ctx.cache
            .wait(laravel::event::dispatch(crate::integration::HealthChecked(
                snapshot.clone(),
            )))?;
        Ok(Some(snapshot))
    }

    /// Read the first store, or return `None` if no store or results are available.
    pub fn latest(&self) -> Result<Option<Snapshot>> {
        self.stores.first().map_or(Ok(None), |store| store.latest())
    }
}
