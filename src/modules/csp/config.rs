use laravel::config::Section;

pub const DEFAULT_REPORT_RATE_LIMIT_PER_MINUTE: u32 = 30;

/// LaraNAS-owned settings; the library keeps its own `CSP_*` variables.
#[derive(Debug, Clone, Section)]
pub struct LaranasCspConfig {
    /// `true` sends `Content-Security-Policy-Report-Only` instead of the enforcing header.
    #[env("CSP_REPORT_ONLY", default = false)]
    pub report_only: bool,
    /// Per-IP limit of the `POST /csp-report` receiver.
    #[env("CSP_REPORT_RATE_LIMIT_PER_MINUTE", default = "30")]
    pub report_rate_limit_per_minute: String,
}

impl LaranasCspConfig {
    /// Invalid or zero values fall back to the default.
    pub fn rate_limit(&self) -> u32 {
        self.report_rate_limit_per_minute
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|limit| *limit > 0)
            .unwrap_or(DEFAULT_REPORT_RATE_LIMIT_PER_MINUTE)
    }
}
