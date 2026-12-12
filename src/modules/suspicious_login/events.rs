use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use laravel::event::{Event, listener};
use serde_json::{Value, json};
use spatie_suspicious_login::{
    LoginAttempt, LoginAttemptRecorded, Reason, RiskLevel, SuspiciousLoginBlocked, SuspiciousLoginDetected,
};

use crate::services::activity_log::{ActivityLogService, SUBJECT_TYPE_USER};

pub const ACTION_SUSPICIOUS_LOGIN: &str = "suspicious_login";
/// Request context key that carries the id of the attempt just recorded.
pub const ATTEMPT_CONTEXT_KEY: &str = "suspicious_login.attempt_id";

/// What one library event contributes to the combined activity entry.
#[derive(Debug, Clone, PartialEq)]
pub enum LoginEvent {
    Detected {
        user_id: Option<u64>,
        risk_score: u32,
        risk_level: RiskLevel,
        reasons: Vec<Reason>,
    },
    Blocked {
        user_id: Option<u64>,
    },
}

impl LoginEvent {
    pub fn detected(attempt: &LoginAttempt) -> Self {
        Self::Detected {
            user_id: user_id_of(attempt),
            risk_score: attempt.risk_score.unwrap_or(0),
            risk_level: attempt.risk_level.unwrap_or(RiskLevel::Low),
            reasons: attempt.reasons.clone(),
        }
    }

    pub fn blocked(attempt: &LoginAttempt) -> Self {
        Self::Blocked {
            user_id: user_id_of(attempt),
        }
    }

    fn user_id(&self) -> Option<u64> {
        match self {
            Self::Detected { user_id, .. } | Self::Blocked { user_id } => *user_id,
        }
    }
}

/// The attempt stores the account key JSON-encoded.
fn user_id_of(attempt: &LoginAttempt) -> Option<u64> {
    attempt
        .user_id
        .as_deref()
        .and_then(|raw| serde_json::from_str(raw).ok())
}

fn risk_level_name(level: RiskLevel) -> &'static str {
    match level {
        RiskLevel::Low => "low",
        RiskLevel::Medium => "medium",
        RiskLevel::High => "high",
    }
}

/// Collects the events of one login attempt and writes one activity entry (F27).
/// Entries are keyed by the attempt's uuid, so concurrent requests never meet;
/// `flush` removes what it wrote.
#[derive(Debug, Default)]
pub struct LoginEventCollector {
    pending: Mutex<HashMap<String, Vec<LoginEvent>>>,
}

impl LoginEventCollector {
    pub fn global() -> &'static Self {
        static COLLECTOR: OnceLock<LoginEventCollector> = OnceLock::new();
        COLLECTOR.get_or_init(Self::default)
    }

    pub fn add(&self, attempt_id: &str, event: LoginEvent) {
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .entry(attempt_id.to_owned())
            .or_default()
            .push(event);
    }

    /// Writes at most one entry. Nothing collected for `attempt_id`: nothing written.
    pub async fn flush(&self, attempt_id: &str) {
        let events = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(attempt_id)
            .unwrap_or_default();
        let Some(properties) = combine(attempt_id, &events) else {
            return;
        };
        let Some(user_id) = events.iter().find_map(LoginEvent::user_id) else {
            tracing::warn!("suspicious login entry skipped: attempt has no numeric account id");
            return;
        };
        ActivityLogService::record_subject(
            Some(user_id),
            ACTION_SUSPICIOUS_LOGIN,
            SUBJECT_TYPE_USER,
            user_id,
            Some(properties),
        )
        .await;
    }
}

/// `None` when there is nothing to record. Never contains an IP or a fingerprint;
/// reasons carry the check name and score only, because their text can name an IP.
fn combine(attempt_id: &str, events: &[LoginEvent]) -> Option<Value> {
    if events.is_empty() {
        return None;
    }
    let mut detected = Value::Null;
    let mut blocked = false;
    for event in events {
        match event {
            LoginEvent::Detected {
                risk_score,
                risk_level,
                reasons,
                ..
            } => {
                detected = json!({
                    "risk_score": risk_score,
                    "risk_level": risk_level_name(*risk_level),
                    "reasons": reasons
                        .iter()
                        .map(|reason| json!({ "check": reason.check, "score": reason.score }))
                        .collect::<Vec<_>>(),
                });
            }
            LoginEvent::Blocked { .. } => blocked = true,
        }
    }
    Some(json!({ "attempt_id": attempt_id, "detected": detected, "blocked": blocked }))
}

/// Lets `authenticate` learn the id of the attempt that the library created.
#[listener]
pub async fn remember_attempt(event: Event<LoginAttemptRecorded>) {
    laravel::context::add_hidden(ATTEMPT_CONTEXT_KEY, event.0.id.clone());
}

#[listener]
pub async fn collect_detected(event: Event<SuspiciousLoginDetected>) {
    LoginEventCollector::global().add(&event.0.id, LoginEvent::detected(&event.0));
}

#[listener]
pub async fn collect_blocked(event: Event<SuspiciousLoginBlocked>) {
    LoginEventCollector::global().add(&event.0.id, LoginEvent::blocked(&event.0));
}
