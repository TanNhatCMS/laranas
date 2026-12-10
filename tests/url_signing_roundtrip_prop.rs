//! Property test for `UrlSigning` sign-then-validate (Req 7.13).

use app::modules::url_signing::{SigningKey, UrlSigning};
use proptest::prelude::*;

const APP_URL: &str = "https://nas.example.com";

fn signing(now: i64) -> UrlSigning {
    let key: SigningKey = "k".repeat(40).parse().expect("key of 40 chars");
    UrlSigning::new(&key, APP_URL).expect("signer").with_clock(move || now)
}

/// Same-origin URL with a path and an optional query, no fragment.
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(100))]

    // Feature: spatie-rust-libs-integration, Property 16: Signing then validating succeeds at signing time
    // **Validates: Requirements 7.13**
    #[test]
    fn freshly_signed_url_validates(
        url in url(),
        lifetime in 1i64..=31_536_000,
        now in 1_000_000_000i64..=4_000_000_000,
    ) {
        let signing = signing(now);
        let signed = signing.sign(&url, lifetime).expect("sign accepts same-origin url");
        prop_assert!(signing.validate(&signed), "signed url failed validation: {}", signed);
    }
}
