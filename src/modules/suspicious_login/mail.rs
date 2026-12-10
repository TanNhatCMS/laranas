use laravel::mail::{Mailable, Message};
use spatie_suspicious_login::{LoginAttempt, WarningMail};

use super::config::SuspiciousLoginSettings;
use crate::modules::url_signing::{UrlSigning, UrlSigningConfig};

/// Warning mail with an expiring link to the login review page (F25).
#[derive(Debug)]
pub struct ReviewMail {
    pub attempt: LoginAttempt,
}

impl WarningMail for ReviewMail {
    fn for_attempt(attempt: LoginAttempt) -> Self {
        Self { attempt }
    }
}

/// Signs `{APP_URL}/security/logins?attempt={attempt_id}`.
/// On failure the error is logged without the URL and the mail goes out without a link.
pub fn review_link(signing: &UrlSigning, attempt_id: &str, lifetime_seconds: i64) -> Option<String> {
    let app = laravel::config();
    let app_url = app.section::<UrlSigningConfig>().app_url.trim_end_matches('/');
    let url = format!("{app_url}/security/logins?attempt={attempt_id}");
    match signing.sign(&url, lifetime_seconds) {
        Ok(signed) => Some(signed),
        Err(error) => {
            tracing::warn!(%error, "suspicious login review link not signed; mail sent without it");
            None
        }
    }
}

/// `Mailable::build` is synchronous and cannot await the container, so the signer is built from its config.
fn signing() -> Option<UrlSigning> {
    let app = laravel::config();
    let config = app.section::<UrlSigningConfig>();
    match UrlSigning::new(&config.key, &config.app_url) {
        Ok(signing) => Some(signing),
        Err(error) => {
            tracing::warn!(%error, "url signer unavailable; suspicious login mail sent without review link");
            None
        }
    }
}

impl Mailable for ReviewMail {
    fn build(&self) -> laravel::Result<Message> {
        let attempt = &self.attempt;
        let place = attempt.location.as_ref().map_or_else(
            || "Unknown".into(),
            |l| match &l.city {
                Some(city) => format!("{city}, {}", l.country),
                None => l.country.clone(),
            },
        );
        let time = laravel::time::Timestamp::from_second(attempt.created_at)?;
        let reasons = attempt
            .reasons
            .iter()
            .map(|r| r.reason.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let lifetime = laravel::config()
            .section::<SuspiciousLoginSettings>()
            .review_link_lifetime();
        let link = signing().and_then(|signing| review_link(&signing, &attempt.id, lifetime));
        let review = link.map_or_else(String::new, |url| format!("\nReview this login: {url}\n"));

        // Plain text cannot interpret untrusted user-agent or custom-reason markup.
        Ok(Message::new()
            .subject(format!(
                "Suspicious login to your {} account",
                laravel::config().app.name
            ))
            .text(format!(
                "We noticed a suspicious login to your account.\n\
                 Time: {time}\n\
                 IP address: {ip}\n\
                 Location: {place}\n\
                 Device: {device}\n\
                 {reasons}\n{review}\
                 If this wasn't you, change your password right away.",
                ip = attempt.context.ip,
                device = attempt.context.user_agent.as_deref().unwrap_or("Unknown"),
            )))
    }
}
