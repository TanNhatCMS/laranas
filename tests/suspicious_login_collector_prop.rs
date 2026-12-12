//! Property 24: one combined activity entry per login event (Requirements 3.13, 3.14).
//!
//! Cases are drawn up front with a proptest `TestRunner` and looped inside one
//! rolled-back transaction (see `tests/support/mod.rs`). Each case creates its own
//! user and reads back only the `suspicious_login` rows caused by that user.

mod support;

use std::collections::BTreeMap;

use app::models::User;
use app::modules::suspicious_login::{LoginEvent, LoginEventCollector};
use app::services::activity_log::{ActivityFilter, ActivityLogService};
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};
use serde_json::{Value, json};
use spatie_suspicious_login::{Reason, RiskLevel};

const CASES: u32 = 40;
const ACTION: &str = "suspicious_login";

/// Risk score, level index and reasons of a detected event.
type Detected = (u32, u8, Vec<(String, u32)>);

#[derive(Debug, Clone)]
struct Attempt {
    id: String,
    /// `None` = the event was not raised.
    detected: Option<Detected>,
    blocked: bool,
    blocked_first: bool,
}

fn attempt() -> impl Strategy<Value = Attempt> {
    let detected = (
        0u32..=100,
        0u8..3,
        prop::collection::vec(("[a-z_]{1,12}", 0u32..=100), 0..4),
    );
    // Every combination of the two events, including none.
    (
        "[a-f0-9]{8,24}",
        prop::option::of(detected),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(|(id, detected, blocked, blocked_first)| Attempt {
            id,
            detected,
            blocked,
            blocked_first,
        })
}

fn cases() -> Vec<Vec<Attempt>> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = prop::collection::vec(attempt(), 1..5);
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn level(n: u8) -> (RiskLevel, &'static str) {
    match n {
        0 => (RiskLevel::Low, "low"),
        1 => (RiskLevel::Medium, "medium"),
        _ => (RiskLevel::High, "high"),
    }
}

/// Events of one attempt, in raised order; the reason text names an IP on purpose.
fn events(attempt: &Attempt, user_id: u64) -> Vec<LoginEvent> {
    let detected = attempt
        .detected
        .as_ref()
        .map(|(score, lvl, reasons)| LoginEvent::Detected {
            user_id: Some(user_id),
            risk_score: *score,
            risk_level: level(*lvl).0,
            reasons: reasons
                .iter()
                .map(|(check, score)| Reason {
                    check: check.clone(),
                    score: *score,
                    reason: "new IP 203.0.113.5 fingerprint abc".to_string(),
                })
                .collect(),
        });
    let blocked = attempt
        .blocked
        .then_some(LoginEvent::Blocked { user_id: Some(user_id) });
    let mut list: Vec<LoginEvent> = Vec::new();
    if attempt.blocked_first {
        list.extend(blocked);
        list.extend(detected);
    } else {
        list.extend(detected);
        list.extend(blocked);
    }
    list
}

fn expected_properties(attempt: &Attempt, id: &str) -> Value {
    let detected = attempt.detected.as_ref().map_or(Value::Null, |(score, lvl, reasons)| {
        json!({
            "risk_score": score,
            "risk_level": level(*lvl).1,
            "reasons": reasons.iter().map(|(c, s)| json!({ "check": c, "score": s })).collect::<Vec<_>>(),
        })
    });
    json!({ "attempt_id": id, "detected": detected, "blocked": attempt.blocked })
}

/// Whether any object in `value` has `key`; a generated check *named* "ip" is a value, not a key.
fn has_key(value: &Value, key: &str) -> bool {
    match value {
        Value::Object(map) => map.contains_key(key) || map.values().any(|v| has_key(v, key)),
        Value::Array(items) => items.iter().any(|v| has_key(v, key)),
        _ => false,
    }
}

// Feature: spatie-rust-libs-integration, Property 24: One combined activity entry per login event
// **Validates: Requirements 3.13, 3.14**
#[laravel::test]
async fn one_combined_entry_per_attempt_with_events(_app: Application) -> laravel::Result<()> {
    let cases = cases();
    for (index, attempts) in cases.iter().enumerate() {
        let user = User::factory().create().await?;
        let collector = LoginEventCollector::global();

        // Unique ids per case; two attempts may not share an id.
        let mut ids = BTreeMap::new();
        for (n, a) in attempts.iter().enumerate() {
            ids.insert(format!("{}-{index}-{n}", a.id), a);
        }
        for (id, a) in &ids {
            for event in events(a, user.id) {
                collector.add(id, event);
            }
        }
        for id in ids.keys() {
            collector.flush(id).await;
        }
        // A second flush writes nothing more.
        for id in ids.keys() {
            collector.flush(id).await;
        }

        let filter = ActivityFilter {
            actor_id: Some(user.id),
            action: Some(ACTION.to_string()),
            ..ActivityFilter::default()
        };
        let entries = ActivityLogService::query(&filter, 1, 200).await?.entries;

        let raised = ids.values().filter(|a| a.detected.is_some() || a.blocked).count();
        assert_eq!(entries.len(), raised, "case {index}: entry count, {attempts:?}");

        for (id, a) in &ids {
            let found: Vec<_> = entries
                .iter()
                .filter(|e| e.properties.as_ref().and_then(|p| p["attempt_id"].as_str()) == Some(id.as_str()))
                .collect();
            if a.detected.is_none() && !a.blocked {
                assert!(found.is_empty(), "case {index}: entry for attempt without events {id}");
                continue;
            }
            assert_eq!(found.len(), 1, "case {index}: entries for {id}: {a:?}");
            let entry = found[0];
            assert_eq!(
                entry.properties.as_ref(),
                Some(&expected_properties(a, id)),
                "case {index}: {id}"
            );
            assert_eq!(
                entry.subject_id.as_deref(),
                Some(user.id.to_string().as_str()),
                "case {index}"
            );
            let rendered = entry.properties.as_ref().expect("properties").to_string();
            assert!(!rendered.contains("203.0.113.5"), "case {index}: IP leaked");
            assert!(!rendered.contains("fingerprint"), "case {index}: fingerprint leaked");
            assert!(
                !has_key(entry.properties.as_ref().expect("properties"), "ip"),
                "case {index}: ip key"
            );
        }
    }
    Ok(())
}
