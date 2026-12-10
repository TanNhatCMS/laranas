//! Property 1: cacheable-path allowlist is exact.
//!
//! **Validates: Requirements 1.3**

use app::modules::response_cache::{CACHEABLE_PATHS, is_cacheable};
use proptest::prelude::*;

const NEVER_CACHE_PREFIXES: &[&str] = &["/api/v1", "/view/", "/file-request/"];

/// Paths that are likely to collide with the allowlist or the denied prefixes.
fn path_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        any::<String>(),
        "/[a-z0-9/_.?#-]{0,20}",
        prop::sample::select(CACHEABLE_PATHS.to_vec()).prop_flat_map(|entry| {
            prop_oneof![
                Just(entry.to_string()),
                Just(format!("{entry}/")),
                Just(format!("{entry}?x=1")),
                Just(entry.to_uppercase()),
                Just(entry.trim_start_matches('/').to_string()),
                "[a-z0-9/]{1,8}".prop_map(move |s| format!("{entry}{s}")),
                "[a-z0-9/]{1,8}".prop_map(move |s| format!("{s}{entry}")),
            ]
        }),
    ]
}

fn denied_path_strategy() -> impl Strategy<Value = String> {
    (prop::sample::select(NEVER_CACHE_PREFIXES.to_vec()), any::<String>())
        .prop_map(|(prefix, rest)| format!("{prefix}{rest}"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn is_cacheable_iff_exact_allowlist_member(path in path_strategy()) {
        prop_assert_eq!(is_cacheable(&path), CACHEABLE_PATHS.contains(&path.as_str()));
    }

    #[test]
    fn denied_prefixes_are_never_cacheable(path in denied_path_strategy()) {
        prop_assert!(!is_cacheable(&path), "{path} must not be cacheable");
    }
}

#[test]
fn every_allowlist_entry_is_cacheable_and_not_denied() {
    for entry in CACHEABLE_PATHS {
        assert!(is_cacheable(entry), "{entry} should be cacheable");
        assert!(
            !NEVER_CACHE_PREFIXES.iter().any(|p| entry.starts_with(p)),
            "{entry} collides with a never-cache prefix"
        );
    }
}
