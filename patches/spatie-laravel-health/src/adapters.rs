//! Optional transports for services without a matching framework operation.
use crate::{Error, Result, checks::Broadcaster, integration::Clock, notifications::Mailer};
use hmac::{Hmac, KeyInit, Mac};
use serde_json::Value;
use sha2::Sha256;
use std::{collections::BTreeMap, sync::Arc, time::Duration};

pub struct SmtpMailer(pub lettre::SmtpTransport);
impl Mailer for SmtpMailer {
    fn send(&self, from: &str, to: &[String], subject: &str, text: &str) -> Result<()> {
        use lettre::Transport;
        let mut message = lettre::Message::builder()
            .from(
                from.parse()
                    .map_err(|_| Error::Invalid("invalid sender address".into()))?,
            )
            .subject(subject);
        if to.is_empty() {
            return Err(Error::Invalid("no notification recipients".into()));
        }
        for recipient in to {
            message = message.to(recipient
                .parse()
                .map_err(|_| Error::Invalid("invalid recipient address".into()))?);
        }
        let message = message.body(text.to_owned())?;
        self.0.send(&message)?;
        Ok(())
    }
}

pub struct ReverbConnection {
    pub origin: String,
    pub app_id: String,
    pub key: String,
    pub secret: String,
}
pub struct ReverbClient {
    pub connections: BTreeMap<String, ReverbConnection>,
    pub clock: Arc<dyn Clock>,
    pub client: reqwest::blocking::Client,
}
impl Broadcaster for ReverbClient {
    fn channels(&self, connection: &str, timeout: Duration) -> Result<Value> {
        let config = self
            .connections
            .get(connection)
            .ok_or_else(|| Error::Invalid("broadcast connection not registered".into()))?;
        if config.app_id.is_empty()
            || !config
                .app_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            || config.key.is_empty()
            || config.secret.is_empty()
        {
            return Err(Error::Invalid(
                "broadcast credentials are not configured".into(),
            ));
        }
        let path = format!("/apps/{}/channels", config.app_id);
        let mut url =
            reqwest::Url::parse(&config.origin).map_err(|e| Error::Invalid(e.to_string()))?;
        url.set_path(&path);
        url.set_query(None);
        url.query_pairs_mut()
            .append_pair("auth_key", &config.key)
            .append_pair("auth_timestamp", &self.clock.now().as_secs().to_string())
            .append_pair("auth_version", "1.0");
        let canonical = format!("GET\n{path}\n{}", url.query().expect("query set"));
        let mut mac = Hmac::<Sha256>::new_from_slice(config.secret.as_bytes())
            .expect("HMAC accepts all key lengths");
        mac.update(canonical.as_bytes());
        let signature = mac
            .finalize()
            .into_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        url.query_pairs_mut()
            .append_pair("auth_signature", &signature);
        Ok(self
            .client
            .get(url)
            .timeout(timeout)
            .send()?
            .error_for_status()?
            .json()?)
    }
}
