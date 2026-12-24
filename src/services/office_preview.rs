//! Office_Preview: ban xem truoc noi dung cua file Word, Excel, PowerPoint
//! (docx, xlsx, pptx) doc ngay tren server bang `zip` + `quick-xml` (hai crate
//! da dung cho chi muc noi dung).
//!
//! - File khong roi server, khong goi dich vu xem truoc ben ngoai, khong chay
//!   macro, khong can LibreOffice.
//! - Chi giu noi dung: doan van (tieu de, dam/nghieng/gach chan, danh sach),
//!   bang, o tinh (gia tri da tinh san trong file, ngay theo dinh dang o),
//!   chu tren tung trang chieu. Hinh, mau, bo cuc khong duoc giu.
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfficeKind {
    Document,
    Spreadsheet,
    Presentation,
}

/// Loai file Office theo duoi ten (`docx`, `xlsx`, `pptx`); `None` voi duoi khac.
pub fn office_kind_of_name(name: &str) -> Option<OfficeKind> {
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    match ext.as_str() {
        "docx" => Some(OfficeKind::Document),
        "xlsx" => Some(OfficeKind::Spreadsheet),
        "pptx" => Some(OfficeKind::Presentation),
        _ => None,
    }
}

/// Loai file Office cua `file` theo ten, roi theo path; link khong co ban xem truoc.
pub fn office_kind(file: &File) -> Option<OfficeKind> {
    if file.file_type == "link" {
        return None;
    }
    [file.name.as_deref(), file.path.as_deref()]
        .into_iter()
        .flatten()
        .find_map(office_kind_of_name)
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OfficePreview {
    Document { blocks: Vec<Block>, truncated: bool },
    Spreadsheet { sheets: Vec<Sheet>, truncated: bool },
    Presentation { slides: Vec<Slide>, truncated: bool },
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

/// Doc `bytes` (noi dung file `kind`) thanh ban xem truoc.
pub fn build_preview(kind: OfficeKind, bytes: &[u8]) -> Result<OfficePreview, PreviewError> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| corrupt(format!("not a zip: {e}")))?;
    match kind {
        OfficeKind::Document => parse_document(&mut archive),
        OfficeKind::Spreadsheet => parse_spreadsheet(&mut archive),
        OfficeKind::Presentation => parse_presentation(&mut archive),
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

fn parse_document(archive: &mut Archive<'_>) -> Result<OfficePreview, PreviewError> {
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
                    } else if !done.is_blank() {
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
    Ok(OfficePreview::Document { blocks, truncated })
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
        },
        truncated,
    ))
}

fn parse_presentation(archive: &mut Archive<'_>) -> Result<OfficePreview, PreviewError> {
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
        let Some(xml) = read_part(archive, &resolve_target("ppt/", target))? else {
            continue;
        };
        let (slide, cut) = parse_slide(index + 1, &xml, &mut budget)?;
        truncated |= cut;
        slides.push(slide);
        if budget.used > MAX_TEXT_CHARS {
            truncated = true;
            break;
        }
    }
    Ok(OfficePreview::Presentation { slides, truncated })
}
