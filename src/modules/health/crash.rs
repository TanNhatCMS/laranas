use laravel::event::{Event, listener};
use spatie_health::integration::{Cache, HealthChecked, SystemClock, blocking};
use spatie_health::{CheckResult, Context, Health, Snapshot, Status};

/// The library sends nothing for a crashed check: its message is empty and the
/// notification filter only keeps `Failed`. After a run, crashed results are sent
/// as failed ones through the library's own `Notifications`, so they share its
/// throttle key. A run that also has a failed check was already notified (and
/// opened the window), so nothing more is sent.
#[listener]
pub async fn notify_crashed_checks(event: Event<HealthChecked>) -> laravel::Result<()> {
    let snapshot = event.0.clone();
    if snapshot.contains_status(Status::Failed) || !snapshot.contains_status(Status::Crashed) {
        return Ok(());
    }
    blocking(move || {
        let crashed = Snapshot {
            finished_at: snapshot.finished_at,
            check_results: snapshot
                .check_results
                .into_iter()
                .filter(|result| result.status == Status::Crashed)
                .map(crashed_as_failed)
                .collect(),
        };
        let health = Health::configured()?;
        let cache = Cache::new(laravel::cache::manager().default_store()?)?;
        let config = laravel::config();
        let context = Context {
            config: &config,
            cache: &cache,
            clock: &SystemClock,
        };
        health.notifications.send(&context, &crashed)
    })
    .await
}

fn crashed_as_failed(result: CheckResult) -> CheckResult {
    let message = format!("{} crashed before it could finish", result.label);
    CheckResult {
        status: Status::Failed,
        notification_message: message,
        ..result
    }
}
