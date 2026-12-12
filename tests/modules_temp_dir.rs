//! Unit tests for `modules::temp_dir` (Req 8.11). Pure filesystem behavior, no database.
use app::modules::temp_dir::scratch_in;
use spatie_temporary_directory::Error;

fn root() -> std::path::PathBuf {
    std::env::temp_dir().join("laranas-modules-temp-dir-tests")
}

#[test]
fn directory_is_gone_after_drop() {
    let dir = scratch_in(&root()).unwrap();
    let path = dir.path();
    std::fs::write(dir.path_for("a.txt").unwrap(), b"x").unwrap();
    assert!(path.is_dir());

    drop(dir);

    assert!(!path.exists());
}

#[test]
fn path_for_rejects_parent_traversal() {
    let dir = scratch_in(&root()).unwrap();

    for child in ["../escape.txt", "a/../../escape.txt", ".."] {
        assert!(
            matches!(dir.path_for(child), Err(Error::InvalidChildPath(_))),
            "{child} must be rejected"
        );
    }
    assert!(dir.path_for("ok.txt").is_ok());
}

#[test]
fn second_directory_gets_a_different_name() {
    let first = scratch_in(&root()).unwrap();
    let second = scratch_in(&root()).unwrap();

    assert_ne!(first.get_name(), second.get_name());
    assert_ne!(first.path(), second.path());
}
