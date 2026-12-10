use std::path::PathBuf;

use laravel::config::Section;

/// Parent directory of every scratch directory (`TEMP_DIR_ROOT`).
#[derive(Debug, Clone, Section)]
pub struct TempDirConfig {
    #[env("TEMP_DIR_ROOT", default = "storage/app/tmp")]
    pub root: PathBuf,
}
