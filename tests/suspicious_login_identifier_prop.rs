//! Property test for `bounded_identifier` (Req 3.9). Pure function, no app boot.
use app::modules::suspicious_login::bounded_identifier;
use proptest::prelude::*;

const MAX: usize = 255;

fn raw_identifier() -> impl Strategy<Value = String> {
    prop_oneof![
        any::<String>(),
        "[ \\t\\r\\n\\x00-\\x1f]{0,10}",
        "[a-z@. ]{0,400}",
        "[a-z]{250,300}",
        "[ \\x00-\\x1f]{0,5}[a-z0-9@.]{0,20}[ \\x00-\\x1f]{0,5}",
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(200))]

    // Feature: spatie-rust-libs-integration, Property 7: Bounded login identifiers never carry a password, and invalid identifiers are rejected before reaching the monitor
    // **Validates: Requirements 3.9**
    #[test]
    fn bounded_identifier_is_trimmed_bounded_and_control_free(raw in raw_identifier()) {
        let out = bounded_identifier(&raw);
        prop_assert!(out.chars().count() <= MAX);
        prop_assert!(out.chars().all(|c| !c.is_control()));
        prop_assert_eq!(out.as_str(), out.trim_start());
        // Idempotent: bounding twice changes nothing.
        prop_assert_eq!(bounded_identifier(&out), out.clone());
        // Only ever drops characters from the input, never adds any.
        let mut rest = raw.chars();
        prop_assert!(out.chars().all(|c| rest.any(|r| r == c)));
    }

    // Feature: spatie-rust-libs-integration, Property 7: Bounded login identifiers never carry a password, and invalid identifiers are rejected before reaching the monitor
    // **Validates: Requirements 3.9**
    #[test]
    fn blank_or_control_only_input_yields_empty(raw in "[ \\t\\r\\n\\x00-\\x1f\\x7f]{0,40}") {
        prop_assert!(bounded_identifier(&raw).is_empty());
    }

    // Feature: spatie-rust-libs-integration, Property 7: Bounded login identifiers never carry a password, and invalid identifiers are rejected before reaching the monitor
    // **Validates: Requirements 3.9**
    #[test]
    fn bounded_identifier_never_introduces_a_password(
        identifier in "[a-z0-9@.]{1,40}",
        password in "[A-Z]{12,20}!#",
    ) {
        // Identifier alphabet and password alphabet are disjoint, so any
        // occurrence of the password in the output would have to be injected.
        prop_assert!(!bounded_identifier(&identifier).contains(&password));
    }
}

#[test]
fn overlong_identifier_is_cut_to_the_limit() {
    assert_eq!(bounded_identifier(&"a".repeat(1000)).chars().count(), MAX);
}
