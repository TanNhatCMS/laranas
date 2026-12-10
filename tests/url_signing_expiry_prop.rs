//! Property test for `UrlSigning::validate` expiry boundary and tampering (Req 7.14).

use app::modules::url_signing::{SigningKey, UrlSigning};
use proptest::prelude::*;

const APP_URL: &str = "https://nas.example.com";

fn signing(now: i64) -> UrlSigning {
    let key: SigningKey = "k".repeat(40).parse().expect("key of 40 chars");
    UrlSigning::new(&key, APP_URL).expect("signer").with_clock(move || now)
}

fn url() -> impl Strategy<Value = String> {
    (
        proptest::collection::vec("[a-zA-Z0-9_-]{1,10}", 0..4),
        proptest::option::of(proptest::collection::vec(("[a-z]{1,6}", "[a-zA-Z0-9]{0,8}"), 1..4)),
    )
        .prop_map(|(segments, query)| {
            let mut url = format!("{APP_URL}/{}", segments.join("/"));
            if let Some(pairs) = query {
                let pairs: Vec<String> = pairs.into_iter().map(|(k, v)| format!("q_{k}={v}")).collect();
                url.push('?');
                url.push_str(&pairs.join("&"));
            }
            url
        })
}

/// Replaces the first character of the signature value with a different hex-safe one.
fn tamper_signature(signed: &str) -> String {
    let marker = "signature=";
    let start = signed.find(marker).expect("signed url carries a signature") + marker.len();
    let original = signed[start..].chars().next().expect("non-empty signature");
    let replacement = if original == 'a' { 'b' } else { 'a' };
    format!(
        "{}{}{}",
        &signed[..start],
        replacement,
        &signed[start + original.len_utf8()..]
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(100))]

    // Feature: spatie-rust-libs-integration, Property 17: Signed URLs are valid through their exact expiry second and invalid after, and reject tampering
    // **Validates: Requirements 7.14**
    #[test]
    fn valid_through_expiry_second_invalid_after(
        url in url(),
        lifetime in 1i64..=31_536_000,
        now in 1_000_000_000i64..=4_000_000_000,
    ) {
        let signed = signing(now).sign(&url, lifetime).expect("sign accepts same-origin url");
        prop_assert!(signing(now + lifetime).validate(&signed), "invalid at expiry second: {}", signed);
        prop_assert!(!signing(now + lifetime + 1).validate(&signed), "valid after expiry: {}", signed);
    }

    // **Validates: Requirements 7.14**
    #[test]
    fn tampered_host_or_signature_is_rejected(
        url in url(),
        lifetime in 1i64..=31_536_000,
        now in 1_000_000_000i64..=4_000_000_000,
        other_host in "[a-z]{3,10}",
    ) {
        let signing = signing(now);
        let signed = signing.sign(&url, lifetime).expect("sign accepts same-origin url");

        let foreign = signed.replacen("nas.example.com", &format!("{other_host}.evil.test"), 1);
        prop_assert!(!signing.validate(&foreign), "host change accepted: {}", foreign);

        let forged = tamper_signature(&signed);
        prop_assert!(!signing.validate(&forged), "signature change accepted: {}", forged);
    }
}
