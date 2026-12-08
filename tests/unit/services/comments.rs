use app::services::comments::*;

#[test]
fn parses_mentions_in_order_without_duplicates() {
    assert_eq!(
        parse_mentions("hi @alice and @bob_1, @alice again"),
        vec!["alice", "bob_1"]
    );
}

#[test]
fn ignores_emails_and_bare_at() {
    assert!(parse_mentions("mail me a@b.com or @ alone").is_empty());
}

#[test]
fn trims_trailing_dot_and_handles_start() {
    assert_eq!(parse_mentions("@john.doe."), vec!["john.doe"]);
    assert_eq!(parse_mentions("(@x.y)"), vec!["x.y"]);
}
