use app::services::drive_views::*;
use laravel::time::Timestamp;

fn ts(secs: i64) -> Timestamp {
    Timestamp::from_second(secs).unwrap()
}

#[test]
fn days_remaining_counts_down_over_the_window() {
    let at = 1_800_000_000;
    assert_eq!(days_remaining(ts(at), ts(at)), 30);
    assert_eq!(days_remaining(ts(at), ts(at + SECONDS_PER_DAY)), 29);
    assert_eq!(days_remaining(ts(at), ts(at + 29 * SECONDS_PER_DAY + 1)), 1);
    assert_eq!(days_remaining(ts(at), ts(at + 30 * SECONDS_PER_DAY)), 0);
    assert_eq!(days_remaining(ts(at), ts(at + 90 * SECONDS_PER_DAY)), 0);
}
