use std::fmt;

use laravel::auth::Auth;
use laravel::config::Config;
use laravel::container::Inject;
use laravel::db::Builder;
use laravel::hash::Password;
use laravel::http::{Middleware, Next, Request, Response};
use laravel::model::model;
use laravel::rate_limit::{self, Limit, TooManyAttempts};
use laravel::schedule::Schedule;
use laravel::validation::InvalidInput;
use spatie_suspicious_login::{
    AttemptModel, Config as LibraryConfig, CookieFingerprinter, DeviceCookie, LoginAttempt, LoginUser, SuspiciousLogin,
};

use super::config::SuspiciousLoginSettings;
use super::events::{ATTEMPT_CONTEXT_KEY, LoginEventCollector};
use super::mail::ReviewMail;
use crate::models::User;

/// Longest login identifier handed to the monitor (it ends up in the history table).
pub const MAX_IDENTIFIER_CHARS: usize = 255;

/// The history model with the two extra columns of F11.
#[model(table = "suspicious_login_attempts")]
pub struct LoginAttemptRow {
    pub id: String,
    pub user_type: String,
    pub user_id: Option<String>,
    pub identifier: Option<String>,
    pub successful: bool,
    pub blocked: bool,
    pub observed_at: i64,
    pub data: String,
    pub ip_address: Option<String>,
    pub risk_score: Option<i32>,
}

impl AttemptModel for LoginAttemptRow {
    async fn insert_attempt(attempt: &LoginAttempt) -> laravel::Result<Self> {
        Self::create()
            .id(&attempt.id)
            .user_type(&attempt.user_type)
            .user_id(attempt.user_id.clone())
            .identifier(attempt.identifier.clone())
            .successful(attempt.successful)
            .blocked(attempt.blocked)
            .observed_at(attempt.created_at)
            .data(serde_json::to_string(attempt)?)
            .ip_address(Some(attempt.context.ip.to_string()))
            .risk_score(attempt.risk_score.and_then(|score| i32::try_from(score).ok()))
            .await
    }

    async fn mark_blocked(&mut self) -> laravel::Result<()> {
        self.update().blocked(true).await?;
        Ok(())
    }

    fn attempts_query() -> Builder<Self> {
        Self::query()
    }

    fn attempt(&self) -> laravel::Result<LoginAttempt> {
        let mut attempt: LoginAttempt = serde_json::from_str(&self.data)?;
        attempt.blocked = self.blocked;
        Ok(attempt)
    }
}

pub type Monitor = SuspiciousLogin<LoginAttemptRow, CookieFingerprinter, ReviewMail>;

/// F8: `User` has no email column, so only email-shaped usernames receive warnings.
impl LoginUser for User {
    fn suspicious_login_email(&self) -> Option<&str> {
        looks_like_email(&self.username).then_some(self.username.as_str())
    }
}

pub fn looks_like_email(value: &str) -> bool {
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !value.chars().any(char::is_whitespace)
        && !domain.contains('@')
        && domain.split('.').count() >= 2
        && domain.split('.').all(|part| !part.is_empty())
}

/// F6: returned (with status 403) when the policy blocked the login.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoginBlocked;

impl fmt::Display for LoginBlocked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("login blocked as suspicious")
    }
}

impl std::error::Error for LoginBlocked {}

/// Why `authenticate` did not return a user.
#[derive(Debug)]
pub enum LoginFailure {
    /// Wrong username or password (the existing 401).
    Rejected,
    /// Policy blocked the login (403).
    Blocked,
    /// Too many failed attempts for this identifier and IP (429).
    TooManyAttempts(TooManyAttempts),
    /// laravel-rust (>= 0.6) throttled the password check itself: five attempts per minute for
    /// each login and client network, which the library's `attempt` cannot raise (429).
    Throttled,
    /// Anything else (500).
    Other(laravel::Error),
}

impl From<laravel::Error> for LoginFailure {
    fn from(error: laravel::Error) -> Self {
        if error.is::<LoginBlocked>() {
            Self::Blocked
        } else if error.is::<InvalidInput>() && error.status() == 429 {
            Self::Throttled
        } else if error.is::<InvalidInput>() {
            Self::Rejected
        } else {
            Self::Other(error)
        }
    }
}

/// Drops control characters, trims, cuts to `MAX_IDENTIFIER_CHARS` and trims the end again.
/// Control characters go first so that whitespace they separated cannot survive at the edges.
pub fn bounded_identifier(identifier: &str) -> String {
    let cleaned: String = identifier.chars().filter(|c| !c.is_control()).collect();
    let cut: String = cleaned.trim().chars().take(MAX_IDENTIFIER_CHARS).collect();
    cut.trim_end().to_owned()
}

/// `DeviceCookie` that does nothing (one warning) while the provider is not registered.
#[derive(Debug, Clone, Copy)]
pub struct GuardedDeviceCookie;

impl Middleware for GuardedDeviceCookie {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        if !provider_registered() {
            crate::modules::warn_missing_provider("suspicious_login");
            return Ok(next.run(request).await);
        }
        DeviceCookie.handle(request, next).await
    }
}

pub fn device_cookie() -> GuardedDeviceCookie {
    GuardedDeviceCookie
}

/// True when the suspicious-login provider has installed its configuration.
pub(crate) fn provider_registered() -> bool {
    laravel::config().get::<LibraryConfig>().is_some()
}

/// Registers the daily prune with the library's default retention.
pub fn schedule(schedule: &mut Schedule, config: &Config) {
    if config.get::<LibraryConfig>().is_none() {
        crate::modules::warn_missing_provider("suspicious_login");
        return;
    }
    schedule
        .call(|monitor: Inject<Monitor>| async move {
            monitor.prune().await?;
            Ok::<_, laravel::Error>(())
        })
        .name("suspicious-login:prune")
        .daily();
}

/// Rate limit, monitored login, one activity entry (F10, F27).
/// The caller still issues tokens and answers the request.
pub async fn authenticate(
    monitor: &Monitor,
    auth: &Auth<User>,
    request: &Request,
    identifier: &str,
    password: &str,
    remember: bool,
) -> Result<User, LoginFailure> {
    let identifier = bounded_identifier(identifier);
    // Nothing usable to monitor: reject before the monitor records an attempt or a rate-limit key exists.
    if identifier.is_empty() {
        return Err(LoginFailure::Rejected);
    }
    let limit = Limit::per_minute(laravel::config().section::<SuspiciousLoginSettings>().max_failed());
    let key = format!("login:{}|{}", identifier.to_lowercase(), request.ip_network());
    rate_limit::check(&key, limit)
        .await?
        .map_err(LoginFailure::TooManyAttempts)?;

    laravel::context::forget_hidden(ATTEMPT_CONTEXT_KEY);
    let outcome = monitor
        .attempt(auth, request, &identifier, &Password::from(password), remember)
        .await;
    // Both library events are dispatched (and awaited) inside `attempt`.
    if let Some(attempt_id) = laravel::context::get_hidden::<String>(ATTEMPT_CONTEXT_KEY) {
        LoginEventCollector::global().flush(&attempt_id).await;
    }

    match outcome {
        Ok(user) => {
            rate_limit::clear(&key).await?;
            Ok(user)
        }
        Err(error) => {
            let failure = LoginFailure::from(error);
            if matches!(failure, LoginFailure::Rejected) {
                rate_limit::hit(&key, limit).await?;
            }
            Err(failure)
        }
    }
}
