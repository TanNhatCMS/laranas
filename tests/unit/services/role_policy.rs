use app::services::role_policy::*;

fn names(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[test]
fn admin_beats_manager() {
    assert_eq!(
        RolePolicy::from_role_names(&names(&["manager", "admin"])),
        GlobalRole::Admin
    );
    assert_eq!(RolePolicy::from_role_names(&names(&["manager"])), GlobalRole::Manager);
    assert_eq!(
        RolePolicy::from_role_names(&names(&["Folder.2.admin"])),
        GlobalRole::Member
    );
}

#[test]
fn parse_round_trips() {
    for role in [GlobalRole::Member, GlobalRole::Manager, GlobalRole::Admin] {
        assert_eq!(GlobalRole::parse(role.as_str()), Some(role));
    }
    assert_eq!(GlobalRole::parse("root"), None);
}
