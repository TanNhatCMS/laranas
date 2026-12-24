//! Tim kiem nang cao (Req 13.1-13.4): bo loc type / date range / owner va chi
//! muc noi dung tuy chon cho txt/md/csv, pdf, docx, xlsx, pptx.
//!
//! - Bo loc thuan tuy (`SearchFilters`) ap len file/folder da qua buoc so khop
//!   ten (giu nguyen hanh vi cu), nen khong doi shape response.
//! - Chi muc noi dung bat bang env `SEARCH_CONTENT_INDEX=true`. Van ban duoc
//!   trich bang `zip` + `quick-xml` (docx) va `lopdf` (pdf), luu da bo dau +
//!   lowercase trong `file_contents`. Trich that bai -> ghi log file id va bo
//!   qua rieng file do (Req 13.4).
use std::io::{Cursor, Read};

use laravel::db;
use laravel::time::Timestamp;
use serde_json::Value;

use crate::models::{File, Folder};
use crate::services::accents;
use crate::services::office_preview::{self, PreviewKind};
use crate::services::storage as storage_service;

/// Toi da bao nhieu byte van ban duoc luu cho mot file.
const MAX_INDEXED_BYTES: usize = 1024 * 1024;

/// Doc qua config `Env` cua framework (gom `.env` + process env); `.env`
/// khong duoc export vao process nen `std::env::var` se bo sot no.
#[derive(Debug, Clone, laravel::config::Section)]
pub struct SearchConfig {
    #[env("SEARCH_CONTENT_INDEX")]
    pub content_index: Option<String>,
}

pub fn content_index_enabled() -> bool {
    laravel::config()
        .section::<SearchConfig>()
        .content_index
        .as_deref()
        .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
}

// ---------------------------------------------------------------- filters

/// Loai loc theo duoi ten tep (menu "Loai" kieu Drive), ben canh `files.type` va `folder`.
/// `files.type` chi phan biet document/image/video/audio/link/file nen bang tinh, trinh
/// chieu, PDF va tep nen duoc nhan ra tu duoi.
pub const EXTENSION_CATEGORIES: &[(&str, &[&str])] = &[
    ("spreadsheet", &["xls", "xlsx", "xlsm", "ods", "csv", "tsv"]),
    ("presentation", &["ppt", "pptx", "pps", "ppsx", "odp", "key"]),
    ("pdf", &["pdf"]),
    ("archive", &["zip", "rar", "7z", "tar", "gz", "tgz", "bz2", "xz"]),
];

/// Duoi (chu thuong) cua ten tep, hoac cua `path` khi ten trong.
fn extension_of(file: &File) -> Option<String> {
    let source = file
        .name
        .as_deref()
        .filter(|n| !n.is_empty())
        .or(file.path.as_deref())?;
    let (_, ext) = source.rsplit_once('.')?;
    (!ext.is_empty()).then(|| ext.to_ascii_lowercase())
}

/// `type` co khop voi `file` khong: gia tri `files.type`, hoac mot loai theo duoi.
pub fn file_matches_type(file: &File, wanted: &str) -> bool {
    if file.file_type == wanted {
        return true;
    }
    EXTENSION_CATEGORIES
        .iter()
        .find(|(name, _)| *name == wanted)
        .is_some_and(|(_, exts)| extension_of(file).is_some_and(|ext| exts.contains(&ext.as_str())))
}

/// Bo loc metadata cua `POST /api/v1/file/search`. Rong = khong loc.
#[derive(Debug, Default, Clone)]
pub struct SearchFilters {
    /// Gia tri `files.type` hoac `folder`. Rong = moi loai.
    pub types: Vec<String>,
    pub date_from: Option<Timestamp>,
    pub date_to: Option<Timestamp>,
    pub owner_id: Option<u64>,
}

/// Loi bo loc khong hop le (handler tra 400).
#[derive(Debug, PartialEq, Eq)]
pub struct FilterError(pub &'static str);

fn parse_bound(raw: &str, end_of_day: bool) -> Option<Timestamp> {
    let raw = raw.trim();
    if raw.len() == 10 {
        let suffix = if end_of_day {
            "T23:59:59.999999999Z"
        } else {
            "T00:00:00Z"
        };
        return format!("{raw}{suffix}").parse().ok();
    }
    raw.parse().ok()
}

impl SearchFilters {
    /// Doc bo loc tu body: `type` (chuoi hoac mang), `date_from`, `date_to`
    /// (`YYYY-MM-DD` hoac RFC 3339), `owner_id` (so). `owner` (username) duoc
    /// handler doi sang `owner_id` truoc.
    pub fn from_body(body: &Value) -> Result<Self, FilterError> {
        let mut filters = Self::default();
        match body.get("type") {
            Some(Value::String(s)) if !s.trim().is_empty() => filters.types.push(s.trim().to_ascii_lowercase()),
            Some(Value::Array(items)) => {
                for item in items {
                    let s = item.as_str().ok_or(FilterError("type"))?;
                    if !s.trim().is_empty() {
                        filters.types.push(s.trim().to_ascii_lowercase());
                    }
                }
            }
            Some(Value::Null) | None => {}
            Some(_) => return Err(FilterError("type")),
        }
        for t in &filters.types {
            let known = t == "folder"
                || crate::models::TYPES.contains(&t.as_str())
                || EXTENSION_CATEGORIES.iter().any(|(name, _)| name == t);
            if !known {
                return Err(FilterError("type"));
            }
        }
        for (field, end) in [("date_from", false), ("date_to", true)] {
            match body.get(field) {
                Some(Value::String(s)) if !s.trim().is_empty() => {
                    let ts = parse_bound(s, end).ok_or(FilterError(if end { "date_to" } else { "date_from" }))?;
                    if end {
                        filters.date_to = Some(ts);
                    } else {
                        filters.date_from = Some(ts);
                    }
                }
                Some(Value::Null) | None => {}
                Some(Value::String(_)) => {}
                Some(_) => return Err(FilterError(if end { "date_to" } else { "date_from" })),
            }
        }
        match body.get("owner_id") {
            Some(Value::Number(n)) => filters.owner_id = Some(n.as_u64().ok_or(FilterError("owner_id"))?),
            Some(Value::Null) | None => {}
            Some(_) => return Err(FilterError("owner_id")),
        }
        Ok(filters)
    }

    pub fn is_empty(&self) -> bool {
        self.types.is_empty() && self.date_from.is_none() && self.date_to.is_none() && self.owner_id.is_none()
    }

    fn date_ok(&self, at: Timestamp) -> bool {
        self.date_from.is_none_or(|from| at >= from) && self.date_to.is_none_or(|to| at <= to)
    }

    /// Khop theo `updated_at`.
    pub fn matches_file(&self, file: &File) -> bool {
        (self.types.is_empty() || self.types.iter().any(|t| file_matches_type(file, t)))
            && self.owner_id.is_none_or(|id| id == file.user_id)
            && self.date_ok(file.updated_at)
    }

    /// Folder khong co chu so huu: bi loai khi co bo loc owner; khi co bo loc
    /// type thi chi giu neu type gom `folder`.
    pub fn matches_folder(&self, folder: &Folder) -> bool {
        (self.types.is_empty() || self.types.iter().any(|t| t == "folder"))
            && self.owner_id.is_none()
            && self.date_ok(folder.updated_at)
    }
}

// ------------------------------------------------------------- extraction

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextKind {
    Txt,
    Pdf,
    Docx,
    /// xlsx, pptx: doc bang `office_preview` (cung bo doc voi ban xem truoc).
    Office(PreviewKind),
}

/// Loai van ban co the trich, theo duoi file (ten, roi path).
pub fn text_kind(file: &File) -> Option<TextKind> {
    let candidates = [file.name.as_deref(), file.path.as_deref()];
    candidates.into_iter().flatten().find_map(|n| {
        let ext = n.rsplit_once('.')?.1.to_ascii_lowercase();
        match ext.as_str() {
            "txt" | "md" | "markdown" | "csv" | "tsv" | "log" => Some(TextKind::Txt),
            "pdf" => Some(TextKind::Pdf),
            "docx" => Some(TextKind::Docx),
            "xlsx" => Some(TextKind::Office(PreviewKind::Spreadsheet)),
            "pptx" => Some(TextKind::Office(PreviewKind::Presentation)),
            _ => None,
        }
    })
}

/// Chuan hoa de so khop khong phan biet dau/hoa thuong, gop khoang trang.
pub fn normalize(text: &str) -> String {
    accents::remove_accents(text)
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn extract_text(kind: TextKind, bytes: &[u8]) -> Result<String, String> {
    match kind {
        TextKind::Txt => Ok(office_preview::decode_text(bytes)),
        TextKind::Office(kind) => office_preview::extract_text(kind, bytes).map_err(|e| e.to_string()),
        TextKind::Docx => extract_docx(bytes),
        TextKind::Pdf => extract_pdf(bytes),
    }
}

fn extract_docx(bytes: &[u8]) -> Result<String, String> {
    use quick_xml::events::Event;

    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("not a zip: {e}"))?;
    let mut xml = String::new();
    archive
        .by_name("word/document.xml")
        .map_err(|e| format!("no word/document.xml: {e}"))?
        .take(32 * 1024 * 1024)
        .read_to_string(&mut xml)
        .map_err(|e| format!("cannot read document.xml: {e}"))?;

    let mut reader = quick_xml::Reader::from_str(&xml);
    let mut out = String::new();
    let mut in_text = false;
    loop {
        match reader.read_event().map_err(|e| format!("bad xml: {e}"))? {
            Event::Start(e) if e.local_name().as_ref() == "t" => in_text = true,
            Event::End(e) => match e.local_name().as_ref() {
                "t" => in_text = false,
                "p" => out.push('\n'),
                _ => {}
            },
            Event::Empty(e) if matches!(e.local_name().as_ref(), "tab" | "br") => out.push(' '),
            Event::Text(t) if in_text => {
                out.push_str(&Ok::<_, String>(t.xml10_content()).map_err(|e| format!("bad text: {e}"))?)
            }
            Event::GeneralRef(r) if in_text => match r.resolve_char_ref() {
                Ok(Some(c)) => out.push(c),
                _ => match r.as_ref() {
                    "amp" => out.push('&'),
                    "lt" => out.push('<'),
                    "gt" => out.push('>'),
                    "quot" => out.push('"'),
                    "apos" => out.push('\''),
                    _ => {}
                },
            },
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(out)
}

fn extract_pdf(bytes: &[u8]) -> Result<String, String> {
    let doc = lopdf::Document::load_mem(bytes).map_err(|e| format!("cannot parse pdf: {e}"))?;
    let pages: Vec<u32> = doc.get_pages().keys().copied().collect();
    if pages.is_empty() {
        return Ok(String::new());
    }
    doc.extract_text(&pages)
        .map_err(|e| format!("cannot extract pdf text: {e}"))
}

fn truncate_utf8(mut s: String, max: usize) -> String {
    if s.len() > max {
        let mut cut = max;
        while !s.is_char_boundary(cut) {
            cut -= 1;
        }
        s.truncate(cut);
    }
    s
}

// ------------------------------------------------------------ index store

pub struct ContentIndex;

impl ContentIndex {
    /// Chi muc lai noi dung file. Tra `Ok(false)` khi bo qua (tat, loai khong
    /// ho tro, file mat/da xoa, trich that bai). Trich that bai chi ghi log
    /// file id va go chi muc cu cua file (Req 13.4); khong bao gio la loi.
    pub async fn index_file(file_id: u64) -> laravel::Result<bool> {
        if !content_index_enabled() {
            return Ok(false);
        }
        let Some(file) = File::find_alive(file_id).await? else {
            return Ok(false);
        };
        let (Some(kind), Some(_)) = (text_kind(&file), file.path.as_ref()) else {
            return Ok(false);
        };
        let extracted = match storage_service::read_object_for_file(&file).await {
            Ok(bytes) => {
                let bytes = bytes.to_vec();
                tokio::task::spawn_blocking(move || extract_text(kind, &bytes))
                    .await
                    .unwrap_or_else(|e| Err(format!("extraction task failed: {e}")))
            }
            Err(err) => Err(format!("cannot read content: {err}")),
        };
        match extracted {
            Ok(text) => {
                let content = truncate_utf8(normalize(&text), MAX_INDEXED_BYTES);
                db::query!(
                    "INSERT INTO file_contents (file_id, content, indexed_at) \
                     VALUES ({file_id}, {content}, CURRENT_TIMESTAMP) \
                     ON CONFLICT (file_id) DO UPDATE SET content = excluded.content, \
                     indexed_at = excluded.indexed_at"
                )
                .insert()
                .await?;
                Ok(true)
            }
            Err(reason) => {
                tracing::warn!(file_id, reason = %reason, "text extraction failed for file {file_id}; skipping its content");
                Self::remove(file_id).await?;
                Ok(false)
            }
        }
    }

    pub async fn remove(file_id: u64) -> laravel::Result<()> {
        db::query!("DELETE FROM file_contents WHERE file_id = {file_id}")
            .update()
            .await?;
        Ok(())
    }

    /// Id file co noi dung chua `text` (khong phan biet dau/hoa thuong).
    pub async fn matching_file_ids(text: &str) -> laravel::Result<Vec<u64>> {
        let needle = normalize(text);
        if needle.is_empty() || !content_index_enabled() {
            return Ok(Vec::new());
        }
        let pattern = format!(
            "%{}%",
            needle.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
        );
        let esc = "\\";
        let rows = db::query!(
            "SELECT file_id FROM file_contents WHERE content LIKE CAST({pattern} AS TEXT) ESCAPE CAST({esc} AS TEXT)"
        )
        .select()
        .await?;
        rows.iter().map(|r| r.try_get::<u64>("file_id")).collect()
    }
}
