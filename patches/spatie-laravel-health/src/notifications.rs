use crate::{Context, Result, Snapshot, Status};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};

pub trait NotificationChannel: Send + Sync {
    fn name(&self) -> &str;
    fn send(&self, application: &str, results: &Snapshot) -> Result<()>;
}

pub struct Notifications {
    pub enabled: bool,
    pub only_on_failure: bool,
    pub throttle: Duration,
    pub throttle_key: String,
    pub application: String,
    pub channels: Vec<Box<dyn NotificationChannel>>,
}

impl Default for Notifications {
    fn default() -> Self {
        Self {
            enabled: true,
            only_on_failure: false,
            throttle: Duration::from_secs(3600),
            throttle_key: "health:notification:".into(),
            application: "Application".into(),
            channels: vec![],
        }
    }
}

impl Notifications {
    pub fn send(&self, context: &Context<'_>, snapshot: &Snapshot) -> Result<()> {
        if !self.enabled {
            return Ok(());
        }
        let selected = Snapshot {
            finished_at: snapshot.finished_at,
            check_results: snapshot
                .check_results
                .iter()
                .filter(|r| {
                    !r.notification_message.is_empty()
                        && (!self.only_on_failure || r.status == Status::Failed)
                })
                .cloned()
                .collect(),
        };
        if selected.check_results.is_empty() {
            return Ok(());
        }
        for channel in &self.channels {
            let key = format!("{}{}", self.throttle_key, channel.name());
            if !self.throttle.is_zero()
                && !context
                    .cache
                    .add(&key, json!(context.now()), self.throttle)?
            {
                continue;
            }
            if let Err(error) = channel.send(&self.application, &selected) {
                if !self.throttle.is_zero() {
                    context.cache.forget(&key)?;
                }
                return Err(error);
            }
        }
        Ok(())
    }
}

pub trait Mailer: Send + Sync {
    fn send(&self, from: &str, to: &[String], subject: &str, text: &str) -> Result<()>;
}

/// Sends through Laravel's notification mail channel and configured mail transport.
pub struct LaravelMailer;

struct MailRecipient(String);
impl laravel::notification::ReceivesMail for MailRecipient {
    fn mail_address(&self) -> Option<laravel::mail::Address> {
        Some(laravel::mail::Address::new(&self.0))
    }
}

struct HealthMail {
    from: String,
    subject: String,
    text: String,
}
impl laravel::notification::Notification<MailRecipient> for HealthMail {
    type Channels = laravel::notification::Mail;
}
impl laravel::notification::ToMail<MailRecipient> for HealthMail {
    fn mail(&self, _: &MailRecipient) -> laravel::Result<impl laravel::mail::Mailable> {
        let config = laravel::config();
        let mut from = laravel::mail::Address::new(&self.from);
        if let Some(name) = config
            .get::<crate::config::HealthConfig>()
            .and_then(|config| config.mail_from_name.as_ref())
        {
            from = from.with_name(name);
        }
        Ok(laravel::mail::Message::new()
            .from(from)
            .subject(&self.subject)
            .text(self.text.clone()))
    }
}
impl Mailer for LaravelMailer {
    fn send(&self, from: &str, to: &[String], subject: &str, text: &str) -> Result<()> {
        if to.is_empty() {
            return Err(crate::Error::Invalid("no notification recipients".into()));
        }
        tokio::runtime::Handle::current().block_on(async {
            for address in to {
                laravel::notification::to(&MailRecipient(address.clone()))
                    .send(HealthMail {
                        from: from.into(),
                        subject: subject.into(),
                        text: text.into(),
                    })
                    .await?;
            }
            Ok(())
        })
    }
}

pub struct MailChannel {
    pub mailer: Arc<dyn Mailer>,
    pub from: String,
    pub to: Vec<String>,
}

impl NotificationChannel for MailChannel {
    fn name(&self) -> &str {
        "mail"
    }
    fn send(&self, application: &str, results: &Snapshot) -> Result<()> {
        let text = results
            .check_results
            .iter()
            .map(|r| format!("{}: {}\n{}", r.label, r.summary(), r.notification_message))
            .collect::<Vec<_>>()
            .join("\n\n");
        self.mailer.send(
            &self.from,
            &self.to,
            &format!("{application} health check results"),
            &text,
        )
    }
}

#[derive(Clone, Copy)]
pub enum WebhookKind {
    Slack,
    Teams,
}

#[derive(Clone, Default)]
pub struct SlackOptions {
    pub channel: Option<String>,
    pub username: Option<String>,
    pub icon: Option<String>,
}

pub struct WebhookChannel {
    pub kind: WebhookKind,
    pub url: String,
    pub client: laravel::http::client::Client,
    pub slack: SlackOptions,
}

impl WebhookChannel {
    pub fn new(kind: WebhookKind, url: impl Into<String>) -> Self {
        Self {
            kind,
            url: url.into(),
            client: laravel::http::client::Client::new().configure_transport(|transport| {
                transport.retry(laravel::http::client::reqwest::retry::never())
            }),
            slack: SlackOptions::default(),
        }
    }

    pub fn payload(&self, application: &str, results: &Snapshot) -> Value {
        let heading = format!("{application} health check results");
        match self.kind {
            WebhookKind::Slack => {
                let mut payload = json!({ "text": heading, "attachments": results.check_results.iter().map(|r| json!({"title": r.label, "text": r.notification_message, "color": r.status.slack_color()})).collect::<Vec<_>>() });
                for (key, value) in [
                    ("channel", &self.slack.channel),
                    ("username", &self.slack.username),
                ] {
                    if let Some(value) = value {
                        payload[key] = json!(value);
                    }
                }
                if let Some(icon) = &self.slack.icon {
                    payload[if icon.starts_with(':') {
                        "icon_emoji"
                    } else {
                        "icon_url"
                    }] = json!(icon);
                }
                payload
            }
            WebhookKind::Teams => {
                let mut body = vec![
                    json!({"type": "TextBlock", "text": heading, "weight": "Bolder", "size": "Medium", "wrap": true}),
                ];
                body.extend(results.check_results.iter().map(|r| json!({"type":"Container", "separator":true, "items":[
                    {"type":"TextBlock", "text":format!("{}: {}",r.label,r.summary()), "weight":"Bolder", "color":r.status.teams_color(), "wrap":true},
                    {"type":"TextBlock", "text":r.notification_message, "wrap":true, "spacing":"Small"}
                ]})));
                json!({"type":"message", "attachments":[{"contentType":"application/vnd.microsoft.card.adaptive", "contentUrl":null, "content":{
                    "$schema":"http://adaptivecards.io/schemas/adaptive-card.json", "type":"AdaptiveCard", "version":"1.4", "msteams":{"width":"Full"}, "body":body
                }}]})
            }
        }
    }
}

impl NotificationChannel for WebhookChannel {
    fn name(&self) -> &str {
        match self.kind {
            WebhookKind::Slack => "slack",
            WebhookKind::Teams => "teams",
        }
    }
    fn send(&self, application: &str, results: &Snapshot) -> Result<()> {
        let context = laravel::context::Context::current().ok_or_else(|| {
            crate::Error::Invalid("send webhooks inside a Laravel application scope".into())
        })?;
        let response = tokio::runtime::Handle::current()
            .block_on(
                context.scope(
                    self.client
                        .post(&self.url)
                        .timeout(Duration::from_secs(10))
                        .json(self.payload(application, results))
                        .stream(),
                ),
            )
            .map_err(laravel::Error::from)?;
        if response.failed() {
            return Err(crate::Error::Delivery(format!(
                "webhook returned HTTP {}",
                response.status()
            )));
        }
        Ok(())
    }
}
