use app::services::placement::match_keys;

type Rule = (Option<u64>, Option<u64>, u64);

fn m(rules: &[Rule], folder: Option<u64>, drive: Option<u64>) -> Option<u64> {
    match_keys(rules.iter().copied(), folder, drive)
}

#[test]
fn no_rules_or_no_match_gives_none() {
    assert_eq!(m(&[], Some(1), Some(2)), None);
    let rules = [(Some(5), None, 10), (None, Some(6), 11)];
    assert_eq!(m(&rules, Some(7), Some(8)), None);
    assert_eq!(m(&rules, None, None), None);
}

#[test]
fn folder_rule_beats_drive_rule() {
    let rules = [(None, Some(6), 11), (Some(5), None, 10)];
    assert_eq!(m(&rules, Some(5), Some(6)), Some(10));
}

#[test]
fn drive_rule_used_when_no_folder_rule() {
    let rules = [(Some(5), None, 10), (None, Some(6), 11)];
    assert_eq!(m(&rules, Some(9), Some(6)), Some(11));
    assert_eq!(m(&rules, None, Some(6)), Some(11));
}

#[test]
fn folder_and_drive_ids_do_not_mix() {
    assert_eq!(m(&[(Some(5), None, 10)], None, Some(5)), None);
}
