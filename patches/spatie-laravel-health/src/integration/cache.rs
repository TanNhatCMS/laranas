use crate::Result;
use laravel::cache::Repository;
use serde_json::Value;
use std::{future::Future, time::Duration};

/// A synchronous bridge to a Laravel cache repository.
///
/// Construct inside an application scope. Call its synchronous operations on a
/// blocking thread while the captured Tokio runtime is still alive.
pub struct Cache {
    repository: Repository,
    runtime: tokio::runtime::Handle,
    context: laravel::context::Context,
}

impl std::fmt::Debug for Cache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cache").finish_non_exhaustive()
    }
}

impl Cache {
    /// Capture the current application scope and runtime for a repository.
    ///
    /// # Errors
    /// Returns an error outside an application scope.
    ///
    /// # Panics
    /// Panics outside a Tokio runtime.
    pub fn new(repository: Repository) -> Result<Self> {
        Ok(Self {
            repository,
            runtime: tokio::runtime::Handle::current(),
            context: laravel::context::Context::current().ok_or_else(|| {
                crate::Error::Invalid("construct Cache inside a Laravel application scope".into())
            })?,
        })
    }

    pub(crate) fn wait<T>(&self, future: impl Future<Output = T>) -> T {
        self.runtime.block_on(self.context.clone().scope(future))
    }

    /// Open a named store in the same application scope.
    pub fn store(&self, name: &str) -> Result<Self> {
        let repository = self.wait(async { laravel::cache::manager().store(name) })?;
        Ok(Self {
            repository,
            runtime: self.runtime.clone(),
            context: self.context.clone(),
        })
    }

    /// Read a JSON value, returning `None` for missing or expired keys.
    pub fn get(&self, key: &str) -> Result<Option<Value>> {
        Ok(self.wait(self.repository.get(key))?)
    }

    /// Store a JSON value for the given time to live.
    pub fn put(&self, key: &str, value: Value, ttl: Duration) -> Result<()> {
        Ok(self.wait(self.repository.put(key, value, ttl))?)
    }

    /// Atomically store a value only if the key is absent; return whether it was stored.
    pub fn add(&self, key: &str, value: Value, ttl: Duration) -> Result<bool> {
        Ok(self.wait(self.repository.add(key, value, ttl))?)
    }

    /// Remove a key, succeeding even when it was absent.
    pub fn forget(&self, key: &str) -> Result<()> {
        self.wait(self.repository.forget(key))?;
        Ok(())
    }
}
