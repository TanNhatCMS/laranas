use app::services::disk_usage::*;

#[test]
fn classify_boundaries() {
    assert_eq!(classify(100, 4), UsageLevel::Red);
    assert_eq!(classify(100, 5), UsageLevel::Yellow);
    assert_eq!(classify(100, 9), UsageLevel::Yellow);
    assert_eq!(classify(100, 10), UsageLevel::Ok);
    assert_eq!(classify(100, 100), UsageLevel::Ok);
    assert_eq!(classify(0, 0), UsageLevel::Ok);
    assert_eq!(classify(1000, 0), UsageLevel::Red);
}

#[test]
fn classify_large_values_do_not_overflow() {
    assert_eq!(classify(u64::MAX, u64::MAX / 100), UsageLevel::Red);
    assert_eq!(classify(u64::MAX, u64::MAX), UsageLevel::Ok);
    assert_eq!(classify(100, 500), UsageLevel::Ok);
}

#[test]
fn parses_smartctl_json() {
    let raw = br#"{"smart_status":{"passed":true},"temperature":{"current":34},
        "ata_smart_attributes":{"table":[{"id":5,"raw":{"value":2}}]}}"#;
    assert_eq!(
        parse_smart(raw),
        Some(SmartInfo {
            passed: Some(true),
            temperature_celsius: Some(34),
            reallocated_sectors: Some(2)
        })
    );
    assert_eq!(parse_smart(b"{}"), None);
    assert_eq!(parse_smart(b"not json"), None);
}
