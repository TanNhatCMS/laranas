# Kế hoạch: Chunk store, Delta Sync và đồng bộ thời gian thực cho LaraNAS

Nguồn: tài liệu kiến trúc kiểu Google Drive / Dropbox (tách metadata khỏi blob, chia
chunk, dedup, optimistic locking, đẩy sự kiện). Plan này **chuyển kiến trúc đó vào
LaraNAS đang có**, không viết lại từ đầu.

## 0. Hiện trạng và chỗ lệch so với tài liệu

| Tài liệu | LaraNAS hôm nay | Quyết định |
| --- | --- | --- |
| Bảng `nodes` (file + folder chung một cây) | `folders` + `files` riêng, quyền Spatie theo `Folder.{id}` | **Giữ nguyên** `folders`/`files`. Gộp thành `nodes` là đập lại toàn bộ quyền, search, trash, share — không đáng. |
| `nodes.current_version` | `file_versions` (bản cũ, mỗi bản là **một object đầy đủ**) | Thêm `files.version` (số nguyên, tăng mỗi lần đổi) làm etag. |
| `file_versions` + `version_chunks` | `file_versions(storage_path, content_hash)` | Thêm `version_chunks` + bảng `blobs`; bản cũ chuyển dần sang manifest chunk. |
| Block storage địa chỉ hóa theo nội dung | Object theo tên file trên nhiều disk (`storage_disks`, `placement_rules`) | Chunk lưu ở `chunks/{hash[0..2]}/{hash[2..4]}/{hash}` trên disk do placement chọn. |
| Upload chia mảnh | `upload_sessions` + `upload_session_parts` (resume theo index, ghép lại thành 1 object) | Giữ cho client cũ; luồng mới dùng chunk theo hash. Gỡ dần sau khi web chuyển xong. |
| Kafka / PubSub | Queue `database`/Redis; framework có `broadcast` + Reverb | **Không dùng Kafka.** Dùng bảng nhật ký `changes` (bền, có cursor) + broadcast làm tín hiệu. |
| WebSocket | Reverb theo docs `laravel-rust` 0.3 chỉ dành cho dev, production trỏ Laravel Cloud | Đường chính là **long-poll** `GET /changes?cursor=&wait=25`; WebSocket là tùy chọn. |
| Client desktop (watcher, SQLite) | Chỉ có web (Inertia/React) | Ngoài phạm vi repo này; plan chỉ định nghĩa API cho nó. |

Nguyên tắc giữ nguyên: envelope `{success,message,data}` + 400 (luật dự án), route trong
nhóm `web` dưới `/api/v1`, `JwtAuth`, `check_folder_permission`, quota tính theo **kích
thước logic** (người dùng không được "giảm quota" nhờ dedup), migration forward-only.

## 1. Lược đồ (migration mới, forward-only)

```
blobs                                   -- một chunk vật lý
  hash          CHAR(64) PRIMARY KEY    -- SHA-256 của bytes gốc (chưa nén)
  size          INTEGER NOT NULL        -- byte gốc, ≤ CHUNK_MAX_BYTES
  disk_id       FK storage_disks
  storage_path  VARCHAR NOT NULL
  encoding      VARCHAR DEFAULT 'identity'   -- 'zstd' ở pha 6
  ref_count     INTEGER NOT NULL DEFAULT 0
  orphaned_at   TIMESTAMP NULL          -- ref_count về 0 lúc nào (GC có ân hạn)
  last_read_at  TIMESTAMP NULL          -- cho phân tầng lạnh
  created_at, updated_at

version_chunks                           -- manifest có thứ tự của một phiên bản
  file_version_id  FK file_versions ON DELETE CASCADE
  chunk_index      INTEGER
  chunk_hash       CHAR(64) FK blobs(hash)
  chunk_size       INTEGER
  PRIMARY KEY (file_version_id, chunk_index)
  INDEX (chunk_hash)

files            + version BIGINT NOT NULL DEFAULT 1      -- etag cho optimistic lock
                 + checksum_sha256 CHAR(64) NULL          -- của nội dung hiện tại
file_versions    + storage_path NULLABLE (bản manifest không có object riêng)
                 + chunked BOOLEAN DEFAULT false

changes                                  -- nhật ký thay đổi, nguồn sự thật cho sync
  id          BIGSERIAL PRIMARY KEY      -- chính là cursor
  folder_id   FK folders                 -- để lọc theo quyền
  item_type   'file' | 'folder'
  item_id     BIGINT
  action      'created'|'updated'|'renamed'|'moved'|'trashed'|'restored'|'deleted'
  version     BIGINT NULL
  actor_id    FK users, device_id VARCHAR NULL
  created_at
  INDEX (folder_id, id)

devices                                  -- pha 5, để đặt tên bản xung đột và lọc "tự mình"
  id uuid, user_id, name, last_seen_at
```

Bản ghi `files` hiện tại **vẫn giữ một object đầy đủ** (`files.path`): thumbnail,
content index, `/view/{base64}`, presigned S3 và tải xuống đều đọc nó. Chunk store là
nơi lưu **lịch sử phiên bản** và nguồn để client tải delta. (Pha 7 mới cân nhắc bỏ
object đầy đủ, xem phần rủi ro.)

## 2. Luồng upload / delta sync (server)

Module handler mới theo luật "resource-oriented":
`src/http/handlers/{chunk_negotiations,chunks,file_commits,file_manifests,changes}.rs`,
service `src/services/chunk_store.rs`, `src/services/sync_commits.rs`, `src/services/changes.rs`.

1. `POST /api/v1/chunk-negotiations` (store)
   `{folder_id, file_id?, name, size, checksum_sha256, base_version?, chunks:[{hash,size}]}`
   - Kiểm quyền ghi folder, quota theo `size`, giới hạn `UPLOAD_MAX_SIZE_MB`, mỗi chunk
     `1 ≤ size ≤ CHUNK_MAX_BYTES` (8 MiB), tổng size khớp.
   - Trả `{negotiation_id, missing:[hash...], expires_at}`. Lưu tạm trong bảng
     `chunk_negotiations` (hoặc tái dùng `upload_sessions` với cột `manifest JSON`).
   - **Chống dò hash:** `missing` chỉ loại bỏ những hash mà *chính người dùng này* đã
     có quyền đọc (có trong một version của file họ đọc được). Hash có ở người khác
     vẫn bị báo "missing" → client phải gửi bytes (chứng minh sở hữu); server nhận,
     thấy blob đã có thì bỏ bytes, chỉ tăng tham chiếu. Vẫn dedup vật lý toàn cục mà
     không lộ "ai có file gì".
2. `PUT /api/v1/chunks/{hash}` (store, body nhị phân, ≤ 8 MiB)
   - Server tự tính SHA-256, sai thì 400. Hash phải thuộc một negotiation còn hạn của user.
   - `INSERT ... ON CONFLICT (hash) DO NOTHING`; ghi object trước, hàng DB sau (object
     mồ côi được GC dọn). Idempotent → client retry thoải mái, thay cho resume theo index.
3. `POST /api/v1/file-commits` (store) `{negotiation_id, base_version?, on_conflict: "reject"|"copy"}`
   - Trong 1 transaction: `SELECT ... FOR UPDATE` file; nếu `base_version` ≠
     `files.version` → **409** `{success:false, message, data:{current_version}}`
     (hoặc `on_conflict=copy`: tạo file mới tên `Tên (bản xung đột - {thiết bị} {ngày}).ext`).
   - Đủ blob → tạo `file_versions(chunked=true)` + `version_chunks`, tăng `ref_count`,
     `files.version += 1`, cập nhật `size`, `checksum_sha256`, quota (delta logic),
     ghi một dòng `changes`. Sau commit: ghép chunk thành object đầy đủ cho `files.path`
     (stream, dùng lại `write_stream` của `upload_sessions`), queue thumbnail/index như cũ.
4. `GET /api/v1/files/{id}/manifest?version=` → `{version, checksum, chunks:[{hash,size}]}`.
5. `GET /api/v1/chunks/{hash}` → bytes (hoặc redirect URL ký `url_signing` / presigned S3).
   Chỉ cho phép nếu user đọc được ít nhất một file có version tham chiếu hash đó.

**Optimistic lock cho mọi thao tác metadata**: `files::update` (đổi tên), di chuyển,
`FileVersionService::replace/restore`, `upload_sessions::complete_replace`, trash/restore
đều `version += 1` và ghi `changes`. Nhận `If-Match`/`base_version` tùy chọn; có mà sai → 409.
Folder không cần version riêng ở pha đầu (đổi tên folder chỉ ghi `changes`).

## 3. Chia chunk phía client

- **Web (React)**: `resources/js/lib/chunker.ts` — FastCDC (gear rolling hash),
  min 1 MiB / avg 4 MiB / max 8 MiB, chạy trong Web Worker, SHA-256 bằng
  `crypto.subtle.digest` theo từng chunk; checksum cả file tính tăng dần (thư viện hash
  streaming, vì `subtle` không có update). Gửi song song 3–4 chunk, retry theo hash.
- Server **không quan tâm** client cắt cố định hay CDC: chỉ kiểm hash và giới hạn size.
  Nhờ vậy client desktop sau này tự chọn thuật toán, miễn cùng tham số để dedup tốt.
- Tham số CDC trả về trong `GET /api/v1/sync/config` để mọi client dùng chung.

## 4. Đồng bộ xuống và thông báo

- `GET /api/v1/changes?cursor=<id>&wait=25` (index): trả các dòng `changes` có
  `id > cursor` thuộc folder user đọc được (lọc bằng tập folder id từ wrapper quyền,
  cache theo request), tối đa 500, kèm `next_cursor`. Không có gì thì giữ request tới
  `wait` giây (≤ 25 < `SERVER_IDLE_TIMEOUT` 75) rồi trả rỗng. `cursor` quá cũ (đã bị
  prune) → 410, client làm full resync.
- `GET /api/v1/changes/start-cursor` → cursor hiện tại (để client bắt đầu).
- Tín hiệu nhanh (tùy chọn, pha 5): event `#[event(broadcast(private = "folder.{folder_id}"))]`
  `FolderChanged {folder_id, cursor}` phát **sau commit** (docs broadcasting: "Queues and
  transactions"); kênh ủy quyền qua `check_folder_permission` trong `src/routes/channels.rs`.
  Payload chỉ là "có thay đổi, cursor X" → client vẫn gọi `/changes`, nên mất sự kiện
  không mất dữ liệu.
- Web: trang `/my-drive` long-poll khi tab đang hiện, gặp thay đổi trong folder đang xem
  thì `router.reload({ only: [...] })`. Đây là cái người dùng thấy ngay: hai tab/hai máy
  tự cập nhật.
- Prune `changes` cũ hơn `CHANGES_RETENTION_DAYS` (mặc định 30) qua scheduler.

## 5. GC, phân tầng lạnh, nén

- **GC blob**: giảm `ref_count` trong cùng transaction xóa version (prune theo
  `MAX_FILE_VERSIONS`, xóa vĩnh viễn, purge trash). Về 0 → đặt `orphaned_at`. Job hằng
  ngày xóa blob có `ref_count=0 AND orphaned_at < now()-24h` (ân hạn cho upload đang chạy)
  và **kiểm tra lại không có `version_chunks` trỏ tới** trước khi xóa. Job đối soát hằng
  tuần tính lại `ref_count` từ `version_chunks` và quét object `chunks/` không có hàng DB.
- **Phân tầng**: thêm `storage_disks.tier` (`hot`|`cold`, mặc định `hot`). Job
  `laranas:chunks:tier` chuyển blob chỉ thuộc version không phải hiện tại, `last_read_at`
  cũ hơn `CHUNK_COLD_AFTER_DAYS` (60) sang disk `cold` — dùng lại cơ chế copy-verify-switch
  của `disk_migration`. Đọc blob lạnh vẫn chạy bình thường (chỉ chậm hơn).
- **Nén** (pha 6): nén zstd khi lưu nếu nhỏ hơn ≥ 10 %, ghi `encoding`; hash luôn tính trên
  bytes gốc. Truyền tải nén để `Content-Encoding` của HTTP lo.

## 6. Các pha triển khai

Mỗi pha merge được độc lập, có test, `cargo clippy` 0 cảnh báo.

| Pha | Nội dung | Kết quả kiểm chứng |
| --- | --- | --- |
| **P1 Chunk store** | Migration `blobs`, `version_chunks`, cột mới ở `files`/`file_versions`; `ChunkStore` (put/get/exists theo hash, ref_count, đường dẫn); factory/helper test | Test: put cùng hash 2 lần → 1 object, ref đúng; hash sai → lỗi |
| **P2 Version = manifest** | `FileVersionService::replace/restore` lưu bản cũ thành chunk (cắt cố định 4 MiB phía server); restore ghép từ chunk; prune giảm ref; lệnh `laranas:chunks:backfill` chuyển `file_versions` cũ (idempotent, theo lô) | Feature test replace/restore như cũ vẫn xanh; 2 version gần giống nhau chia sẻ chunk |
| **P3 Optimistic lock + changes** | `files.version`, bảng `changes`, ghi ở mọi đường thay đổi file/folder; 409 khi `base_version` sai; `GET /changes` (chưa long-poll) | Test: hai cập nhật cùng `base_version` → một 200, một 409; mỗi thao tác ra đúng 1 dòng changes; user không có quyền không thấy changes |
| **P4 API delta upload** | negotiation / chunks / file-commits / manifest / tải chunk; chống dò hash; `on_conflict=copy` | Test: lần 2 chỉ phải gửi chunk đổi; user B không biết được chunk của A tồn tại; commit thiếu chunk → 400 |
| **P5 Web client + realtime** | `chunker.ts` (FastCDC, Worker), uploader mới trong `BrowserShell`, long-poll `/changes` làm mới danh sách; broadcast event tùy chọn | Vitest cho chunker (chèn byte đầu file chỉ đổi 1–2 chunk), test uploader; thử tay 2 tab |
| **P6 GC, tier, nén** | Job GC + đối soát, `storage_disks.tier`, job chuyển lạnh, zstd | Test job trực tiếp (luật dự án), object mồ côi bị dọn, blob đang dùng không bị xóa |
| **P7 Dọn dẹp** | Web bỏ `upload_sessions`; quyết định có bỏ object đầy đủ của file hiện tại không; cập nhật `AGENTS.md`, `.env.example` | Đã làm: delta nhận `relative_path`, file rỗng, file mới ghi theo luồng (không giới hạn 64 MiB); web chỉ dùng delta (SHA-256 JS khi không có `crypto.subtle`); trang `/admin/disks` đặt tier. **Giữ** object đầy đủ (xem rủi ro 1) |

Biến môi trường mới (ghi vào `.env.example`): `CHUNK_MAX_BYTES`, `CHUNK_AVG_BYTES`,
`CHANGES_RETENTION_DAYS`, `CHANGES_LONGPOLL_SECONDS`, `CHUNK_GC_GRACE_HOURS`,
`CHUNK_COLD_AFTER_DAYS`.

## 7. Rủi ro và điểm cần chốt

1. **Lưu gấp đôi bản hiện tại** (object đầy đủ + chunk) — đổi lấy việc không phải sửa
   thumbnail/preview/presigned. Chỉ chunk hóa bản *hiện tại* khi nó trở thành bản cũ ⇒
   hiện tại không gấp đôi; chỉ gấp đôi trong P4 (commit mới). Có thể chấp nhận.
   **Chốt ở P7: giữ object đầy đủ.** Bỏ nó buộc thumbnail, preview, `/view`, presigned S3,
   content index và di chuyển disk phải ghép từ chunk; lợi ích (bớt bản sao của file tải qua
   delta) không đáng so với rủi ro. `CHUNK_MAX_BYTES`, `CHUNK_AVG_BYTES`,
   `CHANGES_LONGPOLL_SECONDS` giữ là hằng số trong code (mọi client phải cắt chunk giống nhau).
2. **Reverb không dành cho production** theo docs framework → long-poll là đường chính.
3. **Hiệu năng lọc `/changes` theo quyền** khi user có rất nhiều folder: cần tập folder id
   đọc được; nếu chậm, thêm bảng `change_recipients(user_id, change_id)` fan-out lúc ghi.
4. **S3 với hàng triệu object nhỏ**: chunk 4 MiB trung bình là ổn; file < 1 MiB vẫn là 1 chunk.
5. **Dedup chéo người dùng** chỉ ở mức vật lý (mục 2.1); nếu yêu cầu mã hóa theo người
   dùng sau này thì dedup chéo phải tắt.
6. Client desktop (watcher + SQLite + atomic rename) là dự án riêng; API ở P3–P4 là hợp
   đồng cho nó.
