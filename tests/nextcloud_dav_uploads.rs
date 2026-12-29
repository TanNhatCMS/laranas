//! NC-7 (docs/spec-nextcloud-compat.md): tải lên chia mảnh kiểu cũ qua collection
//! `uploads/{user}/{key}` — MKCOL, PROPFIND các mảnh đã nhận, PUT mảnh (mỗi mảnh 15 MiB
//! thành các phần 5 MiB), MOVE `.file` ghép thành file, DELETE hủy giữa chừng.
//!
//! Kích thước mảnh dùng đúng của spec (15 MiB) thay vì mảnh nhỏ: cỡ mảnh là hằng số
//! `CHUNKED_UPLOAD_MAX_SIZE` mà server quảng bá cho client, không cấu hình được, và bài
//! toán ánh xạ "mảnh → phần 5 MiB" chỉ có ý nghĩa với mảnh đủ lớn.
mod support;

use app::models::{File, Folder, UploadSession, User};
use app::services::file_disk;
use app::services::file_versions::FileVersionService;
use app::services::nextcloud::app_tokens::AppTokenService;
use app::services::nextcloud::dav::paths;
use app::services::upload_sessions::UploadSessionService;

use base64::Engine as _;
use laravel::http::Method;
use laravel::model::create;
use laravel::storage::{self, Bytes};
use laravel::testing::{TestRequest, TestResponse, prelude::*};
use serde_json::json;

const MIB: i64 = 1024 * 1024;
const PART: i64 = 5 * MIB;
const CHUNK: i64 = 15 * MIB;
const DAV: &str = "/remote.php/dav";

fn basic(login: &str, password: &str) -> String {
    let credentials = format!("{login}:{password}");
    format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(credentials)
    )
}

fn dav(app: &Application, method: &str, uri: impl AsRef<str>) -> TestRequest {
    app.request(Method::from_bytes(method.as_bytes()).expect("HTTP method"), uri)
}

async fn auth_of(user: &User) -> laravel::Result<String> {
    let password = AppTokenService::issue(user, "Nextcloud-android/35.2.0").await?.password;
    Ok(basic(&user.username, &password))
}

async fn folder(parent: Option<&Folder>, name: &str) -> laravel::Result<Folder> {
    create!(Folder {
        name: name.to_string(),
        folder_id: parent.map(|parent| parent.id),
    })
    .await
}

async fn propfind(app: &Application, auth: &str, uri: impl AsRef<str>, depth: &str) -> TestResponse {
    dav(app, "PROPFIND", uri)
        .header("authorization", auth)
        .header("depth", depth)
        .await
}

/// Nội dung kỳ vọng của file ghép: mỗi phần 5 MiB được lấp đầy bằng một byte riêng để phát
/// hiện lệch thứ tự khi ghép.
fn expected_file(total: i64) -> Vec<u8> {
    let count = (total + PART - 1) / PART;
    let mut out = Vec::with_capacity(total as usize);
    for part in 0..count {
        let len = (((part + 1) * PART).min(total) - part * PART) as usize;
        out.extend(vec![part as u8; len]);
    }
    out
}

/// Mảnh `index` (từ 1) cắt ra từ nội dung kỳ vọng: mỗi mảnh 15 MiB, mảnh cuối là phần dư.
fn chunk_of(file: &[u8], index: i64) -> Vec<u8> {
    let start = ((index - 1) * CHUNK) as usize;
    let end = ((index * CHUNK) as usize).min(file.len());
    file[start..end].to_vec()
}

/// URL bảng upload của client; key là md5 của file nên luôn là 32 ký tự hex.
fn uploads_uri(user: &User, key: &str) -> String {
    format!("{DAV}/uploads/{}/{}", user.username, key)
}

fn destination_uri(user: &User, name: &str) -> String {
    format!("http://localhost{DAV}/files/{}/Documents/{name}", user.username)
}

async fn mkcol(app: &Application, auth: &str, uri: &str, dest: &str) -> TestResponse {
    dav(app, "MKCOL", uri)
        .header("authorization", auth)
        .header("destination", dest)
        .await
}

async fn put_chunk(
    app: &Application,
    auth: &str,
    uri: &str,
    dest: &str,
    index: i64,
    bytes: Vec<u8>,
    total: i64,
) -> TestResponse {
    dav(app, "PUT", format!("{uri}/{index:06}"))
        .header("authorization", auth)
        .header("destination", dest)
        .header("oc-total-length", total.to_string())
        .body(bytes)
        .await
}

async fn move_assembled(app: &Application, auth: &str, uri: &str, dest: &str) -> TestResponse {
    dav(app, "MOVE", format!("{uri}/.file"))
        .header("authorization", auth)
        .header("destination", dest)
        .header("overwrite", "T")
        .await
}

/// File đích sau khi ghép cùng nội dung object của nó.
async fn assembled(file_id: u64) -> laravel::Result<(File, Vec<u8>)> {
    let file = File::find_alive(file_id).await?.expect("file sau khi ghép");
    let path = file.path.clone().expect("object path");
    let bytes = file_disk::get(file.disk_id, &path)
        .await
        .map_err(|error| laravel::Error::msg(error.to_string()))?;
    Ok((file, bytes.to_vec()))
}

#[laravel::test]
async fn three_chunks_assemble_into_one_file_in_order(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let owner = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    folder(Some(&home), "Documents").await?;
    let auth = auth_of(&owner).await?;
    let key = "d41d8cd98f00b204e9800998ecf8427e";
    let table = uploads_uri(&owner, key);
    let dest = destination_uri(&owner, "big.bin");
    let total = 40 * MIB;
    let file = expected_file(total);

    // MKCOL chưa ghi DB: 201, và PROPFIND ngay sau đó là bảng upload rỗng (client đọc bảng
    // này để resume nên nó phải thành công cả khi chưa có mảnh nào).
    mkcol(&app, &auth, &table, &dest).await.assert_status(201);
    let listed = propfind(&app, &auth, &table, "1").await;
    listed.assert_status(207);
    assert!(
        !listed.text().contains("getcontentlength"),
        "chưa có mảnh nào thì không có kích thước: {}",
        listed.text()
    );

    for index in 1..=3 {
        put_chunk(&app, &auth, &table, &dest, index, chunk_of(&file, index), total)
            .await
            .assert_status(201);
    }
    // Client PROPFIND lại giữa chừng để biết phải gửi tiếp mảnh nào.
    let listed = propfind(&app, &auth, &table, "1").await.text();
    assert_eq!(listed.matches("<d:response>").count(), 4, "thư mục + 3 mảnh: {listed}");
    for (index, size) in [(1, 15 * MIB), (2, 15 * MIB), (3, 10 * MIB)] {
        assert!(listed.contains(&format!("{index:06}")), "{listed}");
        assert!(
            listed.contains(&format!("<d:getcontentlength>{size}</d:getcontentlength>")),
            "mảnh {index} phải có kích thước {size}: {listed}"
        );
    }

    let mtime = 1_800_000_000i64;
    let res = dav(&app, "MOVE", format!("{table}/.file"))
        .header("authorization", &auth)
        .header("destination", &dest)
        .header("overwrite", "T")
        .header("x-oc-mtime", mtime.to_string())
        .await;
    res.assert_status(201);
    let etag = res.header("etag").expect("etag").to_string();
    res.assert_header_present("oc-etag");
    res.assert_header("x-oc-mtime", "accepted");
    assert!(etag.starts_with('"') && etag.ends_with('"'), "{etag}");

    let stored = File::query()
        .filter(File::name.eq("big.bin"))
        .first()
        .await?
        .expect("file ghép phải có trong DB");
    res.assert_header("oc-fileid", &format!("{:08}laranas", stored.id));
    assert_eq!(
        (stored.size, stored.file_type.as_str()),
        (total, "file"),
        "đuôi .bin không thuộc nhóm nhận diện nên là `file`"
    );
    assert_eq!(stored.updated_at.as_second(), mtime, "X-OC-Mtime phải được áp dụng");
    assert_eq!(etag, format!("\"{}v{}\"", stored.id, stored.version));

    let (_, bytes) = assembled(stored.id).await?;
    assert_eq!(bytes, file, "nội dung ghép phải đúng thứ tự các phần");

    // Phiên đã xong: mảnh tạm được dọn, phiên được đánh dấu completed, nhật ký và changes
    // đúng như đường upload của web.
    let session = UploadSession::query().first().await?.expect("phiên còn hàng");
    assert_eq!(session.status, "completed");
    app.assert_database_count("upload_session_parts", 0).await;
    app.assert_database_has(
        "activity_log",
        json!({ "description": "created", "subject_id": stored.id.to_string() }),
    )
    .await;
    app.assert_database_has(
        "changes",
        json!({ "item_type": "file", "item_id": stored.id, "action": "created" }),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn wrong_oc_total_length_or_chunk_size_is_rejected(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let owner = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    folder(Some(&home), "Documents").await?;
    let auth = auth_of(&owner).await?;
    let key = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let table = uploads_uri(&owner, key);
    let dest = destination_uri(&owner, "small.txt");

    mkcol(&app, &auth, &table, &dest).await.assert_status(201);

    // Tổng khai báo 5 byte nhưng mảnh chỉ 3 byte: 400 và KHÔNG để lại phiên nào.
    put_chunk(&app, &auth, &table, &dest, 1, vec![b'x'; 3], 5)
        .await
        .assert_status(400);
    app.assert_database_count("upload_sessions", 0).await;

    // Mảnh đúng cỡ thì phiên được tạo từ mảnh đầu tiên.
    put_chunk(&app, &auth, &table, &dest, 1, vec![b'a'; 5], 5)
        .await
        .assert_status(201);

    // MOVE khai báo tổng khác với các mảnh đã nhận: 400, phiên còn nguyên để thử lại.
    dav(&app, "MOVE", format!("{table}/.file"))
        .header("authorization", &auth)
        .header("destination", &dest)
        .header("oc-total-length", "9")
        .await
        .assert_status(400);
    let session = UploadSession::query().first().await?.expect("phiên còn nguyên");
    assert_eq!(session.status, "in_progress");

    // MOVE không khai báo tổng thì ghép luôn: 201 với nội dung 5 byte.
    move_assembled(&app, &auth, &table, &dest).await.assert_status(201);
    let stored = File::query()
        .filter(File::name.eq("small.txt"))
        .first()
        .await?
        .expect("file");
    assert_eq!(stored.size, 5);
    let (_, bytes) = assembled(stored.id).await?;
    assert_eq!(bytes, b"aaaaa");
    Ok(())
}

#[laravel::test]
async fn propfind_lists_only_complete_chunks_so_the_client_resumes_safely(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let owner = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    folder(Some(&home), "Documents").await?;
    let auth = auth_of(&owner).await?;
    let key = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let table = uploads_uri(&owner, key);

    // Phiên nhỏ (mảnh 000001 gồm 2 phần 512 byte) dựng qua factory để thử trường hợp mảnh
    // dở: một phần đã tới nơi nhưng mảnh chưa đủ thì PROPFIND không được liệt kê — nếu liệt
    // kê, client sẽ cộng nhầm số byte đã có và resume sai vị trí.
    let owner_id = owner.id;
    let home_id = home.id;
    let dav_key = key.to_string();
    let session = UploadSession::factory()
        .state(move |row, _| {
            row.user_id(owner_id)
                .folder_id(home_id)
                .file_name("gap.bin".to_string())
                .declared_size(1024)
                .part_size(512)
                .dav_key(Some(dav_key.clone()))
        })
        .create()
        .await?;

    let listed = propfind(&app, &auth, &table, "1").await.text();
    assert!(!listed.contains("000001"), "mảnh chưa đủ phần phải bị ẩn: {listed}");

    // Phần được ghi qua đúng đường `put_part` (vừa có object vừa có hàng `upload_session_parts`).
    UploadSessionService::put_part(session.id, owner.id, 0, Bytes::from(vec![0u8; 512]))
        .await
        .expect("ghi phần 0");
    let listed = propfind(&app, &auth, &table, "1").await.text();
    assert!(!listed.contains("000001"), "thiếu phần 1 thì mảnh chưa đủ: {listed}");

    UploadSessionService::put_part(session.id, owner.id, 1, Bytes::from(vec![1u8; 512]))
        .await
        .expect("ghi phần 1");
    let listed = propfind(&app, &auth, &table, "1").await.text();
    assert!(listed.contains("000001"), "đủ hai phần thì mảnh hiện ra: {listed}");
    assert!(
        listed.contains("<d:getcontentlength>1024</d:getcontentlength>"),
        "{listed}"
    );
    Ok(())
}

#[laravel::test]
async fn cancelling_midway_frees_the_key_for_a_fresh_upload(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let owner = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    folder(Some(&home), "Documents").await?;
    let auth = auth_of(&owner).await?;
    let key = "cccccccccccccccccccccccccccccccc";
    let table = uploads_uri(&owner, key);
    let dest = destination_uri(&owner, "big.bin");
    let total = 40 * MIB;
    let file = expected_file(total);

    mkcol(&app, &auth, &table, &dest).await.assert_status(201);
    put_chunk(&app, &auth, &table, &dest, 1, chunk_of(&file, 1), total)
        .await
        .assert_status(201);

    // Hủy giữa chừng: phiên expired, mảnh tạm được xóa sạch.
    dav(&app, "DELETE", &table)
        .header("authorization", &auth)
        .await
        .assert_status(204);
    let session = UploadSession::query().first().await?.expect("phiên còn hàng");
    assert_eq!(session.status, "expired");
    app.assert_database_count("upload_session_parts", 0).await;

    // Hủy lần nữa thì không còn gì để hủy: 404.
    dav(&app, "DELETE", &table)
        .header("authorization", &auth)
        .await
        .assert_not_found();

    // Tải lại từ đầu vẫn hoạt động (key được phiên cũ nhường lại) và ghép ra nội dung đúng.
    mkcol(&app, &auth, &table, &dest).await.assert_status(201);
    for index in 1..=3 {
        put_chunk(&app, &auth, &table, &dest, index, chunk_of(&file, index), total)
            .await
            .assert_status(201);
    }
    move_assembled(&app, &auth, &table, &dest).await.assert_status(201);
    let stored = File::query()
        .filter(File::name.eq("big.bin"))
        .first()
        .await?
        .expect("file");
    let (_, bytes) = assembled(stored.id).await?;
    assert_eq!(bytes, file);
    Ok(())
}

#[laravel::test]
async fn uploads_of_another_account_or_without_create_permission_are_refused(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let owner = User::factory().create().await?;
    let home = support::root_folder().await?;
    let documents = folder(Some(&home), "Documents").await?;
    let key = "dddddddddddddddddddddddddddddddd";
    let table = uploads_uri(&owner, key);
    let dest = destination_uri(&owner, "big.bin");

    // Tài khoản khác dùng namespace upload của owner: 404, không lộ sự tồn tại.
    let stranger = User::factory().create().await?;
    let stranger_auth = auth_of(&stranger).await?;
    for method in ["MKCOL", "PROPFIND", "DELETE"] {
        dav(&app, method, &table)
            .header("authorization", &stranger_auth)
            .await
            .assert_not_found();
    }
    dav(&app, "PUT", format!("{table}/000001"))
        .header("authorization", &stranger_auth)
        .header("destination", &dest)
        .header("oc-total-length", "10")
        .body(vec![0u8; 10])
        .await
        .assert_not_found();

    // Viewer chỉ đọc được: mảnh đầu tạo phiên cần quyền `create` ở thư mục đích → 403.
    documents.init_authored_folder().await?;
    let viewer = User::factory().create().await?;
    documents.assign_roles_to_user(&viewer, "viewer").await?;
    let viewer_auth = auth_of(&viewer).await?;
    let viewer_table = uploads_uri(&viewer, "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee");
    let viewer_dest = destination_uri(&viewer, "big.bin");
    mkcol(&app, &viewer_auth, &viewer_table, &viewer_dest)
        .await
        .assert_status(201);
    dav(&app, "PUT", format!("{viewer_table}/000001"))
        .header("authorization", &viewer_auth)
        .header("destination", &viewer_dest)
        .header("oc-total-length", "10")
        .body(vec![7u8; 10])
        .await
        .assert_forbidden();
    // Không có phiên nào được tạo, MOVE cũng không có gì để ghép.
    app.assert_database_count("upload_sessions", 0).await;
    dav(&app, "MOVE", format!("{viewer_table}/.file"))
        .header("authorization", &viewer_auth)
        .header("destination", &viewer_dest)
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn assembling_onto_taken_names_and_overwrite_follows_the_write_rules(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let owner = User::factory().admin().create().await?;
    let home = support::root_folder().await?;
    let documents = folder(Some(&home), "Documents").await?;
    let auth = auth_of(&owner).await?;
    let total = 15 * MIB;
    let file = expected_file(total);
    let key = "ffffffffffffffffffffffffffffffff";
    let table = uploads_uri(&owner, key);

    // Tên đang bị một thư mục chiếm: 409. Tên nằm trong thùng rác: 409 — unique
    // `(folder_id, name)` của bảng files tính cả hàng đã xóa mềm, nên nếu ghép đè thì lỗi
    // DB thành 500 thay vì 409 rõ ràng.
    folder(Some(&documents), "Thư mục").await?;
    let trashed = create!(File {
        name: Some("trashed.txt".to_string()),
        path: Some("files/trashed.txt".to_string()),
        file_type: "document".to_string(),
        size: 3,
        folder_id: documents.id,
        user_id: owner.id,
    })
    .await?;
    let mut trashed = trashed;
    trashed.soft_delete().await?;

    let dest = destination_uri(&owner, "big.bin");
    mkcol(&app, &auth, &table, &dest).await.assert_status(201);
    put_chunk(&app, &auth, &table, &dest, 1, chunk_of(&file, 1), total)
        .await
        .assert_status(201);

    // Header chỉ nhận visible ASCII nên tên đích có dấu phải được percent-encode — server
    // tự giải mã từng đoạn khi đọc header Destination.
    let taken_folder = format!(
        "http://localhost{DAV}/files/{}/Documents/{}",
        owner.username,
        paths::percent_encode("Thư mục")
    );
    dav(&app, "MOVE", format!("{table}/.file"))
        .header("authorization", &auth)
        .header("destination", &taken_folder)
        .await
        .assert_status(409);
    dav(&app, "MOVE", format!("{table}/.file"))
        .header("authorization", &auth)
        .header("destination", destination_uri(&owner, "trashed.txt"))
        .await
        .assert_status(409);

    // Đích trống: 201 kèm ETag khớp hàng vừa tạo.
    let res = move_assembled(&app, &auth, &table, &dest).await;
    res.assert_status(201);
    let created = File::query()
        .filter(File::name.eq("big.bin"))
        .first()
        .await?
        .expect("file mới");
    res.assert_header("etag", &format!("\"{}v{}\"", created.id, created.version));

    // Tải đè (key được phiên completed nhường lại): 204, nội dung mới thay thế và nội dung
    // cũ được giữ lại thành một phiên bản qua File_Version.
    let next = expected_file(total + MIB);
    mkcol(&app, &auth, &table, &dest).await.assert_status(201);
    for index in 1..=2 {
        put_chunk(&app, &auth, &table, &dest, index, chunk_of(&next, index), total + MIB)
            .await
            .assert_status(201);
    }
    move_assembled(&app, &auth, &table, &dest).await.assert_status(204);

    let replaced = File::find_alive(created.id).await?.expect("vẫn là cùng một file");
    assert_eq!(replaced.size, total + MIB);
    let (_, bytes) = assembled(replaced.id).await?;
    assert_eq!(bytes, next);
    let versions = FileVersionService::list(replaced.id).await?;
    assert_eq!(versions.len(), 1, "nội dung cũ phải thành một phiên bản");
    assert_eq!(versions[0].size, total);
    Ok(())
}
