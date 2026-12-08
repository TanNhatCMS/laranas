use app::services::activity_log::*;
use app::services::{permissions, share_links::ShareableKind};

#[test]
fn model_types_follow_laravel_convention() {
    assert_eq!(subject_type(ShareableKind::File), "App\\Models\\File");
    assert_eq!(subject_type(ShareableKind::Folder), "App\\Models\\Folder");
    assert_eq!(CAUSER_TYPE_USER, permissions::MODEL_TYPE);
}

#[test]
fn subject_kind_round_trips() {
    assert_eq!(subject_kind_name(SUBJECT_TYPE_FILE), Some("file"));
    assert_eq!(subject_kind_name(SUBJECT_TYPE_FOLDER), Some("folder"));
    assert_eq!(subject_kind_name("x"), None);
}
