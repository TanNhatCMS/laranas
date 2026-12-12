use app::services::file_requests::*;
use laravel::time::Timestamp;

#[test]
fn quota_is_checked_before_expiry() {
    assert_eq!(decide(true, true), UploadDecision::OverQuota);
    assert_eq!(decide(true, false), UploadDecision::OverQuota);
    assert_eq!(decide(false, true), UploadDecision::Expired);
    assert_eq!(decide(false, false), UploadDecision::Allow);
}

#[test]
fn expiry_boundary() {
    let now = Timestamp::from_second(1_800_000_000).unwrap();
    let past = Timestamp::from_second(now.as_second() - 1).unwrap();
    let future = Timestamp::from_second(now.as_second() + 1).unwrap();
    assert!(!is_expired(None, now));
    assert!(is_expired(Some(now), now));
    assert!(is_expired(Some(past), now));
    assert!(!is_expired(Some(future), now));
}
