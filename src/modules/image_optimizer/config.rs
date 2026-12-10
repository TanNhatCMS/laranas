use std::path::PathBuf;

use laravel::config::Section;

/// Thumbnail optimizer settings. Read before `spawn_blocking` and moved in as a plain value.
#[derive(Debug, Clone, Section)]
pub struct OptimizerSettings {
    #[env("IMAGE_OPTIMIZER_ENABLED", default = true)]
    pub enabled: bool,
    /// Per tool. `0` is a real zero budget, not "no limit" (F28).
    #[env("IMAGE_OPTIMIZER_TIMEOUT_SECONDS", default = 10)]
    pub timeout_seconds: u64,
    /// Directory holding `pngquant` and `optipng`; unset means `PATH`.
    #[env("IMAGE_OPTIMIZER_BINARY_PATH")]
    pub binary_path: Option<PathBuf>,
}
