//! History stored through native Laravel models. Applications can supply their own model.
use crate::{Result, Snapshot, integration::Cache, stores::ResultStore};
use laravel::{
    db::{self, Builder, col},
    model::{Model, model},
};
use std::{future::Future, marker::PhantomData, time::Duration};

#[model(table = "health_history")]
pub struct HealthHistory {
    pub id: i64,
    pub finished_at: i64,
    pub snapshot: String,
}

/// The history model owns insertion, so custom columns, hooks and connections are honored.
/// Models must expose `id` and `finished_at` columns for ordering and retention.
pub trait HistoryModel: Model {
    fn query() -> Builder<Self>;
    fn store(snapshot: &Snapshot) -> impl Future<Output = laravel::Result<()>> + Send;
    fn snapshot(&self) -> Result<Snapshot>;
}

impl HistoryModel for HealthHistory {
    fn query() -> Builder<Self> {
        Self::query()
    }
    async fn store(snapshot: &Snapshot) -> laravel::Result<()> {
        Self::create()
            .finished_at(i64::try_from(snapshot.finished_at)?)
            .snapshot(serde_json::to_string(snapshot)?)
            .await?;
        Ok(())
    }
    fn snapshot(&self) -> Result<Snapshot> {
        Ok(serde_json::from_str(&self.snapshot)?)
    }
}

pub struct ModelStore<M: HistoryModel = HealthHistory> {
    bridge: Cache,
    pub keep_history: Duration,
    model: PhantomData<M>,
}

impl<M: HistoryModel> ModelStore<M> {
    /// Register your model's migration and run `migrate` before using the store.
    pub fn new(keep_history: Duration) -> Result<Self> {
        Ok(Self {
            bridge: Cache::new(laravel::cache::manager().default_store()?)?,
            keep_history,
            model: PhantomData,
        })
    }

    /// Read an inclusive timestamp range, oldest first, with database pagination.
    ///
    /// # Errors
    /// Returns [`crate::Error::Integer`] if either bound exceeds `i64::MAX`, or
    /// an error from the database or snapshot decoder.
    pub fn history(
        &self,
        from: u64,
        until: u64,
        offset: usize,
        limit: usize,
    ) -> Result<Vec<Snapshot>> {
        let from = i64::try_from(from)?;
        let until = i64::try_from(until)?;
        self.bridge.wait(async {
            M::query()
                .filter(col("finished_at").ge(from) & col("finished_at").le(until))
                .order_by("finished_at")
                .order_by("id")
                .offset(offset as u64)
                .limit(limit as u64)
                .get()
                .await?
                .iter()
                .map(HistoryModel::snapshot)
                .collect()
        })
    }
}

impl<M: HistoryModel> ResultStore for ModelStore<M> {
    fn save(&mut self, snapshot: &Snapshot) -> Result<()> {
        let cutoff = i64::try_from(
            snapshot
                .finished_at
                .saturating_sub(self.keep_history.as_secs()),
        )?;
        self.bridge.wait(async {
            let database = match M::META.connection {
                Some(name) => db::connection(name)?,
                None => db::default_connection()?,
            };
            database
                .transaction(async |_| {
                    M::store(snapshot).await?;
                    M::query()
                        .filter(col("finished_at").lt(cutoff))
                        .delete()
                        .await?;
                    Ok(())
                })
                .await?;
            Ok(())
        })
    }

    fn latest(&self) -> Result<Option<Snapshot>> {
        self.bridge.wait(async {
            M::query()
                .order_by(col("finished_at").desc())
                .order_by(col("id").desc())
                .first()
                .await?
                .as_ref()
                .map(HistoryModel::snapshot)
                .transpose()
        })
    }
}
