//! Unit tests for the `url_signing` module (Req 7.2, 7.5).

use app::modules::url_signing::config::KeyTooShort;
use app::modules::url_signing::{SigningKey, UrlSigning, UrlSigningError};

const APP_URL: &str = "https://nas.example.test";
const NOW: i64 = 1_800_000_000;

fn service(now: i64) -> UrlSigning {
    let key: SigningKey = "k".repeat(40).parse().expect("40-char key");
    UrlSigning::new(&key, APP_URL).expect("signer").with_clock(move || now)
}

#[test]
fn key_of_31_characters_is_refused() {
    assert_eq!("k".repeat(31).parse::<SigningKey>(), Err(KeyTooShort));
}

#[test]
fn empty_key_is_refused() {
    assert_eq!("".parse::<SigningKey>(), Err(KeyTooShort));
}

#[test]
fn key_of_32_characters_is_accepted() {
    assert!("k".repeat(32).parse::<SigningKey>().is_ok());
}

#[test]
fn key_debug_output_never_shows_the_secret() {
    let key: SigningKey = "s3cret".repeat(6).parse().expect("key");
    assert!(!format!("{key:?}").contains("s3cret"));
}

#[test]
fn service_uses_sha256_signer_only() {
    let source = include_str!("../src/modules/url_signing/service.rs");
    assert!(source.contains("Sha256UrlSigner"));
    assert!(!source.contains("Md5UrlSigner"));
    let config = include_str!("../src/modules/url_signing/config.rs");
    assert!(!config.contains("Md5UrlSigner"));
}

#[test]
fn signed_url_validates_and_keeps_its_base() {
    let signing = service(NOW);
    let signed = signing
        .sign(&format!("{APP_URL}/security/logins?attempt=42"), 3600)
        .expect("signed");
    assert!(signed.starts_with(&format!("{APP_URL}/security/logins?attempt=42")));
    assert_ne!(signed, format!("{APP_URL}/security/logins?attempt=42"));
    assert!(signing.validate(&signed));
}

#[test]
fn unsigned_url_does_not_validate() {
    assert!(!service(NOW).validate(&format!("{APP_URL}/security/logins?attempt=42")));
}

#[test]
fn changed_attempt_id_invalidates_the_signature() {
    let signing = service(NOW);
    let signed = signing
        .sign(&format!("{APP_URL}/security/logins?attempt=42"), 3600)
        .expect("signed");
    assert!(!signing.validate(&signed.replace("attempt=42", "attempt=43")));
}

#[test]
fn url_is_invalid_after_expiry_and_valid_before() {
    let signed = service(NOW)
        .sign(&format!("{APP_URL}/security/logins?attempt=7"), 60)
        .expect("signed");
    assert!(service(NOW + 60).validate(&signed));
    assert!(!service(NOW + 61).validate(&signed));
}

#[test]
fn different_key_does_not_validate() {
    let signed = service(NOW).sign(&format!("{APP_URL}/a"), 60).expect("signed");
    let other: SigningKey = "z".repeat(40).parse().expect("key");
    let other = UrlSigning::new(&other, APP_URL).expect("signer").with_clock(|| NOW);
    assert!(!other.validate(&signed));
}

#[test]
fn fragment_and_foreign_origin_are_rejected() {
    let signing = service(NOW);
    assert!(matches!(
        signing.sign(&format!("{APP_URL}/a#x"), 60),
        Err(UrlSigningError::Fragment)
    ));
    assert!(matches!(
        signing.sign("https://evil.test/a", 60),
        Err(UrlSigningError::ForeignOrigin)
    ));
}
