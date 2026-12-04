//! Property test for `QuotaService` size parsing (Req 8.7).

use std::fmt::Debug;
use std::sync::{Arc, Mutex};

use app::services::quota::parse_size;
use proptest::prelude::*;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

/// Minimal subscriber that records (level, all field values as text) per event.
#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Vec<(Level, String)>>>);

struct Fields(String);

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.0.push_str(&format!("{}={:?} ", field.name(), value));
    }
}

impl Subscriber for Capture {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn event(&self, event: &Event<'_>) {
        let mut fields = Fields(String::new());
        event.record(&mut fields);
        self.0.lock().unwrap().push((*event.metadata().level(), fields.0));
    }
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}

fn run(file_id: u64, raw: &str) -> (i64, Vec<(Level, String)>) {
    let capture = Capture::default();
    let value = tracing::subscriber::with_default(capture.clone(), || parse_size(file_id, raw));
    let events = capture.0.lock().unwrap().clone();
    (value, events)
}

/// Strings that do not parse as a non-negative integer.
fn unparseable() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        "[a-zA-Z ]{1,12}",
        "-[0-9]{1,12}",
        "[0-9]{1,6}[a-zA-Z.+ -][0-9a-zA-Z]{0,6}",
        "[+ ][0-9]{1,6}",
        "[1-9][0-9]{19,29}", // overflows i64
        "\\PC{1,12}".prop_filter("must not be digits only", |s| {
            s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit())
        }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(100))]

    // Feature: laranas-drive-parity, Property 20: Unparseable size strings are treated as zero, with a warning
    // **Validates: Requirements 8.7**
    #[test]
    fn unparseable_size_is_zero_with_warning_containing_file_id(
        file_id in 1u64..i64::MAX as u64,
        raw in unparseable(),
    ) {
        let (value, events) = run(file_id, &raw);
        prop_assert_eq!(value, 0);
        let id = file_id.to_string();
        prop_assert!(
            events.iter().any(|(level, text)| *level == Level::WARN && text.contains(&id)),
            "no WARN containing file id {} in {:?}", id, events
        );
    }

    // Complement: valid values are returned unchanged and without a warning.
    #[test]
    fn valid_size_parses_without_warning(file_id in 1u64..i64::MAX as u64, n in 0i64..=i64::MAX) {
        let (value, events) = run(file_id, &n.to_string());
        prop_assert_eq!(value, n);
        prop_assert!(events.is_empty());
    }
}
