//! Property test: a single item's purge failure does not stop the batch
//! (Requirement 9.7).
//!
//! Drives the real `purge_each` loop used by `TrashPurger::run` with a purge
//! closure that fails for exactly one id. No database or storage is needed. A
//! minimal `tracing` subscriber captures the emitted events so the test can
//! check that the failure is logged with the failing item's id and error.

use std::sync::{Arc, Mutex};

use app::services::trash_purge::purge_each;
use proptest::prelude::*;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

#[derive(Debug, Default, Clone)]
struct Captured {
    level: Option<Level>,
    item_id: Option<u64>,
    error: String,
}

#[derive(Default)]
struct FieldVisitor(Captured);

impl Visit for FieldVisitor {
    fn record_i64(&mut self, field: &Field, value: i64) {
        if field.name() == "item_id" {
            self.0.item_id = u64::try_from(value).ok();
        }
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        if field.name() == "item_id" {
            self.0.item_id = Some(value);
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "error" {
            self.0.error = format!("{value:?}");
        }
    }
}

#[derive(Clone, Default)]
struct Collector(Arc<Mutex<Vec<Captured>>>);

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
        let mut visitor = FieldVisitor::default();
        event.record(&mut visitor);
        visitor.0.level = Some(*event.metadata().level());
        self.0.lock().unwrap().push(visitor.0);
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}

/// A batch of distinct ids plus the position of the one id whose purge fails
/// and the error text it fails with.
fn batch() -> impl Strategy<Value = (Vec<u64>, usize, String)> {
    proptest::collection::btree_set(1u64..=10_000, 1..=20)
        .prop_map(|set| set.into_iter().collect::<Vec<_>>())
        .prop_shuffle()
        .prop_flat_map(|ids| {
            let len = ids.len();
            (Just(ids), 0..len, "[a-z]{4,12}")
        })
}

// Feature: laranas-drive-parity, Property 27: A single item's purge failure does not stop the batch
proptest! {
    #![proptest_config(ProptestConfig { cases: 100, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn single_purge_failure_does_not_stop_the_batch((ids, fail_at, reason) in batch()) {
        let failing = ids[fail_at];
        let attempted = Arc::new(Mutex::new(Vec::new()));
        let collector = Collector::default();

        let (ok, failed) = {
            let attempted = attempted.clone();
            let reason = reason.clone();
            let _guard = tracing::subscriber::set_default(collector.clone());
            tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap()
                .block_on(purge_each("file", &ids, move |id| {
                    let attempted = attempted.clone();
                    let reason = reason.clone();
                    async move {
                        attempted.lock().unwrap().push(id);
                        if id == failing {
                            Err(laravel::Error::msg(reason))
                        } else {
                            Ok(())
                        }
                    }
                }))
        };

        // Every item in the batch was attempted, in order, including those after the failure.
        prop_assert_eq!(&*attempted.lock().unwrap(), &ids);

        // Every other item was purged; only the failing one is reported as failed.
        let expected_ok: Vec<u64> = ids.iter().copied().filter(|id| *id != failing).collect();
        prop_assert_eq!(ok, expected_ok);
        prop_assert_eq!(failed, vec![failing]);

        // The failure was logged once, at error level, with the item id and the error.
        let events = collector.0.lock().unwrap();
        let errors: Vec<&Captured> = events.iter().filter(|e| e.level == Some(Level::ERROR)).collect();
        prop_assert_eq!(errors.len(), 1);
        prop_assert_eq!(errors[0].item_id, Some(failing));
        prop_assert!(errors[0].error.contains(&reason), "error not logged: {:?}", errors[0]);
    }
}
