//! Smoke test cau hinh phan quyen (Requirement 21.4, 21.23): wildcard va
//! teams tat.
use spatie_permission::PermissionConfig;

#[test]
fn teams_and_wildcard_are_disabled() {
    let app = app::testing::create();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let config = app.config().section::<PermissionConfig>();
            assert!(!config.teams, "PERMISSION_TEAMS phai la false");
            assert!(!config.enable_wildcard_permission, "PERMISSION_WILDCARD phai la false");
        }));
}
