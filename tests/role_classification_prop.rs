//! Feature: laranas-feature-proposals, Property 41: Phân loại vai trò toàn cục
//! là hàm thuần của tập tên role.
//!
//! **Validates: Requirements 17.1, 17.3**
//!
//! `RolePolicy::from_role_names` is pure, so no database is needed.

use app::services::role_policy::{GlobalRole, RolePolicy};
use proptest::prelude::*;
use proptest::test_runner::Config;

fn role_name() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => Just("admin".to_string()),
        3 => Just("manager".to_string()),
        1 => Just("Admin".to_string()),
        1 => Just("manager ".to_string()),
        1 => Just("Folder.2.admin".to_string()),
        1 => Just("Folder.3.editor".to_string()),
        2 => "[a-zA-Z0-9._ -]{0,12}",
    ]
}

proptest! {
    #![proptest_config(Config::with_cases(100))]

    #[test]
    fn classification_depends_only_on_name_set(
        names in proptest::collection::vec(role_name(), 0..8),
        rotate in 0usize..8,
    ) {
        let has_admin = names.iter().any(|n| n == "admin");
        let has_manager = names.iter().any(|n| n == "manager");

        let expected = if has_admin {
            GlobalRole::Admin
        } else if has_manager {
            GlobalRole::Manager
        } else {
            GlobalRole::Member
        };
        let role = RolePolicy::from_role_names(&names);
        prop_assert_eq!(role, expected);
        prop_assert_eq!(role == GlobalRole::Admin, has_admin);
        prop_assert_eq!(role == GlobalRole::Manager, has_manager && !has_admin);
        prop_assert_eq!(role == GlobalRole::Member, !has_admin && !has_manager);

        // Order and duplicates do not matter.
        let mut shuffled = names.clone();
        if !shuffled.is_empty() {
            let k = rotate % shuffled.len();
            shuffled.rotate_left(k);
        }
        shuffled.reverse();
        shuffled.extend(names.iter().cloned());
        prop_assert_eq!(RolePolicy::from_role_names(&shuffled), role);
    }
}
