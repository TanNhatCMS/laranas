use app::services::upload_paths::*;

#[test]
fn splits_folders_and_file_name() {
    let parsed = parse_relative_path("a/b/c.txt").unwrap();
    assert_eq!(parsed.folders, vec!["a", "b"]);
    assert_eq!(parsed.file_name, "c.txt");
    let flat = parse_relative_path("c.txt").unwrap();
    assert!(flat.folders.is_empty());
}

#[test]
fn rejects_unsafe_paths() {
    for bad in [
        "", "  ", "/a/b", "\\a", "C:/x", "c:", "../a", "a/../b", "a/..", "./a", "a/./b", "a//b", "a/", "a\\b", "a/\0b",
        " a/b", "a/ b",
    ] {
        assert!(parse_relative_path(bad).is_err(), "should reject {bad:?}");
    }
    assert!(parse_relative_path(&"a/".repeat(MAX_DEPTH + 1)).is_err());
}
