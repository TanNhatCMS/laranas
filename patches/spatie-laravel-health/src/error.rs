/// Failures while configuring checks, using framework services or delivering results.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Invalid probe configuration or an unexpected diagnostic response.
    #[error("invalid configuration: {0}")]
    Invalid(String),
    /// A check name was empty or contained only whitespace.
    #[error("check names must not be empty")]
    EmptyCheckName,
    /// A name was already registered, including within the same batch.
    #[error("duplicate check name: {0}")]
    DuplicateCheckName(String),
    /// A fake targeted an unregistered name.
    #[error("check {0} is not registered")]
    UnknownCheck(String),
    /// Cron expressions must contain minute, hour, day, month and weekday fields.
    #[error("cron requires five fields")]
    CronFieldCount,
    /// A cron expression could not be parsed or evaluated.
    #[error(transparent)]
    Cron(#[from] croner::errors::CronError),
    /// A timezone, timestamp or date format was invalid.
    #[error(transparent)]
    Date(#[from] jiff::Error),
    /// A timestamp or diagnostic count could not fit its target integer type.
    #[error(transparent)]
    Integer(#[from] std::num::TryFromIntError),
    /// A file's modification time preceded the Unix epoch.
    #[error(transparent)]
    SystemTime(#[from] std::time::SystemTimeError),
    /// A backup glob pattern was invalid.
    #[error(transparent)]
    GlobPattern(#[from] glob::PatternError),
    /// Traversing a backup glob failed.
    #[error(transparent)]
    Glob(#[from] glob::GlobError),
    /// A native Laravel service failed.
    #[error("{0}")]
    Framework(laravel::Error),
    /// Reading or writing a file failed.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// A stored result or service response was not valid JSON.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    /// An HTTP request failed.
    #[error(transparent)]
    Http(#[from] reqwest::Error),
    /// A custom notification transport failed.
    #[error("notification delivery: {0}")]
    Delivery(String),
    /// Building an SMTP message failed.
    #[cfg(feature = "service-clients")]
    #[error(transparent)]
    MailMessage(#[from] lettre::error::Error),
    /// Sending an SMTP message failed.
    #[cfg(feature = "service-clients")]
    #[error("SMTP delivery failed: {0}")]
    Smtp(#[from] lettre::transport::smtp::Error),
}

/// The result of a health package operation.
pub type Result<T> = std::result::Result<T, Error>;

// Laravel's reportable error does not implement std::error::Error.
impl From<laravel::Error> for Error {
    fn from(error: laravel::Error) -> Self {
        Self::Framework(error)
    }
}
