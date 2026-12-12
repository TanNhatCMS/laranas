use app::models::File;
use app::services::thumbnails::*;
use image::ImageFormat;
use std::io::Cursor;

fn png(w: u32, h: u32) -> Vec<u8> {
    let img = image::DynamicImage::new_rgb8(w, h);
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, ImageFormat::Png).unwrap();
    out.into_inner()
}

fn dims(bytes: &[u8]) -> (u32, u32) {
    let img = image::load_from_memory(bytes).unwrap();
    (img.width(), img.height())
}

#[test]
fn large_image_fits_the_bounding_box() {
    let (w, h) = dims(&make_thumbnail(&png(1000, 500)).unwrap());
    assert_eq!((w, h), (320, 160));
    let (w, h) = dims(&make_thumbnail(&png(200, 900)).unwrap());
    assert!(w <= 320 && h <= 320 && h == 320);
}

#[test]
fn small_image_is_not_enlarged() {
    assert_eq!(dims(&make_thumbnail(&png(100, 50)).unwrap()), (100, 50));
}

#[test]
fn corrupt_bytes_return_an_error() {
    assert!(make_thumbnail(b"not an image").is_err());
}

#[test]
fn placeholder_is_an_svg_labelled_by_type() {
    let svg = placeholder_svg("video");
    assert!(svg.starts_with("<svg") && svg.ends_with("</svg>") && svg.contains(">VID<"));
    assert!(placeholder_svg("unknown").contains(">FILE<"));
}

#[test]
fn thumbnail_path_is_under_thumbnails() {
    assert_eq!(thumbnail_path(7), "thumbnails/7.png");
}

#[test]
fn media_owner_rejects_ids_above_i64_max() {
    assert!(File::media_owner_for(i64::MAX as u64).is_ok());
    assert!(File::media_owner_for(i64::MAX as u64 + 1).is_err());
}
