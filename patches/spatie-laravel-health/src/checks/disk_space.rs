use crate::{Check, CheckResult, Context, Error, Result};
use serde_json::json;
use std::path::PathBuf;

/// Monitor the used percentage of the filesystem containing a path.
#[must_use]
pub struct UsedDiskSpaceCheck {
    pub filesystem_name: PathBuf,
    pub warning_threshold: u8,
    pub error_threshold: u8,
}
impl Default for UsedDiskSpaceCheck {
    fn default() -> Self {
        Self {
            filesystem_name: ".".into(),
            warning_threshold: 70,
            error_threshold: 90,
        }
    }
}
impl UsedDiskSpaceCheck {
    pub fn new() -> Self {
        Self::default()
    }

    /// Select a path on the filesystem to inspect. Defaults to the current directory.
    pub fn filesystem_name(mut self, path: impl Into<PathBuf>) -> Self {
        self.filesystem_name = path.into();
        self
    }

    /// Warn above this percentage. Defaults to 70.
    pub fn warn_when_used_space_is_above_percentage(mut self, percentage: u8) -> Self {
        self.warning_threshold = percentage;
        self
    }

    /// Fail above this percentage. Defaults to 90 and takes precedence over warnings.
    pub fn fail_when_used_space_is_above_percentage(mut self, percentage: u8) -> Self {
        self.error_threshold = percentage;
        self
    }
}
impl Check for UsedDiskSpaceCheck {
    fn default_name(&self) -> &'static str {
        "UsedDiskSpace"
    }
    fn run(&self, _: &Context<'_>) -> Result<CheckResult> {
        let total = fs2::total_space(&self.filesystem_name)?;
        let free = fs2::available_space(&self.filesystem_name)?;
        if total == 0 {
            return Err(Error::Invalid("filesystem reports zero capacity".into()));
        }
        let percentage = ((total.saturating_sub(free)) as f64 / total as f64 * 100.0).ceil() as u8;
        let result = CheckResult::make()
            .meta(json!({"disk_space_used_percentage":percentage}))
            .short_summary(format!("{percentage}%"));
        Ok(if percentage > self.error_threshold {
            result.failed(format!("The disk is almost full ({percentage}% used)"))
        } else if percentage > self.warning_threshold {
            result.warning(format!("The disk is almost full ({percentage}% used)"))
        } else {
            result
        })
    }
}
