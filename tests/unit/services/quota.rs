use app::services::quota::*;

#[test]
fn parse_size_accepts_digits_only() {
    assert_eq!(parse_size(1, "0"), 0);
    assert_eq!(parse_size(1, "12345"), 12345);
    for bad in ["", "abc", "-5", "1.5", " 7", "+7", "99999999999999999999"] {
        assert_eq!(parse_size(1, bad), 0, "{bad:?}");
    }
}

#[test]
fn would_exceed_boundaries() {
    assert!(!would_exceed(90, 100, 10));
    assert!(would_exceed(90, 100, 11));
}
