//! Office_Preview: ban xem truoc noi dung cua file Word, Excel, PowerPoint
//! (docx, xlsx, pptx) doc ngay tren server bang `zip` + `quick-xml` (hai crate
//! da dung cho chi muc noi dung), va cua file chu (txt, md, csv...).
//!
//! - File khong roi server, khong goi dich vu xem truoc ben ngoai, khong chay
//!   macro, khong can LibreOffice.
//! - Chi giu noi dung: doan van (tieu de, dam/nghieng/gach chan, danh sach),
//!   bang, o tinh (gia tri da tinh san trong file, ngay theo dinh dang o),
//!   chu tren tung trang chieu, va hinh nhung trong file (png, jpeg, gif, webp,
//!   bmp, svg) duoi dang `data:` URI. Mau, bo cuc khong duoc giu.
//! - Markdown duoc doc thanh khoi van ban (tieu de, danh sach, bang, khoi ma);
//!   khong bao gio tra HTML, lien ket chi con chu.
//! - `extract_text` dung cung bo doc (khong lay hinh) cho chi muc noi dung.
//! - Dinh dang cu (doc, xls, ppt) va file co mat khau (khong phai zip) khong
//!   doc duoc: tra `PreviewError::Corrupt`.
//! - Moi phan XML doc toi da `MAX_PART_BYTES` (chong zip bomb); ket qua bi cat
//!   theo cac gioi han `MAX_*` va danh dau `truncated`.
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::io::{Cursor, Read};

use quick_xml::XmlVersion;
use quick_xml::events::{BytesStart, Event};
use serde::Serialize;

use crate::models::File;

/// File lon hon thi khong xem truoc (nguoi dung tai xuong).
pub const MAX_PREVIEW_BYTES: i64 = 32 * 1024 * 1024;
/// Kich thuoc toi da cua mot phan XML sau khi giai nen.
pub const MAX_PART_BYTES: u64 = 32 * 1024 * 1024;
/// So khoi (doan van, bang) toi da cua mot van ban.
pub const MAX_BLOCKS: usize = 2000;
/// So trang tinh toi da duoc doc.
pub const MAX_SHEETS: usize = 10;
/// So dong toi da cua mot trang tinh / mot bang.
pub const MAX_ROWS: usize = 500;
/// So cot toi da cua mot trang tinh / mot bang.
pub const MAX_COLUMNS: usize = 50;
/// So trang chieu toi da.
pub const MAX_SLIDES: usize = 300;
/// So ky tu toi da cua mot o.
pub const MAX_CELL_CHARS: usize = 1000;
/// Tong so ky tu chu toi da cua ca ban xem truoc.
pub const MAX_TEXT_CHARS: usize = 1_000_000;
/// So hinh toi da duoc nhung vao ban xem truoc.
pub const MAX_IMAGES: usize = 40;
/// Kich thuoc toi da cua mot hinh nhung.
pub const MAX_IMAGE_BYTES: u64 = 3 * 1024 * 1024;
/// Tong kich thuoc hinh nhung toi da (truoc base64).
pub const MAX_IMAGES_TOTAL_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewKind {
    Document,
    Spreadsheet,
    Presentation,
    /// File chu thuong: txt, log, json, xml, yaml, ini.
    Text,
    /// Bang phan cach bang dau phay / cham phay / tab.
    Csv,
    Markdown,
}

/// Loai ban xem truoc theo duoi ten; `None` voi duoi khac (ke ca doc, xls, ppt cu).
pub fn preview_kind_of_name(name: &str) -> Option<PreviewKind> {
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    match ext.as_str() {
        "docx" => Some(PreviewKind::Document),
        "xlsx" => Some(PreviewKind::Spreadsheet),
        "pptx" => Some(PreviewKind::Presentation),
        "txt" | "log" | "json" | "xml" | "yml" | "yaml" | "ini" => Some(PreviewKind::Text),
        "csv" | "tsv" => Some(PreviewKind::Csv),
        "md" | "markdown" => Some(PreviewKind::Markdown),
        _ => None,
    }
}

/// Loai ban xem truoc cua `file` theo ten, roi theo path; link khong co ban xem truoc.
pub fn preview_kind(file: &File) -> Option<PreviewKind> {
    if file.file_type == "link" {
        return None;
    }
    [file.name.as_deref(), file.path.as_deref()]
        .into_iter()
        .flatten()
        .find_map(preview_kind_of_name)
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OfficePreview {
    Document { blocks: Vec<Block>, truncated: bool },
    Spreadsheet { sheets: Vec<Sheet>, truncated: bool },
    Presentation { slides: Vec<Slide>, truncated: bool },
    Text { text: String, truncated: bool },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    Paragraph {
        /// Cap tieu de 1..6; `None` la doan thuong.
        #[serde(skip_serializing_if = "Option::is_none")]
        heading: Option<u8>,
        /// Muc cua danh sach (co `w:numPr`).
        #[serde(skip_serializing_if = "is_false")]
        list: bool,
        runs: Vec<Run>,
    },
    Table {
        rows: Vec<Vec<String>>,
    },
    /// Hinh nhung, `src` la `data:image/...;base64,...`.
    Image {
        src: String,
    },
    /// Khoi ma cua Markdown.
    Code {
        text: String,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Run {
    pub text: String,
    #[serde(skip_serializing_if = "is_false")]
    pub bold: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub italic: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub underline: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Sheet {
    pub name: String,
    /// Luoi day du tu o A1; o trong la chuoi rong.
    pub rows: Vec<Vec<String>>,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Slide {
    pub number: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub paragraphs: Vec<String>,
    /// Hinh tren trang chieu (`data:` URI).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PreviewError {
    #[error("office file is too large to preview")]
    TooLarge,
    #[error("cannot read office file: {0}")]
    Corrupt(String),
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn corrupt(reason: impl std::fmt::Display) -> PreviewError {
    PreviewError::Corrupt(reason.to_string())
}

/// Doc `bytes` (noi dung file `kind`) thanh ban xem truoc, kem hinh nhung.
pub fn build_preview(kind: PreviewKind, bytes: &[u8]) -> Result<OfficePreview, PreviewError> {
    build(kind, bytes, &mut Images::new(true))
}

/// Toan bo chu cua file (khong lay hinh), cho chi muc noi dung.
pub fn extract_text(kind: PreviewKind, bytes: &[u8]) -> Result<String, PreviewError> {
    build(kind, bytes, &mut Images::new(false)).map(|preview| plain_text(&preview))
}

fn build(kind: PreviewKind, bytes: &[u8], images: &mut Images) -> Result<OfficePreview, PreviewError> {
    match kind {
        PreviewKind::Text => {
            let (text, truncated) = clip_text(decode_text(bytes));
            return Ok(OfficePreview::Text { text, truncated });
        }
        PreviewKind::Csv => return Ok(parse_csv(&decode_text(bytes))),
        PreviewKind::Markdown => return Ok(parse_markdown(&decode_text(bytes))),
        _ => {}
    }
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| corrupt(format!("not a zip: {e}")))?;
    match kind {
        PreviewKind::Document => parse_document(&mut archive, images),
        PreviewKind::Spreadsheet => parse_spreadsheet(&mut archive),
        _ => parse_presentation(&mut archive, images),
    }
}

/// Chu thuan cua ban xem truoc, moi doan / dong / o mot dong.
pub fn plain_text(preview: &OfficePreview) -> String {
    let mut lines: Vec<String> = Vec::new();
    match preview {
        OfficePreview::Document { blocks, .. } => {
            for block in blocks {
                match block {
                    Block::Paragraph { runs, .. } => lines.push(runs.iter().map(|r| r.text.as_str()).collect()),
                    Block::Table { rows } => lines.extend(rows.iter().map(|row| row.join(" "))),
                    Block::Code { text } => lines.push(text.clone()),
                    Block::Image { .. } => {}
                }
            }
        }
        OfficePreview::Spreadsheet { sheets, .. } => {
            for sheet in sheets {
                lines.push(sheet.name.clone());
                lines.extend(sheet.rows.iter().map(|row| row.join(" ")));
            }
        }
        OfficePreview::Presentation { slides, .. } => {
            for slide in slides {
                lines.extend(slide.title.iter().cloned());
                lines.extend(slide.paragraphs.iter().cloned());
            }
        }
        OfficePreview::Text { text, .. } => lines.push(text.clone()),
    }
    lines.retain(|line| !line.trim().is_empty());
    lines.join("\n")
}

/// Chu cua file van ban: UTF-8 (bo BOM), UTF-16 co BOM; byte loi thay bang `�`.
pub fn decode_text(bytes: &[u8]) -> String {
    let utf16 = |little: bool, body: &[u8]| -> String {
        let units: Vec<u16> = body
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| {
                if little {
                    u16::from_le_bytes(pair)
                } else {
                    u16::from_be_bytes(pair)
                }
            })
            .collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        [0xFF, 0xFE, rest @ ..] => utf16(true, rest),
        [0xFE, 0xFF, rest @ ..] => utf16(false, rest),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// Cat chu o `MAX_TEXT_CHARS` ky tu; `true` khi da cat.
fn clip_text(text: String) -> (String, bool) {
    match text.char_indices().nth(MAX_TEXT_CHARS) {
        Some((cut, _)) => (text[..cut].to_string(), true),
        None => (text, false),
    }
}

type Archive<'a> = zip::ZipArchive<Cursor<&'a [u8]>>;

/// Noi dung mot phan XML; `None` khi file zip khong co phan do.
fn read_part(archive: &mut Archive<'_>, name: &str) -> Result<Option<String>, PreviewError> {
    let entry = match archive.by_name(name) {
        Ok(entry) => entry,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(err) => return Err(corrupt(format!("{name}: {err}"))),
    };
    let mut xml = String::new();
    entry
        .take(MAX_PART_BYTES + 1)
        .read_to_string(&mut xml)
        .map_err(|e| corrupt(format!("{name}: {e}")))?;
    if xml.len() as u64 > MAX_PART_BYTES {
        return Err(PreviewError::TooLarge);
    }
    Ok(Some(xml))
}

/// Noi dung nhi phan mot phan; `None` khi khong co hoac lon hon `max`.
fn read_binary(archive: &mut Archive<'_>, name: &str, max: u64) -> Result<Option<Vec<u8>>, PreviewError> {
    let entry = match archive.by_name(name) {
        Ok(entry) => entry,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(err) => return Err(corrupt(format!("{name}: {err}"))),
    };
    let mut bytes = Vec::new();
    entry
        .take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| corrupt(format!("{name}: {e}")))?;
    Ok((bytes.len() as u64 <= max).then_some(bytes))
}

/// Kieu MIME cua hinh trinh duyet hien duoc; `None` voi emf, wmf, tiff...
fn image_mime(part: &str) -> Option<&'static str> {
    let ext = part.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        _ => return None,
    })
}

/// Hinh nhung da doc (moi phan mot lan) va han muc so luong / kich thuoc.
struct Images {
    enabled: bool,
    count: usize,
    total_bytes: usize,
    cache: HashMap<String, Option<String>>,
    /// Co hinh bi bo vi vuot han muc.
    skipped: bool,
}

impl Images {
    fn new(enabled: bool) -> Self {
        Self {
            enabled,
            count: 0,
            total_bytes: 0,
            cache: HashMap::new(),
            skipped: false,
        }
    }

    /// `data:` URI cua phan `part`; `None` khi tat, khong ho tro, thieu hoac vuot han muc.
    fn data_uri(&mut self, archive: &mut Archive<'_>, part: &str) -> Result<Option<String>, PreviewError> {
        use base64::Engine;

        if !self.enabled {
            return Ok(None);
        }
        if let Some(cached) = self.cache.get(part) {
            return Ok(cached.clone());
        }
        let Some(mime) = image_mime(part) else {
            return Ok(None);
        };
        if self.count >= MAX_IMAGES {
            self.skipped = true;
            return Ok(None);
        }
        let uri = match read_binary(archive, part, MAX_IMAGE_BYTES)? {
            Some(bytes) if self.total_bytes + bytes.len() <= MAX_IMAGES_TOTAL_BYTES => {
                self.count += 1;
                self.total_bytes += bytes.len();
                let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
                Some(format!("data:{mime};base64,{encoded}"))
            }
            Some(_) => {
                self.skipped = true;
                None
            }
            None => None,
        };
        self.cache.insert(part.to_string(), uri.clone());
        Ok(uri)
    }
}

/// File `.rels` cua mot phan: `word/document.xml` -> `word/_rels/document.xml.rels`.
fn rels_path(part: &str) -> String {
    match part.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/_rels/{file}.rels"),
        None => format!("_rels/{part}.rels"),
    }
}

/// Thu muc chua phan (co `/` cuoi), de giai `Target` tuong doi.
fn part_dir(part: &str) -> &str {
    part.rsplit_once('/').map_or("", |(dir, _)| &part[..=dir.len()])
}

fn reader(xml: &str) -> quick_xml::Reader<&[u8]> {
    let mut reader = quick_xml::Reader::from_str(xml);
    // `<w:b/>` den nhu Start + End: chi can xu ly hai loai su kien.
    reader.config_mut().expand_empty_elements = true;
    reader
}

fn attr(e: &BytesStart<'_>, name: &str) -> Option<String> {
    e.try_get_attribute(name)
        .ok()
        .flatten()
        .and_then(|a| a.normalized_value(XmlVersion::Implicit1_0).ok().map(Cow::into_owned))
}

/// Gia tri bat/tat cua thuoc tinh dinh dang (`<w:b/>`, `<w:b w:val="0"/>`).
fn toggle(e: &BytesStart<'_>) -> bool {
    !matches!(attr(e, "w:val").as_deref(), Some("0" | "false" | "off" | "none"))
}

/// Chu cua mot su kien text; `None` voi su kien khac.
fn text_of<'a>(event: &'a Event<'_>) -> Option<Cow<'a, str>> {
    match event {
        Event::Text(t) => Some(t.xml10_content()),
        Event::CData(c) => Some(c.xml10_content()),
        Event::GeneralRef(r) => match r.resolve_char_ref() {
            Ok(Some(c)) => Some(c.to_string().into()),
            _ => match r.as_ref() {
                "amp" => Some("&".into()),
                "lt" => Some("<".into()),
                "gt" => Some(">".into()),
                "quot" => Some("\"".into()),
                "apos" => Some("'".into()),
                _ => None,
            },
        },
        _ => None,
    }
}

/// Cat chuoi o `max` ky tu, them dau `…`.
fn clip(text: String, max: usize) -> String {
    if text.chars().count() <= max {
        return text;
    }
    let mut out: String = text.chars().take(max).collect();
    out.push('…');
    out
}

/// Dem tong so ky tu chu da lay; vuot `MAX_TEXT_CHARS` thi dung doc.
#[derive(Default)]
struct Budget {
    used: usize,
}

impl Budget {
    fn spend(&mut self, text: &str) -> bool {
        self.used += text.len();
        self.used <= MAX_TEXT_CHARS
    }
}

/// Doi `target` cua relationship (tuong doi voi thu muc `base`, hoac tuyet doi `/...`) thanh ten phan trong zip.
fn resolve_target(base: &str, target: &str) -> String {
    let joined = match target.strip_prefix('/') {
        Some(absolute) => absolute.to_string(),
        None => format!("{base}{target}"),
    };
    let mut parts: Vec<&str> = Vec::new();
    for segment in joined.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

/// `Id` -> `Target` cua mot file `.rels`.
fn relationships(xml: &str) -> Result<HashMap<String, String>, PreviewError> {
    let mut reader = reader(xml);
    let mut map = HashMap::new();
    loop {
        match reader.read_event().map_err(corrupt)? {
            Event::Start(e) if e.local_name().as_ref() == "Relationship" => {
                if let (Some(id), Some(target)) = (attr(&e, "Id"), attr(&e, "Target")) {
                    map.insert(id, target);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(map)
}

// ---------------------------------------------------------------- Word (docx)

/// `styleId` -> cap tieu de (1..6) tu `word/styles.xml`.
fn heading_styles(xml: &str) -> Result<HashMap<String, u8>, PreviewError> {
    let mut reader = reader(xml);
    let mut map = HashMap::new();
    let mut current: Option<String> = None;
    loop {
        match reader.read_event().map_err(corrupt)? {
            Event::Start(e) => match e.local_name().as_ref() {
                "style" => current = attr(&e, "w:styleId"),
                "name" => {
                    if let (Some(id), Some(name)) = (current.as_ref(), attr(&e, "w:val"))
                        && let Some(level) = heading_level_of_name(&name)
                    {
                        map.insert(id.clone(), level);
                    }
                }
                "outlineLvl" => {
                    if let (Some(id), Some(level)) = (current.as_ref(), attr(&e, "w:val").and_then(outline_level)) {
                        map.entry(id.clone()).or_insert(level);
                    }
                }
                _ => {}
            },
            Event::End(e) if e.local_name().as_ref() == "style" => current = None,
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(map)
}

/// Cap tieu de cua ten/id style: `Title`, `heading 2`, `Heading2`.
fn heading_level_of_name(name: &str) -> Option<u8> {
    let lower = name.to_ascii_lowercase();
    if lower == "title" {
        return Some(1);
    }
    let digits = lower.strip_prefix("heading")?.trim();
    let level: u8 = digits.parse().ok()?;
    (1..=9).contains(&level).then_some(level.min(6))
}

/// `w:outlineLvl` dem tu 0; 9 la van ban thuong.
fn outline_level(value: String) -> Option<u8> {
    let level: u8 = value.parse().ok()?;
    (level < 9).then_some((level + 1).min(6))
}

#[derive(Default)]
struct Paragraph {
    heading: Option<u8>,
    list: bool,
    runs: Vec<Run>,
}

impl Paragraph {
    fn push_run(&mut self, run: Run) {
        if run.text.is_empty() {
            return;
        }
        if let Some(last) = self.runs.last_mut()
            && (last.bold, last.italic, last.underline) == (run.bold, run.italic, run.underline)
        {
            last.text.push_str(&run.text);
            return;
        }
        self.runs.push(run);
    }

    fn text(&self) -> String {
        self.runs.iter().map(|r| r.text.as_str()).collect()
    }

    fn is_blank(&self) -> bool {
        self.runs.iter().all(|r| r.text.trim().is_empty())
    }
}

fn parse_document(archive: &mut Archive<'_>, images: &mut Images) -> Result<OfficePreview, PreviewError> {
    let styles = match read_part(archive, "word/styles.xml")? {
        Some(xml) => heading_styles(&xml)?,
        None => HashMap::new(),
    };
    let xml = read_part(archive, "word/document.xml")?.ok_or_else(|| corrupt("missing word/document.xml"))?;
    let mut reader = reader(&xml);

    let mut blocks = Vec::new();
    let mut truncated = false;
    let mut budget = Budget::default();

    // Cay con bi bo qua (`mc:Fallback` lap lai noi dung cua `mc:Choice`).
    let mut skip_depth = 0usize;
    // Doan long nhau (khung chu trong doan) gop vao doan ngoai cung.
    let mut p_depth = 0usize;
    let mut paragraph = Paragraph::default();
    // `r:embed` cua hinh trong doan dang doc; them thanh khoi `Image` sau doan.
    let mut paragraph_images: Vec<String> = Vec::new();
    let (mut in_ppr, mut in_run, mut in_rpr, mut in_text) = (false, false, false, false);
    let mut run = Run::default();
    // Bang long nhau gop chu vao o cua bang ngoai cung.
    let mut tbl_depth = 0usize;
    let mut table: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut table_truncated = false;

    loop {
        let event = reader.read_event().map_err(corrupt)?;
        if skip_depth > 0 {
            match event {
                Event::Start(_) => skip_depth += 1,
                Event::End(_) => skip_depth -= 1,
                Event::Eof => break,
                _ => {}
            }
            continue;
        }
        match &event {
            Event::Start(e) => match e.local_name().as_ref() {
                "Fallback" => skip_depth = 1,
                "tbl" => {
                    if tbl_depth == 0 {
                        table.clear();
                        table_truncated = false;
                    }
                    tbl_depth += 1;
                }
                "tr" if tbl_depth == 1 => row.clear(),
                "tc" if tbl_depth == 1 => cell.clear(),
                "p" => {
                    p_depth += 1;
                    if p_depth == 1 {
                        paragraph = Paragraph::default();
                        paragraph_images.clear();
                    } else {
                        paragraph.push_run(Run {
                            text: " ".to_string(),
                            ..Run::default()
                        });
                    }
                }
                "pPr" if p_depth == 1 => in_ppr = true,
                "pStyle" if in_ppr => {
                    if let Some(id) = attr(e, "w:val") {
                        paragraph.heading = styles.get(&id).copied().or_else(|| heading_level_of_name(&id));
                    }
                }
                "outlineLvl" if in_ppr => {
                    if let Some(level) = attr(e, "w:val").and_then(outline_level) {
                        paragraph.heading = Some(level);
                    }
                }
                "numPr" if in_ppr => paragraph.list = true,
                "r" if p_depth > 0 => {
                    in_run = true;
                    run = Run::default();
                }
                "rPr" if in_run => in_rpr = true,
                "b" if in_rpr => run.bold = toggle(e),
                "i" if in_rpr => run.italic = toggle(e),
                "u" if in_rpr => run.underline = toggle(e),
                "t" if in_run => in_text = true,
                "tab" if in_run && !in_ppr => run.text.push('\t'),
                "br" | "cr" if in_run => run.text.push('\n'),
                "blip" if p_depth > 0 && tbl_depth == 0 => {
                    if let Some(id) = attr(e, "r:embed") {
                        paragraph_images.push(id);
                    }
                }
                _ => {}
            },
            Event::End(e) => match e.local_name().as_ref() {
                "t" => in_text = false,
                "rPr" => in_rpr = false,
                "pPr" => in_ppr = false,
                "r" if in_run => {
                    in_run = false;
                    if !budget.spend(&run.text) {
                        truncated = true;
                        break;
                    }
                    paragraph.push_run(std::mem::take(&mut run));
                }
                "p" if p_depth > 0 => {
                    p_depth -= 1;
                    if p_depth > 0 {
                        continue;
                    }
                    let done = std::mem::take(&mut paragraph);
                    if tbl_depth > 0 {
                        let text = done.text();
                        let text = text.trim();
                        if !text.is_empty() {
                            if !cell.is_empty() {
                                cell.push('\n');
                            }
                            cell.push_str(text);
                        }
                    } else {
                        if !done.is_blank() {
                            if blocks.len() >= MAX_BLOCKS {
                                truncated = true;
                                break;
                            }
                            blocks.push(Block::Paragraph {
                                heading: done.heading,
                                list: done.list,
                                runs: done.runs,
                            });
                        }
                        for id in paragraph_images.drain(..) {
                            if blocks.len() >= MAX_BLOCKS {
                                truncated = true;
                                break;
                            }
                            blocks.push(Block::Image { src: id });
                        }
                    }
                }
                "tc" if tbl_depth == 1 => {
                    if row.len() < MAX_COLUMNS {
                        row.push(clip(std::mem::take(&mut cell), MAX_CELL_CHARS));
                    } else {
                        table_truncated = true;
                    }
                }
                "tr" if tbl_depth == 1 => {
                    if table.len() < MAX_ROWS {
                        table.push(std::mem::take(&mut row));
                    } else {
                        table_truncated = true;
                    }
                }
                "tbl" if tbl_depth > 0 => {
                    tbl_depth -= 1;
                    if tbl_depth == 0 && !table.is_empty() {
                        if blocks.len() >= MAX_BLOCKS {
                            truncated = true;
                            break;
                        }
                        truncated |= table_truncated;
                        blocks.push(Block::Table {
                            rows: std::mem::take(&mut table),
                        });
                    }
                }
                _ => {}
            },
            Event::Eof => break,
            other => {
                if in_text
                    && in_run
                    && let Some(text) = text_of(other)
                {
                    run.text.push_str(&text);
                }
            }
        }
    }
    resolve_document_images(archive, &mut blocks, images)?;
    truncated |= images.skipped;
    Ok(OfficePreview::Document { blocks, truncated })
}

/// Doi `src` cua cac khoi `Image` (dang la `r:embed`) thanh `data:` URI; bo khoi khong doc duoc.
fn resolve_document_images(
    archive: &mut Archive<'_>,
    blocks: &mut Vec<Block>,
    images: &mut Images,
) -> Result<(), PreviewError> {
    if !blocks.iter().any(|b| matches!(b, Block::Image { .. })) {
        return Ok(());
    }
    let part = "word/document.xml";
    let rels = match read_part(archive, &rels_path(part))? {
        Some(xml) => relationships(&xml)?,
        None => HashMap::new(),
    };
    let mut resolved = Vec::with_capacity(blocks.len());
    for block in blocks.drain(..) {
        match block {
            Block::Image { src } => {
                let Some(target) = rels.get(&src) else {
                    continue;
                };
                if let Some(uri) = images.data_uri(archive, &resolve_target(part_dir(part), target))? {
                    resolved.push(Block::Image { src: uri });
                }
            }
            other => resolved.push(other),
        }
    }
    *blocks = resolved;
    Ok(())
}

// ---------------------------------------------------------------- Excel (xlsx)

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NumberStyle {
    General,
    Date,
    DateTime,
    Time,
    Percent,
}

/// Kieu hien thi theo `numFmtId` (dinh dang dung san cua Excel va `numFmt` tu dinh nghia).
fn number_style(id: u32, custom: &HashMap<u32, String>) -> NumberStyle {
    match id {
        9 | 10 => NumberStyle::Percent,
        14..=17 => NumberStyle::Date,
        22 => NumberStyle::DateTime,
        18..=21 | 45..=47 => NumberStyle::Time,
        _ => custom
            .get(&id)
            .map_or(NumberStyle::General, |code| classify_format(code)),
    }
}

/// Doan dinh dang tu dinh nghia: bo chuoi trong ngoac kep, `[...]` va ky tu thoat.
fn classify_format(code: &str) -> NumberStyle {
    let section = code.split(';').next().unwrap_or("");
    let mut cleaned = String::new();
    let mut chars = section.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                for d in chars.by_ref() {
                    if d == '"' {
                        break;
                    }
                }
            }
            '[' => {
                let inner: String = chars.by_ref().take_while(|&d| d != ']').collect();
                // `[h]`, `[mm]`, `[ss]` la thoi gian troi qua; mau, dieu kien, locale bi bo.
                if inner.chars().all(|d| matches!(d.to_ascii_lowercase(), 'h' | 'm' | 's')) {
                    cleaned.push_str(&inner);
                }
            }
            '\\' => {
                chars.next();
            }
            _ => cleaned.push(c.to_ascii_lowercase()),
        }
    }
    let has_date = cleaned.contains('y') || cleaned.contains('d');
    let has_time = cleaned.contains('h') || cleaned.contains('s');
    match (has_date, has_time) {
        (true, true) => NumberStyle::DateTime,
        (true, false) => NumberStyle::Date,
        (false, true) => NumberStyle::Time,
        (false, false) if cleaned.contains('%') => NumberStyle::Percent,
        (false, false) if cleaned.contains('m') && !cleaned.contains('0') && !cleaned.contains('#') => {
            NumberStyle::Date
        }
        _ => NumberStyle::General,
    }
}

/// Kieu hien thi cua tung chi so `s` (thu tu `cellXfs/xf`) tu `xl/styles.xml`.
fn cell_styles(xml: &str) -> Result<Vec<NumberStyle>, PreviewError> {
    let mut reader = reader(xml);
    let mut custom = HashMap::new();
    let mut formats = Vec::new();
    let mut in_cell_xfs = false;
    loop {
        match reader.read_event().map_err(corrupt)? {
            Event::Start(e) => match e.local_name().as_ref() {
                "numFmt" => {
                    if let (Some(id), Some(code)) = (
                        attr(&e, "numFmtId").and_then(|v| v.parse().ok()),
                        attr(&e, "formatCode"),
                    ) {
                        custom.insert(id, code);
                    }
                }
                "cellXfs" => in_cell_xfs = true,
                "xf" if in_cell_xfs => {
                    formats.push(attr(&e, "numFmtId").and_then(|v| v.parse().ok()).unwrap_or(0u32));
                }
                _ => {}
            },
            Event::End(e) if e.local_name().as_ref() == "cellXfs" => in_cell_xfs = false,
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(formats.into_iter().map(|id| number_style(id, &custom)).collect())
}

/// Chuoi dung chung (`xl/sharedStrings.xml`), bo phien am (`rPh`).
fn shared_strings(xml: &str) -> Result<Vec<String>, PreviewError> {
    let mut reader = reader(xml);
    let mut strings = Vec::new();
    let mut current = String::new();
    let (mut in_si, mut in_t, mut in_rph) = (false, false, false);
    loop {
        let event = reader.read_event().map_err(corrupt)?;
        match &event {
            Event::Start(e) => match e.local_name().as_ref() {
                "si" => {
                    in_si = true;
                    current.clear();
                }
                "rPh" => in_rph = true,
                "t" if in_si && !in_rph => in_t = true,
                _ => {}
            },
            Event::End(e) => match e.local_name().as_ref() {
                "si" => {
                    in_si = false;
                    strings.push(clip(std::mem::take(&mut current), MAX_CELL_CHARS));
                }
                "rPh" => in_rph = false,
                "t" => in_t = false,
                _ => {}
            },
            Event::Eof => break,
            other => {
                if in_t && let Some(text) = text_of(other) {
                    current.push_str(&text);
                }
            }
        }
    }
    Ok(strings)
}

/// Mot trang tinh khai bao trong `xl/workbook.xml`: ten, `r:id`, co an.
type SheetEntry = (String, String, bool);

/// Cac trang tinh trong `xl/workbook.xml` va co he ngay 1904.
fn workbook_sheets(xml: &str) -> Result<(Vec<SheetEntry>, bool), PreviewError> {
    let mut reader = reader(xml);
    let mut sheets = Vec::new();
    let mut date1904 = false;
    loop {
        match reader.read_event().map_err(corrupt)? {
            Event::Start(e) => match e.local_name().as_ref() {
                "sheet" => {
                    let hidden = matches!(attr(&e, "state").as_deref(), Some("hidden" | "veryHidden"));
                    if let (Some(name), Some(rid)) = (attr(&e, "name"), attr(&e, "r:id")) {
                        sheets.push((name, rid, hidden));
                    }
                }
                "workbookPr" => date1904 = matches!(attr(&e, "date1904").as_deref(), Some("1" | "true")),
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }
    Ok((sheets, date1904))
}

/// Chi so cot (tu 1) va dong (tu 1) cua tham chieu o `B12`.
fn cell_position(reference: &str) -> Option<(usize, usize)> {
    let letters: String = reference.chars().take_while(char::is_ascii_alphabetic).collect();
    if letters.is_empty() || letters.len() > 3 {
        return None;
    }
    let column = letters.chars().fold(0usize, |acc, c| {
        acc * 26 + (c.to_ascii_uppercase() as usize - 'A' as usize + 1)
    });
    let row = reference[letters.len()..].parse().ok()?;
    Some((column, row))
}

/// So thuc gon: so nguyen khong co phan le, so le toi da 10 chu so sau dau phay.
fn format_number(raw: &str) -> String {
    let Ok(value) = raw.trim().parse::<f64>() else {
        return raw.to_string();
    };
    if !value.is_finite() {
        return raw.to_string();
    }
    if value.fract() == 0.0 && value.abs() < 1e15 {
        // Gia tri nguyen nho hon 1e15 nen chuyen kieu khong mat chinh xac.
        #[allow(clippy::cast_possible_truncation)]
        return format!("{}", value as i64);
    }
    let fixed = format!("{value:.10}");
    let trimmed = fixed.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Ngay (nam, thang, ngay) tu so ngay ke tu 1970-01-01 (thuat toan cua Howard Hinnant).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = u32::try_from(doy - (153 * mp + 2) / 5 + 1).unwrap_or(1);
    let month = u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 }).unwrap_or(1);
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// So seri ngay cua Excel -> `dd/mm/yyyy`, `hh:mm` hoac ca hai.
fn format_serial(raw: &str, style: NumberStyle, date1904: bool) -> String {
    let Ok(serial) = raw.trim().parse::<f64>() else {
        return raw.to_string();
    };
    if !serial.is_finite() || !(0.0..3_000_000.0).contains(&serial) {
        return format_number(raw);
    }
    // He 1900: ngay 0 = 1899-12-30 (Excel coi 1900 la nam nhuan); he 1904: ngay 0 = 1904-01-01.
    let epoch_days: i64 = if date1904 { -24_107 } else { -25_569 };
    #[allow(clippy::cast_possible_truncation)]
    let whole = serial.floor() as i64;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let seconds = ((serial - serial.floor()) * 86_400.0).round() as u32;
    let (whole, seconds) = if seconds >= 86_400 {
        (whole + 1, 0)
    } else {
        (whole, seconds)
    };
    let (year, month, day) = civil_from_days(whole + epoch_days);
    let date = format!("{day:02}/{month:02}/{year:04}");
    let time = if seconds % 60 == 0 {
        format!("{:02}:{:02}", seconds / 3600, seconds / 60 % 60)
    } else {
        format!("{:02}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
    };
    match style {
        NumberStyle::Date => date,
        NumberStyle::Time => time,
        _ => format!("{date} {time}"),
    }
}

/// Gia tri hien thi cua mot o.
fn cell_text(kind: Option<&str>, raw: String, style: NumberStyle, shared: &[String], date1904: bool) -> String {
    match kind {
        Some("s") => raw
            .trim()
            .parse::<usize>()
            .ok()
            .and_then(|i| shared.get(i))
            .cloned()
            .unwrap_or_default(),
        Some("b") => if raw.trim() == "1" { "TRUE" } else { "FALSE" }.to_string(),
        Some("str" | "inlineStr" | "e" | "d") => raw,
        _ if raw.is_empty() => raw,
        _ => match style {
            NumberStyle::General => format_number(&raw),
            NumberStyle::Percent => match raw.trim().parse::<f64>() {
                Ok(value) if value.is_finite() => format!("{}%", format_number(&(value * 100.0).to_string())),
                _ => raw,
            },
            date_like => format_serial(&raw, date_like, date1904),
        },
    }
}

struct SheetContext<'a> {
    shared: &'a [String],
    styles: &'a [NumberStyle],
    date1904: bool,
}

fn parse_sheet(name: String, xml: &str, ctx: &SheetContext<'_>, budget: &mut Budget) -> Result<Sheet, PreviewError> {
    let mut reader = reader(xml);
    let mut cells: BTreeMap<usize, BTreeMap<usize, String>> = BTreeMap::new();
    let mut truncated = false;

    let mut row_index = 0usize;
    let mut next_column = 1usize;
    let mut column = 0usize;
    let mut kind: Option<String> = None;
    let mut style = NumberStyle::General;
    let mut value = String::new();
    let (mut in_cell, mut in_value, mut in_inline, mut in_rph) = (false, false, false, false);

    'events: loop {
        let event = reader.read_event().map_err(corrupt)?;
        match &event {
            Event::Start(e) => match e.local_name().as_ref() {
                "row" => {
                    row_index = attr(e, "r").and_then(|r| r.parse().ok()).unwrap_or(row_index + 1);
                    next_column = 1;
                    if row_index > MAX_ROWS {
                        truncated = true;
                        break 'events;
                    }
                }
                "c" => {
                    in_cell = true;
                    value.clear();
                    column = attr(e, "r")
                        .and_then(|r| cell_position(&r))
                        .map_or(next_column, |(column, _)| column);
                    next_column = column + 1;
                    kind = attr(e, "t");
                    style = attr(e, "s")
                        .and_then(|s| s.parse::<usize>().ok())
                        .and_then(|s| ctx.styles.get(s).copied())
                        .unwrap_or(NumberStyle::General);
                }
                "v" if in_cell => in_value = true,
                "is" if in_cell => in_inline = true,
                "rPh" => in_rph = true,
                "t" if in_inline && !in_rph => in_value = true,
                _ => {}
            },
            Event::End(e) => match e.local_name().as_ref() {
                "v" | "t" => in_value = false,
                "is" => in_inline = false,
                "rPh" => in_rph = false,
                "c" if in_cell => {
                    in_cell = false;
                    if column > MAX_COLUMNS {
                        truncated = true;
                        continue;
                    }
                    let text = cell_text(
                        kind.as_deref(),
                        std::mem::take(&mut value),
                        style,
                        ctx.shared,
                        ctx.date1904,
                    );
                    if text.is_empty() {
                        continue;
                    }
                    if !budget.spend(&text) {
                        truncated = true;
                        break 'events;
                    }
                    cells
                        .entry(row_index)
                        .or_default()
                        .insert(column, clip(text, MAX_CELL_CHARS));
                }
                _ => {}
            },
            Event::Eof => break,
            other => {
                if in_value && let Some(text) = text_of(other) {
                    value.push_str(&text);
                }
            }
        }
    }

    let last_row = cells.keys().next_back().copied().unwrap_or(0);
    let last_column = cells
        .values()
        .filter_map(|row| row.keys().next_back().copied())
        .max()
        .unwrap_or(0);
    let rows = (1..=last_row)
        .map(|r| {
            let row = cells.get(&r);
            (1..=last_column)
                .map(|c| row.and_then(|row| row.get(&c)).cloned().unwrap_or_default())
                .collect()
        })
        .collect();
    Ok(Sheet { name, rows, truncated })
}

fn parse_spreadsheet(archive: &mut Archive<'_>) -> Result<OfficePreview, PreviewError> {
    let workbook = read_part(archive, "xl/workbook.xml")?.ok_or_else(|| corrupt("missing xl/workbook.xml"))?;
    let (sheet_list, date1904) = workbook_sheets(&workbook)?;
    let rels = match read_part(archive, "xl/_rels/workbook.xml.rels")? {
        Some(xml) => relationships(&xml)?,
        None => HashMap::new(),
    };
    let shared = match read_part(archive, "xl/sharedStrings.xml")? {
        Some(xml) => shared_strings(&xml)?,
        None => Vec::new(),
    };
    let styles = match read_part(archive, "xl/styles.xml")? {
        Some(xml) => cell_styles(&xml)?,
        None => Vec::new(),
    };
    let ctx = SheetContext {
        shared: &shared,
        styles: &styles,
        date1904,
    };

    let visible: Vec<_> = sheet_list.into_iter().filter(|(_, _, hidden)| !hidden).collect();
    let mut truncated = visible.len() > MAX_SHEETS;
    let mut budget = Budget::default();
    let mut sheets = Vec::new();
    for (name, rid, _) in visible.into_iter().take(MAX_SHEETS) {
        let Some(target) = rels.get(&rid) else {
            continue;
        };
        let Some(xml) = read_part(archive, &resolve_target("xl/", target))? else {
            continue;
        };
        let sheet = parse_sheet(name, &xml, &ctx, &mut budget)?;
        truncated |= sheet.truncated;
        sheets.push(sheet);
        if budget.used > MAX_TEXT_CHARS {
            truncated = true;
            break;
        }
    }
    Ok(OfficePreview::Spreadsheet { sheets, truncated })
}

// ---------------------------------------------------------- PowerPoint (pptx)

/// `r:id` cua cac trang chieu theo thu tu trong `ppt/presentation.xml`.
fn slide_ids(xml: &str) -> Result<Vec<String>, PreviewError> {
    let mut reader = reader(xml);
    let mut ids = Vec::new();
    loop {
        match reader.read_event().map_err(corrupt)? {
            Event::Start(e) if e.local_name().as_ref() == "sldId" => {
                if let Some(id) = attr(&e, "r:id") {
                    ids.push(id);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(ids)
}

/// Toi da so doan chu cua mot trang chieu.
const MAX_SLIDE_PARAGRAPHS: usize = 200;

fn parse_slide(number: usize, xml: &str, budget: &mut Budget) -> Result<(Slide, bool), PreviewError> {
    let mut reader = reader(xml);
    let mut title: Vec<String> = Vec::new();
    let mut paragraphs = Vec::new();
    let mut truncated = false;

    let mut skip_depth = 0usize;
    // Moi `p:sp` (ke ca trong nhom) co co "la o tieu de".
    let mut shapes: Vec<bool> = Vec::new();
    let mut paragraph: Option<String> = None;
    let mut in_text = false;
    let mut pic_depth = 0usize;
    let mut image_ids: Vec<String> = Vec::new();
    loop {
        let event = reader.read_event().map_err(corrupt)?;
        if skip_depth > 0 {
            match event {
                Event::Start(_) => skip_depth += 1,
                Event::End(_) => skip_depth -= 1,
                Event::Eof => break,
                _ => {}
            }
            continue;
        }
        match &event {
            Event::Start(e) => match e.local_name().as_ref() {
                "Fallback" => skip_depth = 1,
                "sp" => shapes.push(false),
                "pic" => pic_depth += 1,
                "blip" if pic_depth > 0 => {
                    if let Some(id) = attr(e, "r:embed") {
                        image_ids.push(id);
                    }
                }
                "ph" => {
                    if let Some(top) = shapes.last_mut() {
                        *top = matches!(attr(e, "type").as_deref(), Some("title" | "ctrTitle"));
                    }
                }
                "p" => paragraph = Some(String::new()),
                "t" if paragraph.is_some() => in_text = true,
                "br" => {
                    if let Some(p) = paragraph.as_mut() {
                        p.push('\n');
                    }
                }
                _ => {}
            },
            Event::End(e) => match e.local_name().as_ref() {
                "t" => in_text = false,
                "sp" => {
                    shapes.pop();
                }
                "pic" => pic_depth = pic_depth.saturating_sub(1),
                "p" => {
                    let Some(text) = paragraph.take() else {
                        continue;
                    };
                    let text = text.trim().to_string();
                    if text.is_empty() {
                        continue;
                    }
                    if !budget.spend(&text) {
                        truncated = true;
                        break;
                    }
                    if shapes.last().copied().unwrap_or(false) {
                        title.push(text);
                    } else if paragraphs.len() < MAX_SLIDE_PARAGRAPHS {
                        paragraphs.push(text);
                    } else {
                        truncated = true;
                    }
                }
                _ => {}
            },
            Event::Eof => break,
            other => {
                if in_text && let (Some(p), Some(text)) = (paragraph.as_mut(), text_of(other)) {
                    p.push_str(&text);
                }
            }
        }
    }
    let title = (!title.is_empty()).then(|| title.join(" "));
    Ok((
        Slide {
            number,
            title,
            paragraphs,
            images: image_ids,
        },
        truncated,
    ))
}

fn parse_presentation(archive: &mut Archive<'_>, images: &mut Images) -> Result<OfficePreview, PreviewError> {
    let presentation =
        read_part(archive, "ppt/presentation.xml")?.ok_or_else(|| corrupt("missing ppt/presentation.xml"))?;
    let ids = slide_ids(&presentation)?;
    let rels = match read_part(archive, "ppt/_rels/presentation.xml.rels")? {
        Some(xml) => relationships(&xml)?,
        None => HashMap::new(),
    };
    let mut truncated = ids.len() > MAX_SLIDES;
    let mut budget = Budget::default();
    let mut slides = Vec::new();
    for (index, rid) in ids.iter().take(MAX_SLIDES).enumerate() {
        let Some(target) = rels.get(rid) else {
            continue;
        };
        let part = resolve_target("ppt/", target);
        let Some(xml) = read_part(archive, &part)? else {
            continue;
        };
        let (mut slide, cut) = parse_slide(index + 1, &xml, &mut budget)?;
        slide.images = slide_images(archive, &part, std::mem::take(&mut slide.images), images)?;
        truncated |= cut;
        slides.push(slide);
        if budget.used > MAX_TEXT_CHARS {
            truncated = true;
            break;
        }
    }
    truncated |= images.skipped;
    Ok(OfficePreview::Presentation { slides, truncated })
}

/// `data:` URI cua cac hinh `ids` (`r:embed`) tren trang chieu `part`.
fn slide_images(
    archive: &mut Archive<'_>,
    part: &str,
    ids: Vec<String>,
    images: &mut Images,
) -> Result<Vec<String>, PreviewError> {
    if ids.is_empty() || !images.enabled {
        return Ok(Vec::new());
    }
    let rels = match read_part(archive, &rels_path(part))? {
        Some(xml) => relationships(&xml)?,
        None => return Ok(Vec::new()),
    };
    let mut uris = Vec::new();
    for id in ids {
        if let Some(target) = rels.get(&id)
            && let Some(uri) = images.data_uri(archive, &resolve_target(part_dir(part), target))?
        {
            uris.push(uri);
        }
    }
    Ok(uris)
}

// ------------------------------------------------------------------ CSV

/// Dau phan cach cua dong dau: dau nao (ngoai ngoac kep) xuat hien nhieu nhat trong `,` `;` tab.
fn csv_delimiter(text: &str) -> char {
    let first_line = text.lines().next().unwrap_or("");
    let mut counts = [(',', 0usize), (';', 0), ('\t', 0)];
    let mut quoted = false;
    for c in first_line.chars() {
        if c == '"' {
            quoted = !quoted;
        } else if !quoted && let Some(entry) = counts.iter_mut().find(|(d, _)| *d == c) {
            entry.1 += 1;
        }
    }
    counts
        .iter()
        .max_by_key(|(_, n)| *n)
        .filter(|(_, n)| *n > 0)
        .map_or(',', |(d, _)| *d)
}

/// CSV theo RFC 4180 (ngoac kep, `""` la dau ngoac kep, xuong dong trong o) thanh mot trang tinh.
fn parse_csv(text: &str) -> OfficePreview {
    let delimiter = csv_delimiter(text);
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut truncated = false;
    let mut chars = text.chars().peekable();

    let end_cell = |row: &mut Vec<String>, cell: &mut String, truncated: &mut bool| {
        if row.len() < MAX_COLUMNS {
            row.push(clip(std::mem::take(cell), MAX_CELL_CHARS));
        } else {
            cell.clear();
            *truncated = true;
        }
    };
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    cell.push('"');
                }
                '"' => quoted = false,
                _ => cell.push(c),
            }
            continue;
        }
        match c {
            '"' if cell.is_empty() => quoted = true,
            '\r' => {}
            '\n' => {
                end_cell(&mut row, &mut cell, &mut truncated);
                rows.push(std::mem::take(&mut row));
                if rows.len() >= MAX_ROWS {
                    truncated |= chars.peek().is_some();
                    break;
                }
            }
            d if d == delimiter => end_cell(&mut row, &mut cell, &mut truncated),
            _ => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        end_cell(&mut row, &mut cell, &mut truncated);
        rows.push(row);
    }
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    for row in &mut rows {
        row.resize(width, String::new());
    }
    OfficePreview::Spreadsheet {
        sheets: vec![Sheet {
            name: String::new(),
            rows,
            truncated,
        }],
        truncated,
    }
}

// ------------------------------------------------------------- Markdown

/// Chu trong dong Markdown: `**dam**` / `__dam__`, `*nghieng*`, `` `ma` ``;
/// `[chu](url)` chi giu chu. Khong bao gio sinh HTML.
fn markdown_runs(line: &str) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    let mut bold = false;
    let mut italic = false;
    let mut current = String::new();
    let mut chars = line.chars().peekable();
    let flush = |runs: &mut Vec<Run>, current: &mut String, bold: bool, italic: bool| {
        if current.is_empty() {
            return;
        }
        let text = std::mem::take(current);
        match runs.last_mut() {
            Some(last) if (last.bold, last.italic) == (bold, italic) => last.text.push_str(&text),
            _ => runs.push(Run {
                text,
                bold,
                italic,
                underline: false,
            }),
        }
    };
    while let Some(c) = chars.next() {
        match c {
            '*' | '_' if chars.peek() == Some(&c) => {
                chars.next();
                flush(&mut runs, &mut current, bold, italic);
                bold = !bold;
            }
            // `_` don giu nguyen: hay gap trong ten nhu `ten_bien`.
            '*' => {
                flush(&mut runs, &mut current, bold, italic);
                italic = !italic;
            }
            '`' => {
                let code: String = chars.by_ref().take_while(|&d| d != '`').collect();
                current.push_str(&code);
            }
            '[' => {
                let label: String = chars.by_ref().take_while(|&d| d != ']').collect();
                current.push_str(&label);
                if chars.peek() == Some(&'(') {
                    chars.by_ref().take_while(|&d| d != ')').for_each(drop);
                }
            }
            '\\' => {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            _ => current.push(c),
        }
    }
    flush(&mut runs, &mut current, bold, italic);
    runs
}

/// Dong bang Markdown `| a | b |` thanh cac o.
fn markdown_cells(line: &str) -> Vec<String> {
    let trimmed = line.trim().trim_start_matches('|').trim_end_matches('|');
    trimmed
        .split('|')
        .map(|cell| clip(cell.trim().to_string(), MAX_CELL_CHARS))
        .take(MAX_COLUMNS)
        .collect()
}

fn is_table_separator(line: &str) -> bool {
    let cells = markdown_cells(line);
    !cells.is_empty()
        && cells
            .iter()
            .all(|c| !c.is_empty() && c.chars().all(|ch| matches!(ch, '-' | ':' | ' ')))
}

fn list_item(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    for marker in ["- ", "* ", "+ "] {
        if let Some(rest) = trimmed.strip_prefix(marker) {
            return Some(rest);
        }
    }
    let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 {
        let rest = &trimmed[digits..];
        return rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") "));
    }
    None
}

/// Markdown thanh cac khoi van ban (tieu de, doan, danh sach, bang, khoi ma).
fn parse_markdown(text: &str) -> OfficePreview {
    let (text, mut truncated) = clip_text(text.to_string());
    let mut blocks: Vec<Block> = Vec::new();
    let mut paragraph: Vec<String> = Vec::new();
    let mut table: Vec<Vec<String>> = Vec::new();
    let mut code: Option<String> = None;

    fn flush_paragraph(blocks: &mut Vec<Block>, paragraph: &mut Vec<String>) {
        if !paragraph.is_empty() {
            blocks.push(Block::Paragraph {
                heading: None,
                list: false,
                runs: markdown_runs(&paragraph.join(" ")),
            });
            paragraph.clear();
        }
    }
    fn flush_table(blocks: &mut Vec<Block>, table: &mut Vec<Vec<String>>) {
        if !table.is_empty() {
            blocks.push(Block::Table {
                rows: std::mem::take(table),
            });
        }
    }

    for line in text.lines() {
        if blocks.len() >= MAX_BLOCKS {
            truncated = true;
            break;
        }
        if let Some(body) = code.as_mut() {
            if line.trim_start().starts_with("```") {
                blocks.push(Block::Code {
                    text: std::mem::take(body),
                });
                code = None;
            } else {
                if !body.is_empty() {
                    body.push('\n');
                }
                body.push_str(line);
            }
            continue;
        }
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            flush_paragraph(&mut blocks, &mut paragraph);
            flush_table(&mut blocks, &mut table);
            code = Some(String::new());
            continue;
        }
        if trimmed.starts_with('|') {
            flush_paragraph(&mut blocks, &mut paragraph);
            if !is_table_separator(trimmed) && table.len() < MAX_ROWS {
                table.push(markdown_cells(trimmed));
            }
            continue;
        }
        flush_table(&mut blocks, &mut table);
        if trimmed.is_empty() {
            flush_paragraph(&mut blocks, &mut paragraph);
            continue;
        }
        let hashes = trimmed.chars().take_while(|&c| c == '#').count();
        if (1..=6).contains(&hashes) && trimmed[hashes..].starts_with(' ') {
            flush_paragraph(&mut blocks, &mut paragraph);
            blocks.push(Block::Paragraph {
                heading: u8::try_from(hashes).ok(),
                list: false,
                runs: markdown_runs(trimmed[hashes..].trim().trim_end_matches('#').trim()),
            });
            continue;
        }
        if let Some(item) = list_item(line) {
            flush_paragraph(&mut blocks, &mut paragraph);
            blocks.push(Block::Paragraph {
                heading: None,
                list: true,
                runs: markdown_runs(item),
            });
            continue;
        }
        paragraph.push(trimmed.trim_start_matches('>').trim().to_string());
    }
    if let Some(body) = code {
        blocks.push(Block::Code { text: body });
    }
    flush_paragraph(&mut blocks, &mut paragraph);
    flush_table(&mut blocks, &mut table);
    blocks.truncate(MAX_BLOCKS);
    OfficePreview::Document { blocks, truncated }
}
