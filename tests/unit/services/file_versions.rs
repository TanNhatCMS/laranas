use app::services::file_versions::*;

#[test]
fn hash_is_sha256_hex() {
    assert_eq!(
        hash_content(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn retention_deletes_only_the_excess() {
    assert_eq!(excess_versions(20, 20), 0);
    assert_eq!(excess_versions(21, 20), 1);
    assert_eq!(excess_versions(5, 20), 0);
    assert_eq!(excess_versions(3, 0), 2);
}

#[test]
fn version_path_is_separate_from_live_files() {
    assert_eq!(version_storage_path(7, 3), "versions/7/3");
}
