//! Property 23: timeouts always fall back to the unoptimized thumbnail.
//!
//! **Validates: Requirements 6.13, 6.14**

use std::path::Path;

use app::modules::image_optimizer::{OptimizerSettings, optimize_png};
use proptest::prelude::*;
use spatie_temporary_directory::TemporaryDirectory;

fn settings(timeout_seconds: u64, binary_path: Option<&Path>) -> OptimizerSettings {
    OptimizerSettings {
        enabled: true,
        timeout_seconds,
        binary_path: binary_path.map(Path::to_path_buf),
    }
}

/// Bytes that look like a PNG: the signature followed by arbitrary data.
fn png_bytes() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..2048).prop_map(|body| {
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        png.extend(body);
        png
    })
}

/// Writes fake `pngquant` and `optipng` that record a marker, then run for `sleep_seconds`.
#[cfg(unix)]
fn fake_tools(dir: &Path, marker: &Path, sleep_seconds: u32) {
    use std::os::unix::fs::PermissionsExt;
    for name in ["pngquant", "optipng"] {
        let path = dir.join(name);
        let script = format!("#!/bin/sh\ntouch '{}'\nsleep {sleep_seconds}\n", marker.display());
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[cfg(not(unix))]
fn fake_tools(dir: &Path, marker: &Path, _sleep_seconds: u32) {
    for name in ["pngquant", "optipng"] {
        let script = format!("@echo off\r\ntype nul > \"{}\"\r\n", marker.display());
        std::fs::write(dir.join(format!("{name}.bat")), script).unwrap();
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn zero_budget_returns_input_and_starts_no_tool(png in png_bytes()) {
        let root = TemporaryDirectory::make().unwrap();
        let bin = root.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let marker = root.path().join("marker");
        fake_tools(&bin, &marker, 0);

        let out = optimize_png(png.clone(), &settings(0, Some(&bin)), &root.path());

        prop_assert_eq!(out, png);
        prop_assert!(!marker.exists(), "a tool was started with a zero budget");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(3))]

    /// A tool that outlives the budget (or cannot run at all) yields the input unchanged.
    #[test]
    fn tool_timeout_returns_input(png in png_bytes()) {
        let root = TemporaryDirectory::make().unwrap();
        let bin = root.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let marker = root.path().join("marker");
        fake_tools(&bin, &marker, 30);

        let started = std::time::Instant::now();
        let out = optimize_png(png.clone(), &settings(1, Some(&bin)), &root.path());

        prop_assert_eq!(out, png);
        prop_assert!(started.elapsed() < std::time::Duration::from_secs(25), "timeout was not enforced");
    }
}
