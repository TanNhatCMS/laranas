//! Check outcomes and completed runs.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The outcome of a check, including checks the runner could not execute.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// The check passed.
    Ok,
    /// The check needs attention but has not failed.
    Warning,
    /// The check detected a problem.
    Failed,
    /// The probe returned an error before completing.
    Crashed,
    /// The schedule or conditions prevented execution.
    Skipped,
}

impl Status {
    /// The lowercase status used in stored results and HTTP responses.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Warning => "warning",
            Self::Failed => "failed",
            Self::Crashed => "crashed",
            Self::Skipped => "skipped",
        }
    }

    pub(crate) fn slack_color(self) -> &'static str {
        match self {
            Self::Ok => "#2EB67D",
            Self::Warning => "#ECB22E",
            Self::Failed | Self::Crashed => "#E01E5A",
            Self::Skipped => "",
        }
    }

    pub(crate) fn teams_color(self) -> &'static str {
        match self {
            Self::Ok => "Good",
            Self::Warning => "Warning",
            Self::Failed | Self::Crashed => "Attention",
            Self::Skipped => "Default",
        }
    }
}

/// A probe's result. The runner fills in its registered name and label.
#[must_use]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckResult {
    /// Unique registered check name.
    pub name: String,
    /// Human-readable registered label.
    pub label: String,
    /// Message sent through configured notification channels when nonempty.
    pub notification_message: String,
    /// Short display summary, falling back to the status when empty.
    pub short_summary: String,
    /// Check outcome.
    pub status: Status,
    /// Additional probe data stored with the result.
    pub meta: Value,
}

impl Default for CheckResult {
    fn default() -> Self {
        Self::make()
    }
}

impl CheckResult {
    /// An OK result without a notification message or summary.
    pub fn make() -> Self {
        Self {
            name: String::new(),
            label: String::new(),
            notification_message: String::new(),
            short_summary: String::new(),
            status: Status::Ok,
            meta: json!({}),
        }
    }

    /// Mark the result OK and set its notification message.
    pub fn ok(mut self, message: impl Into<String>) -> Self {
        self.status = Status::Ok;
        self.notification_message = message.into();
        self
    }

    /// Mark the result as a warning and set its notification message.
    pub fn warning(mut self, message: impl Into<String>) -> Self {
        self.status = Status::Warning;
        self.notification_message = message.into();
        self
    }

    /// Mark the result as failed and set its notification message.
    pub fn failed(mut self, message: impl Into<String>) -> Self {
        self.status = Status::Failed;
        self.notification_message = message.into();
        self
    }

    /// Set the short display summary.
    pub fn short_summary(mut self, summary: impl Into<String>) -> Self {
        self.short_summary = summary.into();
        self
    }

    /// Replace the additional probe data.
    pub fn meta(mut self, meta: Value) -> Self {
        self.meta = meta;
        self
    }

    /// The explicit summary, or the lowercase status when none was provided.
    pub fn summary(&self) -> &str {
        if self.short_summary.is_empty() {
            self.status.as_str()
        } else {
            &self.short_summary
        }
    }
}

/// Results of one completed run, in registration order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// Completion time in seconds since the Unix epoch.
    pub finished_at: u64,
    /// Finalized check results.
    pub check_results: Vec<CheckResult>,
}

impl Snapshot {
    /// Whether every result is OK, optionally accepting skipped checks.
    pub fn all_checks_ok(&self, treat_skipped_as_failure: bool) -> bool {
        self.check_results.iter().all(|result| {
            result.status == Status::Ok
                || (!treat_skipped_as_failure && result.status == Status::Skipped)
        })
    }

    /// Whether any check has the given status.
    pub fn contains_status(&self, status: Status) -> bool {
        self.check_results
            .iter()
            .any(|result| result.status == status)
    }

    /// Whether the CLI's failure option should produce a nonzero exit code.
    pub fn command_failed(&self) -> bool {
        self.check_results.iter().any(|result| {
            matches!(
                result.status,
                Status::Warning | Status::Failed | Status::Crashed
            )
        })
    }
}
