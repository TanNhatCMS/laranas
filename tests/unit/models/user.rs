use app::models::User;
use app::services::{activity_log, permissions};
use laravel::model::Model;
#[test]
fn user_morph_matches_permission_and_activity_log_types() {
    assert_eq!(User::META.morph, "App\\Models\\User");
    assert_eq!(User::META.morph, permissions::MODEL_TYPE);
    assert_eq!(User::META.morph, activity_log::CAUSER_TYPE_USER);
}
