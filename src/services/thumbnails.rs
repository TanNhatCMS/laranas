//! Thumbnail_Generator (Req 10.1, 10.3, 10.6, 10.7): LaraNAS tu sinh thumbnail
//! bang crate `image`; ban PNG luu qua medialibrary (collection `thumbnail` cua
//! File, chi giu 1 ban) tren `MEDIA_DISK`: disk framework hoac Storage_Disk
//! `disk_<id>` (`services::media_disks`); bo trong = `FILESYSTEM_DISK`.
//!
//! - Thumbnail toi da `THUMBNAIL_MAX_DIM` x `THUMBNAIL_MAX_DIM`, giu ti le,
//!   khong phong to anh nho.
//! - Chi doc thumbnail trong collection `thumbnail`. Object kieu cu
//!   `thumbnails/{file_id}.png` khong duoc doc nua: no chi gan voi id, nen
//!   sau khi DB tao lai (id dung lai) no co the la thumbnail cua file khac.
//!   File chua co thumbnail thi hien placeholder va xep `ThumbnailJob`
//!   (`laranas:thumbnails:regenerate` tao lai hang loat). Object cu van bi xoa
//!   khi file bi xoa vinh vien.
//! - Loi sinh thumbnail khong lam hong upload: job chi ghi log va de queue
//!   luu vao `failed_jobs`.
use std::io::Cursor;

use image::ImageFormat;
use image::imageops::FilterType;
use laravel::container::Inject;
use laravel::db;
use laravel::time::ToSpan;
use spatie_medialibrary::{MediaLibrary, MediaRecord};

use crate::jobs::ThumbnailJob;
use crate::models::{File, THUMBNAIL_COLLECTION};
use crate::modules::image_optimizer::{OptimizerSettings, optimize_png};
use crate::modules::temp_dir::TempDirConfig;
use crate::services::{media_disks, storage as storage_service};

/// Canh toi da cua thumbnail (Req 10.1).
pub const THUMBNAIL_MAX_DIM: u32 = 320;

/// Duong dan thumbnail kieu cu (truoc medialibrary) cua mot file tren disk mac dinh.
pub fn thumbnail_path(file_id: u64) -> String {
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

/// Noi dung tra ve cho route thumbnail (Req 10.2, 10.3).
pub struct ThumbnailImage {
    pub content_type: &'static str,
    pub bytes: Vec<u8>,
    /// `true` khi la icon thay the (thumbnail chua co / that bai / file la SVG).
    pub placeholder: bool,
}

/// Nhan va ky hieu hinh hoc cua icon theo loai file.
fn icon_label(file_type: &str) -> &'static str {
    match file_type {
        "image" => "IMG",
        "video" => "VID",
        "audio" => "AUD",
        "document" => "DOC",
        "link" => "URL",
        _ => "FILE",
    }
}

/// SVG icon thay the theo loai file (nhan la hang so, khong chen du lieu
/// nguoi dung nen khong can escape).
pub fn placeholder_svg(file_type: &str) -> String {
    let label = icon_label(file_type);
    format!(
        concat!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{dim}\" height=\"{dim}\" viewBox=\"0 0 320 320\">",
            "<rect width=\"320\" height=\"320\" fill=\"#f3f4f6\"/>",
            "<path d=\"M96 56h84l56 56v152a8 8 0 0 1-8 8H96a8 8 0 0 1-8-8V64a8 8 0 0 1 8-8z\" ",
            "fill=\"#ffffff\" stroke=\"#9ca3af\" stroke-width=\"6\"/>",
            "<path d=\"M180 56v56h56\" fill=\"none\" stroke=\"#9ca3af\" stroke-width=\"6\"/>",
            "<text x=\"160\" y=\"216\" font-family=\"sans-serif\" font-size=\"40\" font-weight=\"bold\" ",
            "text-anchor=\"middle\" fill=\"#6b7280\">{label}</text></svg>"
        ),
        dim = THUMBNAIL_MAX_DIM,
        label = label
    )
}

fn placeholder_image(file_type: &str) -> ThumbnailImage {
    ThumbnailImage {
        content_type: "image/svg+xml",
        bytes: placeholder_svg(file_type).into_bytes(),
        placeholder: true,
    }
}

/// Moi file chi xep toi da mot job tao thumbnail moi gio: anh hong (job that
/// bai) khong lam day queue moi lan co nguoi xem.
async fn queue_missing(file_id: u64) {
    match laravel::cache::add(&format!("thumbnail:queued:{file_id}"), true, 1.hours()).await {
        // Boxed: with the sync queue the whole job runs inside this future, which
        // otherwise overflows the request's stack (2 MB test threads on Windows).
        Ok(true) => Box::pin(ThumbnailJob::queue_for(file_id)).await,
        Ok(false) => {}
        Err(err) => tracing::warn!(file_id, error = %err, "cannot claim thumbnail job slot"),
    }
}

async fn library() -> laravel::Result<Inject<MediaLibrary>> {
    laravel::resolve::<MediaLibrary>().await
}

pub struct ThumbnailService;

impl ThumbnailService {
    /// Thumbnail PNG cua file, hoac icon SVG theo loai khi thumbnail chua co,
    /// da that bai, hoac file khong sinh duoc thumbnail (vd SVG). Khong bao
    /// gio tra loi (Req 10.3).
    pub async fn load_or_placeholder(file: &File) -> ThumbnailImage {
        if is_thumbnailable(file) {
            match Self::read(file.id).await {
                Ok(Some(bytes)) => {
                    return ThumbnailImage {
                        content_type: "image/png",
                        bytes,
                        placeholder: false,
                    };
                }
                Ok(None) => queue_missing(file.id).await,
                Err(err) => {
                    tracing::warn!(file_id = file.id, error = %err, "cannot read thumbnail, using placeholder");
                }
            }
        }
        placeholder_image(&file.file_type)
    }

    /// PNG trong collection `thumbnail`; `None` khi file chua co.
    async fn read(file_id: u64) -> laravel::Result<Option<Vec<u8>>> {
        let library = library().await?;
        let owner = File::media_owner_for(file_id)?;
        match library.get_first_media(&owner, THUMBNAIL_COLLECTION).await? {
            Some(media) => Ok(Some(library.download(&media, "").await?.bytes)),
            None => Ok(None),
        }
    }

    /// Xoa dong `media` thumbnail cua cac file. Goi TRONG transaction xoa vinh
    /// vien de khong de lai dong mo coi; object tren disk do job
    /// `medialibrary.cleanup` xoa sau commit.
    pub async fn forget_media(file_ids: &[u64]) -> laravel::Result<()> {
        let library = library().await?;
        for &id in file_ids {
            // Boxed: medialibrary 0.1.12's future is deep enough that callers awaiting a purge
            // (trash purge, permanent delete) overflow rustc's layout depth limit.
            Box::pin(library.delete_owner(&File::media_owner_for(id)?, false)).await?;
        }
        Ok(())
    }

    /// Chuyen dong media `media_id` sang disk `disk` (da o do thi bo qua). Object da mat thi chi xoa dong: lan
    /// xem sau xep job tao lai. Dong bi khoa de lan sinh lai cung luc khong bi ghi de.
    pub async fn move_to(media_id: i64, disk: &str) -> laravel::Result<()> {
        let library = library().await?;
        db::transaction(async |_| {
            let locked = MediaRecord::query()
                .filter(MediaRecord::id.eq(media_id))
                .lock_for_update()
                .first()
                .await?;
            let Some(media) = locked.map(|row| row.data) else {
                return Ok(());
            };
            if media.disk == disk {
                return Ok(());
            }
            if !media_disks::open(&media.disk)
                .await?
                .exists(&media.original_path)
                .await?
            {
                return Ok(library.delete_media(media_id).await?);
            }
            let bytes = library.download(&media, "").await?.bytes;
            library
                .add_media_from_bytes(&media.owner, &media.file_name, bytes)
                .to_media_collection(THUMBNAIL_COLLECTION, Some(disk))
                .await?;
            Ok(())
        })
        .await
    }

    /// Xoa thumbnail kieu cu cua file (Req 10.5). Goi SAU khi transaction xoa
    /// file da commit; loi chi ghi log (khong co thumbnail thi bo qua).
    pub async fn delete(file_id: u64) {
        if let Err(err) = storage_service::delete_object(&thumbnail_path(file_id)).await {
            tracing::warn!(file_id, error = %err, "could not delete thumbnail");
        }
    }

    /// Xoa thumbnail kieu cu cua nhieu file (xoa vinh vien ca folder / trash purge).
    pub async fn delete_many(file_ids: &[u64]) {
        for &id in file_ids {
            Self::delete(id).await;
        }
    }

    /// Sinh va luu thumbnail cho file `file_id` vao collection `thumbnail`.
    /// File khong con / khong phai anh duoc bo qua (Ok). Ban moi thay ban cu
    /// (collection chi giu 1 file).
    pub async fn generate(file_id: u64) -> laravel::Result<()> {
        let Some(file) = File::find_alive(file_id).await? else {
            return Ok(());
        };
        if !is_thumbnailable(&file) {
            return Ok(());
        }
        let owner = File::media_owner_for(file_id)?;
        let bytes = storage_service::read_object_for_file(&file).await?;
        // spawn_blocking does not carry the application scope (F20): read plain values first.
        let settings = laravel::config().section::<OptimizerSettings>().clone();
        let scratch_root = laravel::config().section::<TempDirConfig>().root.clone();
        let png = tokio::task::spawn_blocking(move || {
            make_thumbnail(&bytes).map(|png| optimize_png(png, &settings, &scratch_root))
        })
        .await
        .map_err(|err| laravel::Error::msg(format!("thumbnail task failed: {err}")))?
        .map_err(|err| laravel::Error::msg(format!("cannot create thumbnail for file {file_id}: {err}")))?;
        let lib = library().await?;
        Box::pin(async move {
            lib.add_media_from_bytes(&owner, "thumb.png", png)
                .to_media_collection(THUMBNAIL_COLLECTION, None)
                .await
        })
        .await?;
        Ok(())
    }
}
