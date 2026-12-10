use laravel::config::Section;

/// LaraNAS-owned settings; the library's own section keeps its env variables.
#[derive(Debug, Clone, Section)]
pub struct MissingPagesConfig {
    #[env("APP_URL", default = "http://localhost:8000")]
    pub app_url: String,
    /// Comma separated origins allowed as redirect targets.
    #[env("MISSING_PAGE_REDIRECTOR_EXTERNAL_ORIGINS", default = "")]
    pub external_origins: String,
}

impl MissingPagesConfig {
    pub fn origins(&self) -> impl Iterator<Item = &str> {
        self.external_origins
            .split(',')
            .map(str::trim)
            .filter(|origin| !origin.is_empty())
    }
}
