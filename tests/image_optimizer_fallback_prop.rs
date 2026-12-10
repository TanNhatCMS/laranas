//! Property 13: thumbnail optimization never produces corrupt or larger-than-original output.
//!
//! The optimizer binaries may be missing on this machine; the property holds either way.
//!
//! **Validates: Requirements 6.6, 6.7, 6.9**

use std::io::Cursor;
use std::path::PathBuf;

use app::modules::image_optimizer::{OptimizerSettings, optimize_png};
use image::{ImageFormat, Rgba, RgbaImage};
use proptest::prelude::*;
use spatie_temporary_directory::TemporaryDirectory;

fn png_bytes(width: u32, height: u32, seed: u8, noisy: bool) -> Vec<u8> {
    let image = RgbaImage::from_fn(width, height, |x, y| {
        if noisy {
            let v = (x.wrapping_mul(31) ^ y.wrapping_mul(17)).wrapping_add(u32::from(seed)) as u8;
            Rgba([v, v.wrapping_mul(3), v.wrapping_add(seed), 255])
        } else {
            Rgba([seed, seed, seed, 255])
        }
    });
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, ImageFormat::Png).unwrap();
    out.into_inner()
}

#[derive(Debug, Clone, Copy)]
enum BinaryPath {
    Unset,
    EmptyDir,
    Missing,
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn optimize_png_returns_input_or_strictly_smaller_valid_png(
        width in 1u32..=48,
        height in 1u32..=48,
        seed in any::<u8>(),
        noisy in any::<bool>(),
        enabled in any::<bool>(),
        timeout_seconds in prop_oneof![Just(0u64), Just(1u64), Just(5u64)],
        binary in prop_oneof![Just(BinaryPath::Unset), Just(BinaryPath::EmptyDir), Just(BinaryPath::Missing)],
    ) {
        let root = TemporaryDirectory::make().unwrap();
        let root_path = root.path();
        let empty_dir = root_path.join("empty-bin");
        std::fs::create_dir_all(&empty_dir).unwrap();
        let binary_path: Option<PathBuf> = match binary {
            BinaryPath::Unset => None,
            BinaryPath::EmptyDir => Some(empty_dir),
            BinaryPath::Missing => Some(root_path.join("does-not-exist")),
        };
        let settings = OptimizerSettings { enabled, timeout_seconds, binary_path };

        let input = png_bytes(width, height, seed, noisy);
        let output = optimize_png(input.clone(), &settings, &root_path);

        prop_assert!(!output.is_empty());
        if output != input {
            prop_assert!(output.len() < input.len(), "output {} not smaller than input {}", output.len(), input.len());
            let decoded = image::load_from_memory_with_format(&output, ImageFormat::Png);
            prop_assert!(decoded.is_ok(), "optimized output is not a valid PNG");
        }
        if !enabled || timeout_seconds == 0 || binary_path_is_unusable(binary) {
            prop_assert_eq!(&output, &input);
        }
    }
}

fn binary_path_is_unusable(binary: BinaryPath) -> bool {
    matches!(binary, BinaryPath::EmptyDir | BinaryPath::Missing)
}
