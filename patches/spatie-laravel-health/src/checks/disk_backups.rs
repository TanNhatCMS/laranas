use super::{BackupFile, BackupSource};
use crate::{Error, Result};
use futures_util::TryStreamExt;
use std::{path::Path, time::UNIX_EPOCH};

/// Backup files on any configured Laravel storage disk.
pub struct DiskBackups {
    disk: laravel::storage::Disk,
    directory: String,
    runtime: tokio::runtime::Handle,
    context: laravel::context::Context,
    pub modified_format: Option<String>,
    pub timezone: String,
}

impl DiskBackups {
    pub fn new(disk: &str, directory: impl Into<String>) -> Result<Self> {
        Ok(Self {
            disk: laravel::storage::disk(disk)?,
            directory: directory.into(),
            runtime: tokio::runtime::Handle::current(),
            context: laravel::context::Context::current().ok_or_else(|| {
                Error::Invalid("construct DiskBackups inside an application scope".into())
            })?,
            modified_format: None,
            timezone: "UTC".into(),
        })
    }
}

impl BackupSource for DiskBackups {
    fn files(&self) -> Result<Vec<BackupFile>> {
        self.runtime.block_on(self.context.clone().scope(async {
            let mut paths = self.disk.files(&self.directory);
            let mut files = vec![];
            while let Some(path) = paths.try_next().await? {
                let metadata = self.disk.metadata(&path).await?;
                let modified_at = if let Some(format) = &self.modified_format {
                    let stem = Path::new(&path)
                        .file_stem()
                        .and_then(|stem| stem.to_str())
                        .ok_or_else(|| Error::Invalid("backup filename is not UTF-8".into()))?;
                    let timezone = jiff::tz::TimeZone::get(&self.timezone)?;
                    let date = jiff::civil::DateTime::strptime(format, stem)
                        .and_then(|date| date.to_zoned_datetime(timezone))?;
                    u64::try_from(date.timestamp().as_second())?
                } else {
                    metadata
                        .last_modified
                        .ok_or_else(|| {
                            Error::Invalid(format!("backup {path} has no modification time"))
                        })?
                        .duration_since(UNIX_EPOCH)?
                        .as_secs()
                };
                files.push(BackupFile {
                    path,
                    size: metadata.size,
                    modified_at,
                });
            }
            Ok(files)
        }))
    }
}
