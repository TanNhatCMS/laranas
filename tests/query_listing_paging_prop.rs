//! Property 6: page size is always clamped into [1, 100] with default 25.
//!
//! **Validates: Requirements 2.9**

use app::modules::query_listing::{DEFAULT_PER_PAGE, MAX_PER_PAGE, service::clamp_from_query};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn numeric_per_page_is_clamped(n in any::<i64>(), page in any::<i64>()) {
        let params = clamp_from_query(&format!("per_page={n}&page={page}"));
        prop_assert!((1..=MAX_PER_PAGE).contains(&params.per_page));
        prop_assert_eq!(params.per_page, n.clamp(1, MAX_PER_PAGE as i64) as u64);
        prop_assert!(params.page >= 1);
    }

    #[test]
    fn very_large_per_page_is_capped(digits in "[1-9][0-9]{19,30}") {
        let params = clamp_from_query(&format!("per_page={digits}"));
        prop_assert!((1..=MAX_PER_PAGE).contains(&params.per_page));
    }

    #[test]
    fn non_numeric_per_page_falls_back_to_default(value in "[a-zA-Z_.-]{0,12}") {
        let params = clamp_from_query(&format!("per_page={value}"));
        prop_assert_eq!(params.per_page, DEFAULT_PER_PAGE);
    }

    #[test]
    fn missing_per_page_uses_default(page in any::<u32>()) {
        prop_assert_eq!(clamp_from_query("").per_page, DEFAULT_PER_PAGE);
        prop_assert_eq!(clamp_from_query(&format!("page={page}")).per_page, DEFAULT_PER_PAGE);
    }

    #[test]
    fn arbitrary_query_never_leaves_range(query in "[ -~]{0,60}") {
        let params = clamp_from_query(&query);
        prop_assert!((1..=MAX_PER_PAGE).contains(&params.per_page));
        prop_assert!(params.page >= 1);
    }
}
