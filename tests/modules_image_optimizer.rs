//! Unit tests for `modules::image_optimizer` (Req 6.9, 6.12, 6.13, 6.14). No database.
use std::io::Cursor;
use std::path::PathBuf;

use app::modules::image_optimizer::{OptimizerSettings, optimize_png, tools_status};
use image::{ImageFormat, Rgb, RgbImage};

fn sample_png() -> Vec<u8> {
    let img = RgbImage::from_fn(48, 32, |x, y| {
        Rgb([(x * 5) as u8, (y * 7) as u8, ((x * y) % 251) as u8])
    });
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, ImageFormat::Png).unwrap();
    out.into_inner()
}

fn fresh_root(label: &str) -> PathBuf {
    std::env::temp_dir().join(format!("laranas-image-optimizer-{label}-{}", uuid::Uuid::new_v4()))
}

fn settings(enabled: bool, timeout_seconds: u64, binary_path: Option<PathBuf>) -> OptimizerSettings {
    OptimizerSettings {
        enabled,
        timeout_seconds,
        binary_path,
    }
}

#[test]
fn empty_binary_directory_still_yields_usable_thumbnail() {
    let empty = fresh_root("empty-bin");
    std::fs::create_dir_all(&empty).unwrap();
    let png = sample_png();

    let out = optimize_png(
        png.clone(),
        &settings(true, 10, Some(empty.clone())),
        &fresh_root("scratch"),
    );

    assert_eq!(out, png);
    assert!(image::load_from_memory_with_format(&out, ImageFormat::Png).is_ok());
    assert!(
        tools_status(&settings(true, 10, Some(empty)))
            .iter()
            .all(|t| !t.available)
    );
}

#[test]
fn disabled_optimizer_is_skipped() {
    let root = fresh_root("disabled");
    let png = sample_png();

    let out = optimize_png(png.clone(), &settings(false, 10, None), &root);

    assert_eq!(out, png);
    assert!(!root.exists(), "no scratch directory means the chain never started");
}

#[test]
fn zero_timeout_keeps_original_and_starts_no_tool() {
    let root = fresh_root("zero-timeout");
    let png = sample_png();

    let out = optimize_png(png.clone(), &settings(true, 0, None), &root);

    assert_eq!(out, png);
    assert!(!root.exists(), "no scratch directory means no tool was started");
}
