use std::io::{Cursor, Write};

use app::services::office_preview::*;
use serde_json::json;
use zip::write::SimpleFileOptions;

fn zip_of(parts: &[(&str, &str)]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, body) in parts {
        writer.start_file(*name, SimpleFileOptions::default()).unwrap();
        writer.write_all(body.as_bytes()).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;

fn docx(body: &str, styles: Option<&str>) -> Vec<u8> {
    let document = format!(r#"<?xml version="1.0"?><w:document {W}><w:body>{body}</w:body></w:document>"#);
    let mut parts = vec![("word/document.xml", document.as_str())];
    let styles_xml;
    if let Some(styles) = styles {
        styles_xml = format!(r#"<w:styles {W}>{styles}</w:styles>"#);
        parts.push(("word/styles.xml", styles_xml.as_str()));
    }
    zip_of(&parts)
}

fn blocks(bytes: &[u8]) -> (Vec<Block>, bool) {
    match build_preview(OfficeKind::Document, bytes).unwrap() {
        OfficePreview::Document { blocks, truncated } => (blocks, truncated),
        other => panic!("expected a document, got {other:?}"),
    }
}

#[test]
fn kind_follows_the_extension() {
    assert_eq!(office_kind_of_name("Báo cáo.DOCX"), Some(OfficeKind::Document));
    assert_eq!(office_kind_of_name("luong.xlsx"), Some(OfficeKind::Spreadsheet));
    assert_eq!(office_kind_of_name("slide.pptx"), Some(OfficeKind::Presentation));
    assert_eq!(office_kind_of_name("cu.doc"), None);
    assert_eq!(office_kind_of_name("readme"), None);
}

#[test]
fn document_keeps_headings_formatting_lists_and_tables() {
    let styles = r#"<w:style w:styleId="u1"><w:name w:val="heading 1"/></w:style>"#;
    let body = r#"
        <w:p><w:pPr><w:pStyle w:val="u1"/></w:pPr><w:r><w:t>Tiêu đề</w:t></w:r></w:p>
        <w:p><w:pPr><w:rPr><w:b/></w:rPr></w:pPr>
            <w:r><w:t xml:space="preserve">Chữ </w:t></w:r>
            <w:r><w:rPr><w:b/><w:i w:val="0"/></w:rPr><w:t>đậm</w:t></w:r>
            <w:r><w:rPr><w:u w:val="single"/></w:rPr><w:t>gạch</w:t><w:tab/><w:t>A &amp; B</w:t></w:r>
        </w:p>
        <w:p></w:p>
        <w:p><w:pPr><w:numPr><w:ilvl w:val="0"/></w:numPr></w:pPr><w:r><w:t>Mục một</w:t></w:r></w:p>
        <w:tbl><w:tr><w:tc><w:p><w:r><w:t>A1</w:t></w:r></w:p><w:p><w:r><w:t>dòng 2</w:t></w:r></w:p></w:tc>
            <w:tc><w:p><w:r><w:t>B1</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#;
    let (blocks, truncated) = blocks(&docx(body, Some(styles)));
    assert!(!truncated);
    let value = serde_json::to_value(&blocks).unwrap();
    assert_eq!(
        value,
        json!([
            { "type": "paragraph", "heading": 1, "runs": [{ "text": "Tiêu đề" }] },
            { "type": "paragraph", "runs": [
                { "text": "Chữ " },
                { "text": "đậm", "bold": true },
                { "text": "gạch\tA & B", "underline": true },
            ] },
            { "type": "paragraph", "list": true, "runs": [{ "text": "Mục một" }] },
            { "type": "table", "rows": [["A1\ndòng 2", "B1"]] },
        ])
    );
}

#[test]
fn document_skips_fallback_copies_of_text_boxes() {
    let body = r#"<w:p><w:r><w:t>Ngoài</w:t></w:r><w:r><mc:AlternateContent xmlns:mc="m">
        <mc:Choice><w:txbxContent><w:p><w:r><w:t>Hộp</w:t></w:r></w:p></w:txbxContent></mc:Choice>
        <mc:Fallback><w:txbxContent><w:p><w:r><w:t>Hộp</w:t></w:r></w:p></w:txbxContent></mc:Fallback>
        </mc:AlternateContent></w:r></w:p>"#;
    let (blocks, _) = blocks(&docx(body, None));
    let value = serde_json::to_value(&blocks).unwrap();
    assert_eq!(
        value,
        json!([{ "type": "paragraph", "runs": [{ "text": "Ngoài Hộp" }] }])
    );
}

#[test]
fn document_stops_at_the_block_limit() {
    let body = "<w:p><w:r><w:t>x</w:t></w:r></w:p>".repeat(MAX_BLOCKS + 5);
    let (blocks, truncated) = blocks(&docx(&body, None));
    assert_eq!(blocks.len(), MAX_BLOCKS);
    assert!(truncated);
}

fn xlsx(sheets: &[(&str, &str)], shared: &str, styles: &str, date1904: bool) -> Vec<u8> {
    let entries: String = sheets
        .iter()
        .enumerate()
        .map(|(i, (name, _))| {
            let state = if *name == "Ẩn" { r#" state="hidden""# } else { "" };
            format!(
                r#"<sheet name="{name}" sheetId="{n}" r:id="rId{n}"{state}/>"#,
                n = i + 1
            )
        })
        .collect();
    let workbook = format!(
        r#"<workbook xmlns:r="r"><workbookPr date1904="{}"/><sheets>{entries}</sheets></workbook>"#,
        u8::from(date1904)
    );
    let rels: String = (1..=sheets.len())
        .map(|n| format!(r#"<Relationship Id="rId{n}" Target="worksheets/sheet{n}.xml"/>"#))
        .collect();
    let rels = format!("<Relationships>{rels}</Relationships>");
    let shared = format!("<sst>{shared}</sst>");
    let styles = format!("<styleSheet>{styles}</styleSheet>");
    let sheet_xml: Vec<(String, String)> = sheets
        .iter()
        .enumerate()
        .map(|(i, (_, data))| {
            (
                format!("xl/worksheets/sheet{}.xml", i + 1),
                format!("<worksheet><sheetData>{data}</sheetData></worksheet>"),
            )
        })
        .collect();
    let mut parts = vec![
        ("xl/workbook.xml", workbook.as_str()),
        ("xl/_rels/workbook.xml.rels", rels.as_str()),
        ("xl/sharedStrings.xml", shared.as_str()),
        ("xl/styles.xml", styles.as_str()),
    ];
    for (name, body) in &sheet_xml {
        parts.push((name.as_str(), body.as_str()));
    }
    zip_of(&parts)
}

fn sheets(bytes: &[u8]) -> (Vec<Sheet>, bool) {
    match build_preview(OfficeKind::Spreadsheet, bytes).unwrap() {
        OfficePreview::Spreadsheet { sheets, truncated } => (sheets, truncated),
        other => panic!("expected a spreadsheet, got {other:?}"),
    }
}

const STYLES: &str = r#"<numFmts><numFmt numFmtId="164" formatCode="dd/mm/yyyy hh:mm"/></numFmts>
    <cellXfs><xf numFmtId="0"/><xf numFmtId="14"/><xf numFmtId="10"/><xf numFmtId="164"/><xf numFmtId="4"/></cellXfs>"#;

#[test]
fn spreadsheet_reads_values_into_a_grid_from_a1() {
    let shared = "<si><t>Tên</t></si><si><r><t>Lương </t></r><r><t>tháng</t></r><rPh><t>x</t></rPh></si>";
    let data = r#"
        <row r="1"><c r="A1" t="s"><v>0</v></c><c r="C1" t="s"><v>1</v></c></row>
        <row r="3"><c r="A3" t="inlineStr"><is><t>An</t></is></c><c r="B3"><v>0.30000000000000004</v></c>
            <c r="C3" s="4"><v>15000000</v></c></row>
        <row r="4"><c r="A4" s="1"><v>46015</v></c><c r="B4" s="2"><v>0.125</v></c>
            <c r="C4" s="3"><v>46015.5</v></c><c r="D4" t="b"><v>1</v></c><c r="E4" t="e"><v>#DIV/0!</v></c></row>"#;
    let (sheets, truncated) = sheets(&xlsx(&[("Bảng 1", data), ("Ẩn", "")], shared, STYLES, false));
    assert!(!truncated);
    assert_eq!(sheets.len(), 1, "hidden sheets are left out");
    assert_eq!(sheets[0].name, "Bảng 1");
    assert_eq!(
        sheets[0].rows,
        vec![
            vec!["Tên", "", "Lương tháng", "", ""],
            vec!["", "", "", "", ""],
            vec!["An", "0.3", "15000000", "", ""],
            vec!["24/12/2025", "12.5%", "24/12/2025 12:00", "TRUE", "#DIV/0!"],
        ]
    );
}

#[test]
fn spreadsheet_uses_the_1904_date_system_when_set() {
    let data = r#"<row r="1"><c r="A1" s="1"><v>0</v></c></row>"#;
    let (sheets, _) = sheets(&xlsx(&[("S", data)], "", STYLES, true));
    assert_eq!(sheets[0].rows, vec![vec!["01/01/1904"]]);
}

#[test]
fn spreadsheet_marks_rows_and_columns_past_the_limits() {
    let mut data = String::new();
    for r in 1..=MAX_ROWS + 3 {
        let extra = if r == 1 { r#"<c r="ZZ1"><v>1</v></c>"# } else { "" };
        data.push_str(&format!(r#"<row r="{r}"><c r="A{r}"><v>{r}</v></c>{extra}</row>"#));
    }
    let (sheets, truncated) = sheets(&xlsx(&[("S", &data)], "", "", false));
    assert!(truncated);
    assert!(sheets[0].truncated);
    assert_eq!(sheets[0].rows.len(), MAX_ROWS);
    assert_eq!(sheets[0].rows[0].len(), 1);
}

fn pptx(slides: &[&str]) -> Vec<u8> {
    let ids: String = (1..=slides.len())
        .map(|n| format!(r#"<p:sldId id="{}" r:id="rId{n}"/>"#, 255 + n))
        .collect();
    let presentation =
        format!(r#"<p:presentation xmlns:p="p" xmlns:r="r"><p:sldIdLst>{ids}</p:sldIdLst></p:presentation>"#);
    // Relationship order differs from the slide order on purpose.
    let rels: String = (1..=slides.len())
        .rev()
        .map(|n| format!(r#"<Relationship Id="rId{n}" Target="/ppt/slides/slide{n}.xml"/>"#))
        .collect();
    let rels = format!("<Relationships>{rels}</Relationships>");
    let slide_xml: Vec<(String, String)> = slides
        .iter()
        .enumerate()
        .map(|(i, body)| {
            (
                format!("ppt/slides/slide{}.xml", i + 1),
                format!(r#"<p:sld xmlns:p="p" xmlns:a="a"><p:cSld><p:spTree>{body}</p:spTree></p:cSld></p:sld>"#),
            )
        })
        .collect();
    let mut parts = vec![
        ("ppt/presentation.xml", presentation.as_str()),
        ("ppt/_rels/presentation.xml.rels", rels.as_str()),
    ];
    for (name, body) in &slide_xml {
        parts.push((name.as_str(), body.as_str()));
    }
    zip_of(&parts)
}

fn shape(placeholder: &str, paragraphs: &[&str]) -> String {
    let body: String = paragraphs
        .iter()
        .map(|p| format!("<a:p><a:r><a:t>{p}</a:t></a:r></a:p>"))
        .collect();
    format!(r#"<p:sp><p:nvSpPr><p:nvPr>{placeholder}</p:nvPr></p:nvSpPr><p:txBody>{body}<a:p></a:p></p:txBody></p:sp>"#)
}

#[test]
fn presentation_lists_slides_in_order_with_titles() {
    let first = shape(r#"<p:ph type="ctrTitle"/>"#, &["Kế hoạch 2027"]) + &shape("", &["Mục tiêu", "Ngân sách"]);
    let second = shape(r#"<p:ph type="body"/>"#, &["Chỉ có nội dung"]);
    let preview = build_preview(OfficeKind::Presentation, &pptx(&[&first, &second])).unwrap();
    assert_eq!(
        serde_json::to_value(preview).unwrap(),
        json!({
            "kind": "presentation",
            "truncated": false,
            "slides": [
                { "number": 1, "title": "Kế hoạch 2027", "paragraphs": ["Mục tiêu", "Ngân sách"] },
                { "number": 2, "paragraphs": ["Chỉ có nội dung"] },
            ]
        })
    );
}

#[test]
fn non_zip_bytes_are_reported_as_unreadable() {
    let err = build_preview(OfficeKind::Document, b"\xD0\xCF\x11\xE0 legacy or encrypted").unwrap_err();
    assert!(matches!(err, PreviewError::Corrupt(_)));
}

#[test]
fn a_zip_without_the_main_part_is_unreadable() {
    let err = build_preview(OfficeKind::Spreadsheet, &zip_of(&[("other.xml", "<x/>")])).unwrap_err();
    assert!(matches!(err, PreviewError::Corrupt(_)));
}
