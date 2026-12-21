use crate::{Check, CheckResult, Context, Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{path::PathBuf, sync::Arc};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupFile {
    pub path: String,
    pub size: u64,
    pub modified_at: u64,
}
pub trait BackupSource: Send + Sync {
    fn files(&self) -> Result<Vec<BackupFile>>;
}

pub struct GlobBackups {
    pub pattern: String,
    /// strftime format, e.g. `%Y-%m-%d_%H-%M-%S`, rather than PHP's format tokens.
    pub modified_format: Option<String>,
    pub timezone: String,
}

impl GlobBackups {
    pub fn new(pattern: impl Into<String>) -> Self {
        Self {
            pattern: pattern.into(),
            modified_format: None,
            timezone: "UTC".into(),
        }
    }
}

impl BackupSource for GlobBackups {
    fn files(&self) -> Result<Vec<BackupFile>> {
        let timezone = jiff::tz::TimeZone::get(&self.timezone)?;
        let mut files = vec![];
        for entry in glob::glob(&self.pattern)? {
            let path = entry?;
            let metadata = path.metadata()?;
            if !metadata.is_file() {
                continue;
            }
            let modified_at = if let Some(format) = &self.modified_format {
                let filename = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .and_then(|s| s.split('.').next())
                    .ok_or_else(|| Error::Invalid("backup filename is not UTF-8".into()))?;
                let date = jiff::civil::DateTime::strptime(format, filename)
                    .and_then(|date| date.to_zoned_datetime(timezone.clone()))?;
                u64::try_from(date.timestamp().as_second())?
            } else {
                metadata
                    .modified()?
                    .duration_since(std::time::UNIX_EPOCH)?
                    .as_secs()
            };
            files.push(BackupFile {
                path: path.display().to_string(),
                size: metadata.len(),
                modified_at,
            });
        }
        Ok(files)
    }
}

pub struct DirectoryBackups(pub PathBuf);
impl BackupSource for DirectoryBackups {
    fn files(&self) -> Result<Vec<BackupFile>> {
        let mut files = vec![];
        for entry in std::fs::read_dir(&self.0)? {
            let entry = entry?;
            let meta = entry.metadata()?;
            if meta.is_file() {
                files.push(BackupFile {
                    path: entry.path().display().to_string(),
                    size: meta.len(),
                    modified_at: meta
                        .modified()?
                        .duration_since(std::time::UNIX_EPOCH)?
                        .as_secs(),
                });
            }
        }
        Ok(files)
    }
}
pub struct BackupsCheck {
    pub source: Arc<dyn BackupSource>,
    pub minimum_size_mb: u64,
    pub minimum_number: Option<usize>,
    pub maximum_number: Option<usize>,
    pub youngest_newer_than: Option<u64>,
    pub oldest_older_than: Option<u64>,
    pub only_check_size_on_first_and_last: bool,
}
impl BackupsCheck {
    pub fn new(source: Arc<dyn BackupSource>) -> Self {
        Self {
            source,
            minimum_size_mb: 0,
            minimum_number: None,
            maximum_number: None,
            youngest_newer_than: None,
            oldest_older_than: None,
            only_check_size_on_first_and_last: false,
        }
    }
}
impl Check for BackupsCheck {
    fn default_name(&self) -> &'static str {
        "Backups"
    }
    fn run(&self, _: &Context<'_>) -> Result<CheckResult> {
        let mut files = self.source.files()?;
        files.sort_by_key(|f| f.modified_at);
        let count = files.len();
        let result = CheckResult::make().meta(json!({
            "backup_count": count,
            "minimum_size": format!("{}MB", self.minimum_size_mb),
            "youngest_backup": files.last().map(|file| file.modified_at),
            "oldest_backup": files.first().map(|file| file.modified_at),
        }));
        let failure = if files.is_empty() {
            Some("No backups found")
        } else if self.minimum_number.is_some_and(|min| count < min) {
            Some("Not enough backups found")
        } else if self.maximum_number.is_some_and(|max| count > max) {
            Some("Too many backups found")
        } else if self
            .youngest_newer_than
            .is_some_and(|t| files.last().is_none_or(|f| f.modified_at <= t))
        {
            Some("The youngest backup was too old")
        } else if self
            .oldest_older_than
            .is_some_and(|t| files.first().is_none_or(|f| f.modified_at >= t))
        {
            Some("The oldest backup was too young")
        } else {
            let enough =
                |file: &BackupFile| file.size >= self.minimum_size_mb.saturating_mul(1024 * 1024);
            let has_large_backup = if self.only_check_size_on_first_and_last {
                files.first().into_iter().chain(files.last()).any(enough)
            } else {
                files.iter().any(enough)
            };
            if has_large_backup {
                None
            } else {
                Some("Backups are not large enough")
            }
        };
        Ok(if let Some(failure) = failure {
            result.failed(failure)
        } else {
            result
        })
    }
}
