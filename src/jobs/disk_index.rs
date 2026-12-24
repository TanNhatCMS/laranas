use laravel::queue::{Queueable, job};

use crate::services::disk_index;

/// Register the files already on a Storage_Disk. Safe to run again: known files are skipped.
#[derive(Queueable)]
pub struct DiskIndexJob {
    pub index_id: u64,
}

// A NAS can hold many files; the default timeout (60 seconds) would cut the run short.
#[job(timeout = 12.hours())]
impl DiskIndexJob {
    pub async fn handle(self) -> laravel::Result<()> {
        let index_id = self.index_id;
        // Its own task: with the sync queue the job would otherwise nest in the request's stack.
        laravel::task::spawn(async move { Box::pin(disk_index::run(index_id)).await })
            .await
            .map_err(|err| laravel::Error::msg(format!("disk index task panicked: {err}")))?
    }

    async fn failed(self, error: &laravel::Error) {
        if let Err(err) = disk_index::fail(self.index_id, &error.to_string()).await {
            tracing::error!(index_id = self.index_id, error = %err, "cannot mark disk index as failed");
        }
    }
}
