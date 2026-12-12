use std::path::{Path, PathBuf};
use std::time::Duration;

use spatie_image_optimizer::{BinaryOptimizer, OptimizerChain, OutputStatus, Tool, TracingLogger};

use super::config::OptimizerSettings;
use crate::modules::temp_dir::scratch_in;

const TOOLS: [Tool; 2] = [Tool::Pngquant, Tool::Optipng];

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ToolStatus {
    pub name: &'static str,
    pub available: bool,
}

fn tool(tool: Tool, settings: &OptimizerSettings) -> BinaryOptimizer {
    let options: &[&str] = match tool {
        Tool::Pngquant => &["--quality=85", "--force"],
        _ => &["-i0", "-o2", "-quiet"],
    };
    let optimizer = tool.with_options(options.iter().copied());
    match &settings.binary_path {
        Some(dir) => optimizer.set_binary_path(dir),
        None => optimizer,
    }
}

/// Shrinks a PNG with `pngquant` then `optipng`. Never fails: any problem returns the input.
pub fn optimize_png(png: Vec<u8>, settings: &OptimizerSettings, scratch_root: &Path) -> Vec<u8> {
    if !settings.enabled {
        return png;
    }
    let timeout = Duration::from_secs(settings.timeout_seconds);
    if timeout.is_zero() {
        // The library reads a zero timeout as "no deadline", so never pass it on (F28).
        tracing::warn!("image optimizer timeout is 0 seconds, keeping the original PNG");
        return png;
    }
    match run_chain(&png, settings, scratch_root, timeout) {
        Some(smaller) => smaller,
        None => png,
    }
}

fn run_chain(png: &[u8], settings: &OptimizerSettings, scratch_root: &Path, timeout: Duration) -> Option<Vec<u8>> {
    let scratch = scratch_in(scratch_root)
        .map_err(|error| tracing::warn!(%error, "image optimizer scratch directory failed"))
        .ok()?;
    let input = scratch.path_for("in.png").ok()?;
    let output = scratch.path_for("out.png").ok()?;
    std::fs::write(&input, png)
        .map_err(|error| tracing::warn!(%error, "image optimizer cannot write input"))
        .ok()?;

    let chain = TOOLS
        .into_iter()
        .fold(OptimizerChain::new(), |chain, t| chain.add_optimizer(tool(t, settings)))
        .set_timeout(timeout)
        .safe_output(true)
        .throws(false)
        .use_logger(TracingLogger);

    let report = chain
        .optimize_to_with_report(&input, &output)
        .map_err(|error| tracing::warn!(%error, "image optimizer failed, keeping original"))
        .ok()?;
    if report.status != OutputStatus::Written {
        tracing::info!(status = ?report.status, "image optimizer kept the original PNG");
        return None;
    }
    let bytes = std::fs::read(&output)
        .map_err(|error| tracing::warn!(%error, "image optimizer cannot read output"))
        .ok()?;
    (bytes.len() < png.len()).then_some(bytes)
}

/// Looks for each binary in `binary_path` or on `PATH`. Never spawns anything.
pub fn tools_status(settings: &OptimizerSettings) -> Vec<ToolStatus> {
    let dirs: Vec<PathBuf> = match &settings.binary_path {
        Some(dir) => vec![dir.clone()],
        None => std::env::var_os("PATH")
            .map(|path| std::env::split_paths(&path).collect())
            .unwrap_or_default(),
    };
    TOOLS
        .into_iter()
        .map(|t| {
            let name = t.binary_name();
            let available = dirs
                .iter()
                .any(|dir| dir.join(name).is_file() || dir.join(format!("{name}.exe")).is_file());
            ToolStatus { name, available }
        })
        .collect()
}
