use app::services::trash_purge::*;
use laravel::time::Timestamp;

struct FixedClock(Timestamp);
impl Clock for FixedClock {
    fn now(&self) -> Timestamp {
        self.0
    }
}

fn ts(seconds: i64) -> Timestamp {
    Timestamp::from_second(seconds).unwrap()
}

const DAY: i64 = 86_400;

#[test]
fn expiry_is_strictly_older_than_thirty_days() {
    let now = ts(100 * DAY);
    let clock = FixedClock(now);
    assert!(is_expired(ts(100 * DAY - 30 * DAY - 1), clock.now()));
    assert!(!is_expired(ts(100 * DAY - 30 * DAY), clock.now()));
    assert!(!is_expired(ts(100 * DAY - 29 * DAY), clock.now()));
    assert!(!is_expired(ts(100 * DAY), clock.now()));
}

#[tokio::test]
async fn one_failure_does_not_stop_the_batch() {
    let (ok, failed) = purge_each("file", &[1, 2, 3], |id| async move {
        if id == 2 {
            Err(laravel::Error::msg("boom"))
        } else {
            Ok(())
        }
    })
    .await;
    assert_eq!(ok, vec![1, 3]);
    assert_eq!(failed, vec![2]);
}
