//! Property test for `UrlSigning::sign` rejections (Req 7.3, 7.4, 7.6).

use app::modules::url_signing::{SigningKey, UrlSigning, UrlSigningError};
use proptest::prelude::*;

const APP_URL: &str = "https://nas.example.test";
const NOW: i64 = 1_800_000_000;

fn signing() -> UrlSigning {
    let key: SigningKey = "k".repeat(32).parse().expect("32-char key");
    UrlSigning::new(&key, APP_URL).expect("signer").with_clock(|| NOW)
}

fn path() -> impl Strategy<Value = String> {
    "(/[a-z0-9]{1,8}){0,3}"
}

fn query() -> impl Strategy<Value = String> {
    prop_oneof![Just(String::new()), "\\?[a-z]{1,6}=[a-z0-9]{1,6}"]
}

fn fragment() -> impl Strategy<Value = String> {
    "#[a-z0-9]{0,8}"
}

fn foreign_origin() -> impl Strategy<Value = String> {
    prop_oneof![
        "https://[a-z]{3,10}\\.test",
        Just("http://nas.example.test".to_string()),
        Just("https://nas.example.test.evil.test".to_string()),
        Just("https://nas.example.test:8443".to_string()),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(100))]

    // Feature: spatie-rust-libs-integration, Property 15: URL signing rejects past expirations, foreign origins, and fragments
    // **Validates: Requirements 7.3, 7.4, 7.6**
    #[test]
    fn past_expiration_is_rejected(p in path(), q in query(), seconds in i64::MIN..0) {
        let result = signing().sign(&format!("{APP_URL}{p}{q}"), seconds);
        prop_assert!(matches!(result, Err(UrlSigningError::Signer(_))), "{:?}", result);
    }

    // **Validates: Requirements 7.3**
    #[test]
    fn foreign_origin_is_rejected(
        origin in foreign_origin(), p in path(), q in query(), seconds in 0i64..1_000_000,
    ) {
        let result = signing().sign(&format!("{origin}{p}{q}"), seconds);
        prop_assert!(matches!(result, Err(UrlSigningError::ForeignOrigin)), "{:?}", result);
    }

    // **Validates: Requirements 7.6**
    #[test]
    fn fragment_is_rejected(p in path(), q in query(), f in fragment(), seconds in 0i64..1_000_000) {
        let result = signing().sign(&format!("{APP_URL}{p}{q}{f}"), seconds);
        prop_assert!(matches!(result, Err(UrlSigningError::Fragment)), "{:?}", result);
    }

    // Complement: same origin, no fragment, non-negative lifetime succeeds.
    #[test]
    fn valid_combination_is_signed(p in path(), q in query(), seconds in 0i64..1_000_000) {
        let result = signing().sign(&format!("{APP_URL}{p}{q}"), seconds);
        prop_assert!(result.is_ok(), "{:?}", result);
    }
}
