//! Thumbnail_Generator (Req 10.1, 10.3, 10.6, 10.7): ban thumbnail do LaraNAS
//! tu sinh bang crate `image` (verdict "build in LaraNAS" cua
//! Compatibility_Report, khong dung medialibrary).
//!
//! - Thumbnail toi da `THUMBNAIL_MAX_DIM` x `THUMBNAIL_MAX_DIM`, giu ti le,
//!   khong phong to anh nho, luu PNG duoi `thumbnails/{file_id}.png` tren disk
//!   mac dinh (cung storage layer voi file goc).
//! - Loi sinh thumbnail khong lam hong upload: job chi ghi log va de queue
//!   luu vao `failed_jobs`.
use std::io::Cursor;

use image::ImageFormat;
use image::imageops::FilterType;
use laravel::storage;

use crate::models::File;
use crate::services::storage as storage_service;

/// Canh toi da cua thumbnail (Req 10.1).
pub const THUMBNAIL_MAX_DIM: u32 = 320;

/// Duong dan thumbnail cua mot file tren disk.
pub fn thumbnail_path(file_id: i64) -> String {
    format!("thumbnails/{file_id}.png")
}

/// Thu nho `bytes` (anh bat ky dinh dang ma `image` doc duoc) vao khung
/// `THUMBNAIL_MAX_DIM`, tra bytes PNG. Anh nho hon khung giu nguyen kich thuoc.
pub fn make_thumbnail(bytes: &[u8]) -> Result<Vec<u8>, image::ImageError> {
    let img = image::load_from_memory(bytes)?;
    let img = if img.width() > THUMBNAIL_MAX_DIM || img.height() > THUMBNAIL_MAX_DIM {
        img.resize(THUMBNAIL_MAX_DIM, THUMBNAIL_MAX_DIM, FilterType::Triangle)
    } else {
        img
    };
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, ImageFormat::Png)?;
    Ok(out.into_inner())
}

/// File co the sinh thumbnail khong: la anh, co path, khong phai SVG (crate
/// `image` khong doc vector).
pub fn is_thumbnailable(file: &File) -> bool {
    file.file_type == "image"
        && file
            .path
            .as_deref()
            .is_some_and(|p| !p.to_ascii_lowercase().ends_with(".svg"))
}

pub struct ThumbnailService;

impl ThumbnailService {
    /// Sinh va luu thumbnail cho file `file_id`. File khong con / khong phai anh
    /// duoc bo qua (Ok). Ghi de thumbnail cu (khi file bi thay noi dung).
    pub async fn generate(file_id: i64) -> laravel::Result<()> {
        let Some(file) = File::find_alive(file_id).await? else {
            return Ok(());
        };
        if !is_thumbnailable(&file) {
            return Ok(());
        }
        let source = file.path.clone().unwrap_or_default();
        let bytes = storage_service::read_object(&source).await?;
        let png = tokio::task::spawn_blocking(move || make_thumbnail(&bytes))
            .await
            .map_err(|err| laravel::Error::msg(format!("thumbnail task failed: {err}")))?
            .map_err(|err| laravel::Error::msg(format!("cannot create thumbnail for file {file_id}: {err}")))?;
        storage::put(&thumbnail_path(file_id), png).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn thumbnail_path_is_under_thumbnails() {
        assert_eq!(thumbnail_path(7), "thumbnails/7.png");
    }
}
