use app::services::search::*;
use std::io::Cursor;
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

#[test]
fn extension_categories_are_accepted_as_types() {
    let filters =
        SearchFilters::from_body(&serde_json::json!({ "type": ["spreadsheet", "pdf", "archive", "presentation"] }))
            .unwrap();
    assert_eq!(filters.types.len(), 4);
}
