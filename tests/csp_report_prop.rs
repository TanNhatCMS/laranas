//! Property 29: The report receiver never echoes input and enforces its size limit.
//!
//! **Validates: Requirements 14.21, 14.22, 14.23, 14.25, 14.26, 14.27**
//!
//! Generated bodies (legacy and Reporting API reports, invalid JSON, random bytes with
//! control characters, padded bodies around the 16 KiB limit) are posted with generated
//! content types. A test `tracing` subscriber records every event of each request.

use std::sync::{Arc, Mutex};

use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};
use serde_json::{Value, json};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

const CASES: u32 = 150;
const LIMIT: usize = 16 * 1024;
/// Appears only in bodies that are not valid JSON: it must never reach the log.
const INVALID_MARKER: &str = "RAWMARKER-7f3a91c2";
/// Appears only in keys the receiver does not log: it must never reach the log.
const EXTRA_MARKER: &str = "EXTRAMARKER-5d0be4aa";
const ALLOWED_FIELDS: [&str; 5] = [
    "message",
    "blocked_uri",
    "violated_directive",
    "effective_directive",
    "document_uri",
];

#[derive(Debug, Clone)]
enum Body {
    Legacy(Vec<String>),
    Reporting(Vec<(bool, Vec<String>)>),
    Invalid(Vec<u8>),
    Random(Vec<u8>),
    Padded(usize),
}

#[derive(Debug, Clone)]
struct Case {
    body: Body,
    content_type: Option<&'static str>,
}

fn text() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-z:/.]{0,40}",
        proptest::collection::vec(any::<char>(), 0..80).prop_map(|c| c.into_iter().collect()),
        "[ -~\\u{0}-\\u{1f}\\u{7f}\\u{85}]{0,60}",
        (201usize..600).prop_map(|n| "x".repeat(n)),
        (150usize..260).prop_map(|n| format!("a\n\r\t{}\u{0}b", "é".repeat(n))),
    ]
}

fn fields() -> impl Strategy<Value = Vec<String>> {
    proptest::collection::vec(text(), 4..=4)
}

fn body() -> impl Strategy<Value = Body> {
    prop_oneof![
        fields().prop_map(Body::Legacy),
        proptest::collection::vec((prop::bool::weighted(0.8), fields()), 0..=14).prop_map(Body::Reporting),
        proptest::collection::vec(any::<u8>(), 0..2048).prop_map(Body::Invalid),
        proptest::collection::vec(any::<u8>(), 0..20 * 1024).prop_map(Body::Random),
        prop_oneof![
            0usize..20 * 1024,
            Just(LIMIT - 1),
            Just(LIMIT),
            Just(LIMIT + 1),
            Just(LIMIT + 2)
        ]
        .prop_map(Body::Padded),
    ]
}

fn content_type() -> impl Strategy<Value = Option<&'static str>> {
    prop_oneof![
        3 => Just(Some("application/csp-report")),
        3 => Just(Some("application/reports+json")),
        2 => Just(Some("application/reports+json; charset=utf-8")),
        1 => Just(Some("application/csp-report;charset=UTF-8")),
        1 => Just(Some("APPLICATION/CSP-REPORT")),
        1 => Just(Some("application/json")),
        1 => Just(Some("text/plain")),
        1 => Just(Some("application/x-www-form-urlencoded")),
        1 => Just(Some("application/csp-report-extra")),
        1 => Just(Some("")),
        1 => Just(None),
    ]
}

fn cases() -> Vec<Case> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = (body(), content_type()).prop_map(|(body, content_type)| Case { body, content_type });
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn encode(body: &Body) -> Vec<u8> {
    match body {
        Body::Legacy(f) => json!({
            "csp-report": {
                "blocked-uri": f[0], "violated-directive": f[1],
                "effective-directive": f[2], "document-uri": f[3],
                EXTRA_MARKER: { "nested": [[[EXTRA_MARKER]]] },
            }
        })
        .to_string()
        .into_bytes(),
        Body::Reporting(items) => Value::Array(
            items
                .iter()
                .map(|(violation, f)| {
                    json!({
                        "type": if *violation { "csp-violation" } else { EXTRA_MARKER },
                        "body": {
                            "blockedURL": f[0], "violatedDirective": f[1],
                            "effectiveDirective": f[2], "documentURL": f[3],
                            "sample": EXTRA_MARKER,
                        }
                    })
                })
                .collect(),
        )
        .to_string()
        .into_bytes(),
        // A leading `@` makes the body invalid JSON whatever follows.
        Body::Invalid(bytes) => [b"@", INVALID_MARKER.as_bytes(), &[0x00, 0x07, 0x1b], bytes.as_slice()].concat(),
        Body::Random(bytes) => bytes.clone(),
        Body::Padded(size) => {
            let head = format!("{{\"csp-report\":{{\"blocked-uri\":\"https://e.test\",\"{EXTRA_MARKER}\":\"");
            let tail = "\"}}";
            let pad = size.saturating_sub(head.len() + tail.len());
            format!("{head}{}{tail}", "p".repeat(pad)).into_bytes()
        }
    }
}

fn is_invalid_json(body: &Body) -> bool {
    matches!(body, Body::Invalid(_))
}

#[derive(Default)]
struct Fields(Vec<(String, String)>);

type LoggedEvent = (Level, String, Vec<(String, String)>);

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        let mut text = format!("{value:?}");
        // `%value` reaches the visitor through Debug of a Display wrapper (no quotes);
        // a message argument is plain too.
        if field.name() == "message" {
            text = text.trim_matches('"').to_string();
        }
        self.0.push((field.name().to_string(), text));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.0.push((field.name().to_string(), value.to_string()));
    }
}

#[derive(Clone, Default)]
struct Collector(Arc<Mutex<Vec<LoggedEvent>>>);

impl Subscriber for Collector {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let mut visitor = Fields::default();
        event.record(&mut visitor);
        self.0.lock().unwrap().push((
            *event.metadata().level(),
            event.metadata().target().to_string(),
            visitor.0,
        ));
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}

fn check(case: &Case, status: u16, response_body: &str, events: &[LoggedEvent]) -> Result<(), String> {
    let bytes = encode(&case.body);
    let accepted = matches!(
        case.content_type
            .map(|t| t.split(';').next().unwrap().trim().to_ascii_lowercase())
            .as_deref(),
        Some("application/csp-report" | "application/reports+json")
    );
    let expected = if !accepted {
        415
    } else if bytes.len() > LIMIT {
        413
    } else {
        204
    };
    if status != expected {
        return Err(format!("status {status}, expected {expected} (len {})", bytes.len()));
    }
    if !response_body.is_empty() {
        return Err(format!("non-empty response body {response_body:?}"));
    }

    let mut warns = 0;
    for (level, target, fields) in events {
        if *level == Level::WARN && target == "csp" {
            warns += 1;
        }
        for (name, value) in fields {
            if value.contains(INVALID_MARKER) && is_invalid_json(&case.body) {
                return Err(format!("raw marker logged in {name}: {value:?}"));
            }
            if value.contains(EXTRA_MARKER) {
                return Err(format!("unlogged key content logged in {name}: {value:?}"));
            }
            if target == "csp" {
                if !ALLOWED_FIELDS.contains(&name.as_str()) {
                    return Err(format!("unexpected logged field {name}"));
                }
                if value.chars().any(char::is_control) {
                    return Err(format!("control character in {name}: {value:?}"));
                }
                if name != "message" && value.chars().count() > 200 {
                    return Err(format!("{name} has {} chars", value.chars().count()));
                }
            }
        }
    }
    if warns > 10 {
        return Err(format!("{warns} warn lines for one request"));
    }
    if expected != 204 && events.iter().any(|(_, target, _)| target == "csp") {
        return Err("a rejected request wrote a csp log line".to_string());
    }
    if matches!(case.body, Body::Invalid(_) | Body::Padded(_)) && warns > 1 {
        return Err("body without reports logged several lines".to_string());
    }
    Ok(())
}

/// The property sends far more than 30 requests from one IP.
fn application() -> Application {
    app::testing::configure()
        .with_envs([("CSP_REPORT_RATE_LIMIT_PER_MINUTE", "1000000")])
        .create()
}

// Feature: spatie-rust-libs-integration, Property 29: The report receiver never echoes input and enforces its size limit
#[laravel::test(app = application)]
async fn report_receiver_never_echoes_input_and_enforces_its_size_limit(app: Application) -> laravel::Result<()> {
    let collector = Collector::default();
    let _guard = tracing::subscriber::set_default(collector.clone());

    let mut failures = Vec::new();
    let mut logged_any = false;
    for (n, case) in cases().iter().enumerate() {
        collector.0.lock().unwrap().clear();
        let mut request = app.post("/csp-report");
        if let Some(content_type) = case.content_type {
            request = request.header("content-type", content_type);
        }
        let response = request.body(encode(&case.body)).await;
        let status = response.status().as_u16();
        let events = collector.0.lock().unwrap().clone();
        logged_any |= events.iter().any(|(_, target, _)| target == "csp");
        if let Err(message) = check(case, status, &response.text(), &events) {
            let shown: String = format!("{:?}", case.body).chars().take(60).collect();
            failures.push(format!("case {n} ({:?} / {shown}): {message}", case.content_type));
        }
    }
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert!(logged_any, "no csp log line was captured; the subscriber sees nothing");
    Ok(())
}
