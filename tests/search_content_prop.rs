//! Property test: content search matches extracted text (Req 13.3).
//!
//! Runs the real `ContentIndexJob` (-> `ContentIndex::index_file`) and
//! `ContentIndex::matching_file_ids` against an in-process SQLite database
//! migrated with the application's migrations and a fake local disk
//! (`storage::fake`), with `SEARCH_CONTENT_INDEX=true`. Postgres is not used.
//!
//! Each case stores a txt, docx or pdf file whose text is known, indexes it,
//! then searches for a substring of that text (in different case / accent
//! forms) and expects the file among the results.

use std::io::{Cursor, Write};

use app::jobs::ContentIndexJob;
use app::services::search::{ContentIndex, normalize};
use laravel::db;
use laravel::storage::{self, Bytes};
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone, Copy)]
enum Kind {
    Txt,
    Docx,
    Pdf,
}

#[derive(Debug, Clone)]
struct Case {
    kind: Kind,
    /// Text stored in the file (ASCII words for pdf; accents/case for txt, docx).
    text: String,
    /// Start/length (in chars) of the searched slice of the normalized text, as ratios.
    start: usize,
    len: usize,
    upper: bool,
}

fn case_strategy() -> impl Strategy<Value = Case> {
    let kind = prop_oneof![Just(Kind::Txt), Just(Kind::Docx), Just(Kind::Pdf)];
    (kind, any::<bool>(), 0usize..200, 1usize..40, any::<bool>()).prop_flat_map(|(kind, rich, start, len, upper)| {
        let word = if rich && !matches!(kind, Kind::Pdf) {
            "[A-Za-zÁáÀàẢảÃãẠạĂăÂâĐđÉéÊêÍíÓóÔôƠơÚúƯưÝý0-9]{1,10}"
        } else {
            "[A-Za-z0-9]{1,10}"
        };
        proptest::collection::vec(word, 1..8).prop_map(move |words| Case {
            kind,
            text: words.join(" "),
            start,
            len,
            upper,
        })
    })
}

fn cases() -> Vec<Case> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = case_strategy();
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/search-content");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "search-content-test-secret-0123456789"),
            ("SEARCH_CONTENT_INDEX", "true"),
        ])
        .create()
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn docx_bytes(text: &str) -> Vec<u8> {
    let xml = format!(
        r#"<w:document xmlns:w="x"><w:body><w:p><w:r><w:t>{}</w:t></w:r></w:p></w:body></w:document>"#,
        escape_xml(text)
    );
    let mut buf = Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut buf);
        zw.start_file("word/document.xml", zip::write::SimpleFileOptions::default())
            .unwrap();
        zw.write_all(xml.as_bytes()).unwrap();
        zw.finish().unwrap();
    }
    buf.into_inner()
}

fn pdf_bytes(text: &str) -> Vec<u8> {
    use lopdf::content::{Content, Operation};
    use lopdf::{Document, Object, Stream, dictionary};

    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let font_id = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
    });
    let resources_id = doc.add_object(dictionary! { "Font" => dictionary! { "F1" => font_id } });
    let content = Content {
        operations: vec![
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec!["F1".into(), 24.into()]),
            Operation::new("Td", vec![50.into(), 700.into()]),
            Operation::new("Tj", vec![Object::string_literal(text)]),
            Operation::new("ET", vec![]),
        ],
    };
    let content_id = doc.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages_id, "Contents" => content_id,
    });
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages", "Kids" => vec![page_id.into()], "Count" => 1,
            "Resources" => resources_id, "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        }),
    );
    let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog_id);
    let mut out = Vec::new();
    doc.save_to(&mut out).unwrap();
    out
}

async fn insert_user() -> laravel::Result<i64> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Search', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<i64>()
        .await?
        .expect("user id"))
}

async fn insert_folder(name: &str) -> laravel::Result<i64> {
    db::query!(
        "INSERT INTO folders (name, folder_id, created_at, updated_at) \
         VALUES ({name}, NULL, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM folders WHERE name = {name}")
        .scalar::<i64>()
        .await?
        .expect("folder id"))
}

async fn insert_file(name: &str, path: &str, size: usize, folder_id: i64, user_id: i64) -> laravel::Result<i64> {
    let size_text = size.to_string();
    db::query!(
        "INSERT INTO files (name, path, type, size, folder_id, user_id, created_at, updated_at) \
         VALUES ({name}, {path}, 'document', {size_text}, {folder_id}, {user_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM files WHERE name = {name}")
        .scalar::<i64>()
        .await?
        .expect("file id"))
}

async fn check_case(c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let unique = uuid::Uuid::new_v4();
    let owner = insert_user().await.map_err(e)?;
    let folder = insert_folder(&format!("folder-{unique}")).await.map_err(e)?;

    let (ext, bytes) = match c.kind {
        Kind::Txt => ("txt", c.text.clone().into_bytes()),
        Kind::Docx => ("docx", docx_bytes(&c.text)),
        Kind::Pdf => ("pdf", pdf_bytes(&c.text)),
    };
    let name = format!("file-{unique}.{ext}");
    let path = format!("files/{name}");
    storage::put(&path, Bytes::from(bytes.clone())).await.map_err(e)?;
    let file_id = insert_file(&name, &path, bytes.len(), folder, owner)
        .await
        .map_err(e)?;

    ContentIndexJob { file_id }.handle().await.map_err(e)?;
    // Needle: a slice of the normalized extracted text.
    let normalized: Vec<char> = normalize(&c.text).chars().collect();
    let start = c.start % normalized.len();
    let end = (start + c.len).min(normalized.len());
    let needle: String = normalized[start..end].iter().collect();
    if needle.trim().is_empty() {
        return Ok(());
    }
    let needle = if c.upper { needle.to_uppercase() } else { needle };

    let ids = ContentIndex::matching_file_ids(&needle).await.map_err(e)?;
    if !ids.contains(&file_id) {
        return Err(format!("file {file_id} not found for needle {needle:?}; got {ids:?}"));
    }
    // The whole text must match too.
    let ids = ContentIndex::matching_file_ids(&c.text).await.map_err(e)?;
    if !ids.contains(&file_id) {
        return Err(format!("file {file_id} not found for full text {:?}", c.text));
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 47: Content search matches extracted text
#[test]
fn content_search_matches_extracted_text() {
    let cases = cases();
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let _disk = storage::fake("local").expect("fake disk");
            for (n, c) in cases.iter().enumerate() {
                if let Err(message) = check_case(c).await {
                    panic!("case {n} failed: {message}\ncase: {c:?}");
                }
            }
        }));
}
