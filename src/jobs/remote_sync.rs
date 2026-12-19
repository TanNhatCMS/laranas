//! Pushes cached writes to remote disks (`services::remote_disk`). Queued after each write and run
//! every minute by the schedule, so rows waiting on a backoff still get picked up.
use laravel::queue::{Queueable, job};

use crate::services::remote_disk;

#[derive(Queueable)]
pub struct RemoteSyncJob;

#[job(unique_for = 10.minutes())]
impl RemoteSyncJob {
    pub async fn handle(self) -> laravel::Result<()> {
        let report = remote_disk::sync_due().await?;
        if report.pushed + report.deleted + report.failed > 0 {
            tracing::info!(
                pushed = report.pushed,
                deleted = report.deleted,
                failed = report.failed,
                "remote sync finished"
            );
        }
        Ok(())
    }
}

impl RemoteSyncJob {
    /// Queue a sync without failing the write that asked for it: the schedule retries anyway.
    pub async fn queue() {
        if let Err(err) = Self::dispatch(Self).await {
            tracing::warn!(error = %err, "cannot queue remote sync job");
        }
    }
}
