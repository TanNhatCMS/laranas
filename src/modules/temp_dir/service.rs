use std::path::Path;

use spatie_temporary_directory::{Error, TemporaryDirectory};

use super::config::TempDirConfig;

/// Scratch directory under `TEMP_DIR_ROOT`, removed when the value is dropped.
pub fn scratch() -> Result<TemporaryDirectory, Error> {
    let root = laravel::config().section::<TempDirConfig>().root.clone();
    scratch_in(&root)
}

/// Generated name, mode `0o700` (ignored off Unix), never `force()` or `name(..)`.
/// Callers build child paths with `path_for` only.
pub fn scratch_in(root: &Path) -> Result<TemporaryDirectory, Error> {
    // The library's mkdir is not recursive, so the root must exist.
    std::fs::create_dir_all(root)?;
    TemporaryDirectory::new()
        .location(root)
        .permission(0o700)
        .delete_when_destroyed(true)
        .create()
}
