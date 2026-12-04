//! Property test for `make_thumbnail` bounding box (Req 10.1).
use std::io::Cursor;

use app::services::thumbnails::{THUMBNAIL_MAX_DIM, make_thumbnail};
use image::{DynamicImage, ImageFormat};
use proptest::prelude::*;

fn encode(img: &DynamicImage, format: ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, format).unwrap();
    out.into_inner()
}

/// Dimension strategy: mostly arbitrary sizes, plus the boundary values and
/// extreme aspect ratios around the 320 px box.
fn dim() -> impl Strategy<Value = u32> {
    prop_oneof![
        4 => 1u32..=1500,
        1 => prop::sample::select(vec![1u32, 2, 319, 320, 321, 2000]),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(100))]

    // Feature: laranas-drive-parity, Property 28: Generated thumbnails never exceed the bounding box
    // **Validates: Requirements 10.1**
    #[test]
    fn generated_thumbnails_never_exceed_the_bounding_box(
        w in dim(),
        h in dim(),
        jpeg in any::<bool>(),
    ) {
        let img = DynamicImage::new_rgb8(w, h);
        let format = if jpeg { ImageFormat::Jpeg } else { ImageFormat::Png };
        let thumb = make_thumbnail(&encode(&img, format)).unwrap();
        let out = image::load_from_memory(&thumb).unwrap();

        prop_assert!(out.width() >= 1 && out.height() >= 1);
        prop_assert!(out.width() <= THUMBNAIL_MAX_DIM, "width {} for {}x{}", out.width(), w, h);
        prop_assert!(out.height() <= THUMBNAIL_MAX_DIM, "height {} for {}x{}", out.height(), w, h);
    }
}
