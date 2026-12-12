//! Suspicious login detection around the login handler.
mod config;
pub mod events;
pub mod handlers;
pub mod mail;
pub mod routes;
pub mod service;

use spatie_suspicious_login::CookieFingerprinter;
use spatie_suspicious_login::service_provider_with;

pub use config::{SuspiciousLoginSettings, configure};
pub use events::{LoginEvent, LoginEventCollector};
pub use service::{
    GuardedDeviceCookie, LoginAttemptRow, LoginBlocked, LoginFailure, Monitor, authenticate, bounded_identifier,
    device_cookie, schedule,
};

pub fn provider() -> impl laravel::foundation::ServiceProvider {
    service_provider_with::<LoginAttemptRow, CookieFingerprinter, mail::ReviewMail>(CookieFingerprinter)
}
