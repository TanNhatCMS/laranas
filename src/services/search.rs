//! Tim kiem nang cao (Req 13.1-13.4): bo loc type / date range / owner va chi
//! muc noi dung tuy chon cho txt, pdf, docx.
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

/// Bo loc metadata cua `POST /api/v1/file/search`. Rong = khong loc.
#[derive(Debug, Default, Clone)]
pub struct SearchFilters {
    /// Gia tri `files.type` hoac `folder`. Rong = moi loai.
    pub types: Vec<String>,
    pub date_from: Option<Timestamp>,
    pub date_to: Option<Timestamp>,
    pub owner_id: Option<i64>,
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
            if t != "folder" && !crate::models::TYPES.contains(&t.as_str()) {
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
            Some(Value::Number(n)) => filters.owner_id = Some(n.as_i64().ok_or(FilterError("owner_id"))?),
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
        (self.types.is_empty() || self.types.contains(&file.file_type))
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
}

/// Loai van ban co the trich, theo duoi file (ten, roi path).
pub fn text_kind(file: &File) -> Option<TextKind> {
    let candidates = [file.name.as_deref(), file.path.as_deref()];
    candidates.into_iter().flatten().find_map(|n| {
        let ext = n.rsplit_once('.')?.1.to_ascii_lowercase();
        match ext.as_str() {
            "txt" => Some(TextKind::Txt),
            "pdf" => Some(TextKind::Pdf),
            "docx" => Some(TextKind::Docx),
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
        TextKind::Txt => Ok(String::from_utf8_lossy(bytes).into_owned()),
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
    pub async fn index_file(file_id: i64) -> laravel::Result<bool> {
        if !content_index_enabled() {
            return Ok(false);
        }
        let Some(file) = File::find_alive(file_id).await? else {
            return Ok(false);
        };
        let (Some(kind), Some(path)) = (text_kind(&file), file.path.clone()) else {
            return Ok(false);
        };
        let extracted = match storage_service::read_object(&path).await {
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

    pub async fn remove(file_id: i64) -> laravel::Result<()> {
        db::query!("DELETE FROM file_contents WHERE file_id = {file_id}")
            .update()
            .await?;
        Ok(())
    }

    /// Id file co noi dung chua `text` (khong phan biet dau/hoa thuong).
    pub async fn matching_file_ids(text: &str) -> laravel::Result<Vec<i64>> {
        let needle = normalize(text);
        if needle.is_empty() || !content_index_enabled() {
            return Ok(Vec::new());
        }
        let pattern = format!(
            "%{}%",
            needle.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
        );
        let esc = "\\";
        let rows = db::query!("SELECT file_id FROM file_contents WHERE content LIKE {pattern} ESCAPE {esc}")
            .select()
            .await?;
        rows.iter().map(|r| r.try_get::<i64>("file_id")).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn docx(body_xml: &str) -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut buf);
            zw.start_file("word/document.xml", zip::write::SimpleFileOptions::default())
                .unwrap();
            zw.write_all(body_xml.as_bytes()).unwrap();
            zw.finish().unwrap();
        }
        buf.into_inner()
    }

    #[test]
    fn docx_text_is_extracted() {
        let xml = r#"<w:document xmlns:w="x"><w:body><w:p><w:r><w:t>Xin chào</w:t></w:r></w:p><w:p><w:r><w:t>A &amp; B</w:t></w:r></w:p></w:body></w:document>"#;
        let text = extract_text(TextKind::Docx, &docx(xml)).unwrap();
        assert_eq!(normalize(&text), "xin chao a & b");
    }

    #[test]
    fn corrupt_inputs_fail_without_panicking() {
        assert!(extract_text(TextKind::Docx, b"nope").is_err());
        assert!(extract_text(TextKind::Pdf, b"nope").is_err());
    }

    #[test]
    fn normalize_ignores_accents_case_and_spacing() {
        assert_eq!(normalize("  Báo  CÁO\nTháng "), "bao cao thang");
    }

    #[test]
    fn filters_parse_dates_and_reject_bad_input() {
        let ok = SearchFilters::from_body(&serde_json::json!({
            "type": ["image", "folder"], "date_from": "2024-01-02", "date_to": "2024-01-03", "owner_id": 5
        }))
        .unwrap();
        assert_eq!(ok.types, vec!["image", "folder"]);
        assert!(ok.date_from.unwrap() < ok.date_to.unwrap());
        assert_eq!(ok.owner_id, Some(5));
        assert!(SearchFilters::from_body(&serde_json::json!({ "type": "bogus" })).is_err());
        assert!(SearchFilters::from_body(&serde_json::json!({ "date_from": "yesterday" })).is_err());
        assert!(SearchFilters::from_body(&serde_json::json!({})).unwrap().is_empty());
    }
}
