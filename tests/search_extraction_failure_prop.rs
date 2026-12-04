//! Property test: one file's extraction failure does not exclude other files
//! from the content index (Req 13.4).
//!
//! Runs the real `ContentIndex::index_file` / `matching_file_ids` against an
//! in-process SQLite database migrated with the application's migrations and
//! a fake local disk (`storage::fake`). Postgres is not used.
//!
//! Each case stores 2..6 indexable files (txt and docx, each with a unique
//! token) plus exactly one file whose extraction fails (corrupt docx, corrupt
//! pdf, or a missing source object), indexes them all in random order, then
//! checks that the failing file has no index row and is never returned by a
//! content search, while every other file is found by its own token.

use std::io::{Cursor, Write};

use app::services::search::ContentIndex;
use laravel::db;
use laravel::storage::{self, Bytes};
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone)]
enum Good {
    Txt,
    Docx,
}

#[derive(Debug, Clone)]
enum Bad {
    CorruptDocx(Vec<u8>),
    CorruptPdf(Vec<u8>),
    MissingDocx,
    MissingTxt,
}

#[derive(Debug, Clone)]
struct Case {
    good: Vec<Good>,
    bad: Bad,
    /// Position of the failing file among the files being indexed.
    bad_pos: usize,
}

fn case_strategy() -> impl Strategy<Value = Case> {
    let good = proptest::collection::vec(prop_oneof![Just(Good::Txt), Just(Good::Docx)], 2..6);
    let bad = prop_oneof![
        proptest::collection::vec(any::<u8>(), 0..128).prop_map(Bad::CorruptDocx),
        proptest::collection::vec(any::<u8>(), 0..128).prop_map(Bad::CorruptPdf),
        Just(Bad::MissingDocx),
        Just(Bad::MissingTxt),
    ];
    (good, bad, 0usize..8).prop_map(|(good, bad, pos)| {
        let bad_pos = pos % (good.len() + 1);
        Case { good, bad, bad_pos }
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/search-extraction-failure");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "search-extraction-failure-test-secret-0123456789"),
            ("SEARCH_CONTENT_INDEX", "true"),
        ])
        .create()
}

fn docx(text: &str) -> Vec<u8> {
    let xml =
        format!(r#"<w:document xmlns:w="x"><w:body><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:body></w:document>"#);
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

async fn insert_file(name: &str, path: &str, folder_id: i64, user_id: i64) -> laravel::Result<i64> {
    db::query!(
        "INSERT INTO files (name, path, type, size, folder_id, user_id, created_at, updated_at) \
         VALUES ({name}, {path}, 'document', '1', {folder_id}, {user_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM files WHERE name = {name}")
        .scalar::<i64>()
        .await?
        .expect("file id"))
}

async fn index_row_count(file_id: i64) -> laravel::Result<i64> {
    Ok(
        db::query!("SELECT COUNT(*) FROM file_contents WHERE file_id = {file_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0),
    )
}

async fn check_case(c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let unique = uuid::Uuid::new_v4().simple().to_string();
    let owner = insert_user().await.map_err(e)?;
    let folder = insert_folder(&format!("folder-{unique}")).await.map_err(e)?;

    // (file id, token) per good file; failing file id; indexing order.
    let mut good_files: Vec<(i64, String)> = Vec::new();
    for (i, g) in c.good.iter().enumerate() {
        let token = format!("tok{unique}g{i}");
        let text = format!("hello {token} world");
        let (ext, bytes) = match g {
            Good::Txt => ("txt", text.into_bytes()),
            Good::Docx => ("docx", docx(&text)),
        };
        let path = format!("files/{unique}-g{i}.{ext}");
        storage::put(&path, Bytes::from(bytes)).await.map_err(e)?;
        let id = insert_file(&format!("good-{unique}-{i}.{ext}"), &path, folder, owner)
            .await
            .map_err(e)?;
        good_files.push((id, token));
    }

    let (bad_ext, bad_bytes): (&str, Option<Vec<u8>>) = match &c.bad {
        Bad::CorruptDocx(b) => ("docx", Some(b.clone())),
        Bad::CorruptPdf(b) => ("pdf", Some(b.clone())),
        Bad::MissingDocx => ("docx", None),
        Bad::MissingTxt => ("txt", None),
    };
    let bad_path = format!("files/{unique}-bad.{bad_ext}");
    if let Some(bytes) = bad_bytes {
        storage::put(&bad_path, Bytes::from(bytes)).await.map_err(e)?;
    }
    let bad_id = insert_file(&format!("bad-{unique}.{bad_ext}"), &bad_path, folder, owner)
        .await
        .map_err(e)?;

    // Index in an order where the failing file sits at `bad_pos`.
    let mut order: Vec<i64> = good_files.iter().map(|(id, _)| *id).collect();
    order.insert(c.bad_pos, bad_id);
    for id in &order {
        let indexed = ContentIndex::index_file(*id)
            .await
            .map_err(|err| format!("index_file({id}) returned an error instead of skipping: {err:?}"))?;
        if (*id == bad_id) == indexed {
            return Err(format!("file {id}: unexpected indexed={indexed} (bad id {bad_id})"));
        }
    }

    // The failing file is excluded from the index.
    if index_row_count(bad_id).await.map_err(e)? != 0 {
        return Err("failing file has a content index row".into());
    }
    // Every other file remains searchable by its own text.
    for (id, token) in &good_files {
        let found = ContentIndex::matching_file_ids(token).await.map_err(e)?;
        if found != vec![*id] {
            return Err(format!("token {token}: expected [{id}], got {found:?}"));
        }
    }
    // The failing file is never returned, whatever is searched.
    let found = ContentIndex::matching_file_ids(&format!("tok{unique}"))
        .await
        .map_err(e)?;
    if found.contains(&bad_id) {
        return Err("failing file returned by content search".into());
    }
    let mut expected: Vec<i64> = good_files.iter().map(|(id, _)| *id).collect();
    let mut got = found;
    expected.sort_unstable();
    got.sort_unstable();
    if got != expected {
        return Err(format!("common-prefix search expected {expected:?}, got {got:?}"));
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 48: A single file's extraction failure does not exclude other files
#[test]
fn single_extraction_failure_does_not_exclude_other_files() {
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
