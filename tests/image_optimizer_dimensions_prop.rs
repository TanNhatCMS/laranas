//! Property 14: optimized thumbnails preserve the decoded dimensions of the unoptimized thumbnail.
//!
//! The optimized branch only runs when `pngquant`/`optipng` are on `PATH`; the test prints
//! which tools were found. Without them the output equals the input and the property holds trivially.
//!
//! **Validates: Requirements 6.11**

use std::io::Cursor;

use app::modules::image_optimizer::{OptimizerSettings, optimize_png, tools_status};
use image::{ImageFormat, Rgba, RgbaImage};
use proptest::prelude::*;
use spatie_temporary_directory::TemporaryDirectory;

fn png_bytes(width: u32, height: u32, seed: u8, noisy: bool) -> Vec<u8> {
    let image = RgbaImage::from_fn(width, height, |x, y| {
        if noisy {
            let v = (x.wrapping_mul(31) ^ y.wrapping_mul(17)).wrapping_add(u32::from(seed)) as u8;
            Rgba([v, v.wrapping_mul(3), v.wrapping_add(seed), 255])
        } else {
            Rgba([seed, seed.wrapping_add((x / 8) as u8), seed, 255])
        }
    });
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, ImageFormat::Png).unwrap();
    out.into_inner()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn optimized_png_keeps_decoded_dimensions(
        width in 1u32..=96,
        height in 1u32..=96,
        seed in any::<u8>(),
        noisy in any::<bool>(),
    ) {
        let root = TemporaryDirectory::make().unwrap();
        let settings = OptimizerSettings { enabled: true, timeout_seconds: 10, binary_path: None };

        let input = png_bytes(width, height, seed, noisy);
        let output = optimize_png(input.clone(), &settings, &root.path());

        let before = image::load_from_memory_with_format(&input, ImageFormat::Png).unwrap();
        let after = image::load_from_memory_with_format(&output, ImageFormat::Png);
        prop_assert!(after.is_ok(), "optimized output does not decode");
        let after = after.unwrap();
        prop_assert_eq!((after.width(), after.height()), (before.width(), before.height()));
        prop_assert_eq!((before.width(), before.height()), (width, height));
    }
}

#[test]
fn report_tool_availability() {
    let settings = OptimizerSettings {
        enabled: true,
        timeout_seconds: 10,
        binary_path: None,
    };
    for tool in tools_status(&settings) {
        eprintln!("optimizer tool {} available: {}", tool.name, tool.available);
    }
}
