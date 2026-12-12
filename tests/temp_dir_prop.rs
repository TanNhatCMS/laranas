//! Property 18: scratch directories get distinct names and are removed when dropped.
//!
//! **Validates: Requirements 8.7, 8.9, 8.11**

use std::collections::HashSet;

use app::modules::temp_dir::scratch_in;
use proptest::prelude::*;
use spatie_temporary_directory::TemporaryDirectory;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn scratch_names_are_distinct_and_dirs_removed_on_drop(count in 1usize..=12, drop_early in any::<bool>()) {
        // A self-cleaning root keeps the test off the real TEMP_DIR_ROOT.
        let root = TemporaryDirectory::make().unwrap();
        let root_path = root.path();

        let mut names = HashSet::new();
        let mut paths = Vec::new();
        let mut live = Vec::new();

        for _ in 0..count {
            let dir = scratch_in(&root_path).unwrap();
            prop_assert!(dir.exists());
            prop_assert!(dir.path().starts_with(&root_path));
            prop_assert!(names.insert(dir.get_name().to_string()), "duplicate name {}", dir.get_name());
            paths.push(dir.path());
            if drop_early {
                drop(dir);
            } else {
                live.push(dir);
            }
        }

        if drop_early {
            // Dropped before the next call: the names must still never repeat (checked above).
            for path in &paths {
                prop_assert!(!path.exists(), "{} survived drop", path.display());
            }
        } else {
            for path in &paths {
                prop_assert!(path.exists());
            }
            drop(live);
            for path in &paths {
                prop_assert!(!path.exists(), "{} survived drop", path.display());
            }
        }
    }
}
