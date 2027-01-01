# Đặc tả: ứng dụng Nextcloud Android kết nối vào LaraNAS

Trạng thái: **đã duyệt thiết kế** (2026-12-26), đang triển khai theo
[ke-hoach-nextcloud-compat.md](ke-hoach-nextcloud-compat.md).

## 1. Mục tiêu

Mở thêm một lớp API tương thích với Nextcloud để **ứng dụng Nextcloud Android chính thức**
đăng nhập và làm việc với dữ liệu của LaraNAS như với một server Nextcloud. Lớp này **không
thay đổi** API hiện có (`/api/v1/*`, envelope `{success, message?, data?}`, JWT 2-token).

Client mục tiêu: Nextcloud Android `35.2.0 Alpha 51`, thư viện `android-library` tại commit
`093892600f` mà app ghim. Hợp đồng ở tài liệu này được đọc trực tiếp từ source của client và
của server tham chiếu, không suy từ các bản Nextcloud cũ.

Nguồn tham chiếu nằm ngoài repo, trong `reference/` (bị gitignore):

| Nguồn | Bản |
| --- | --- |
| `reference/nextcloud` | server `36.0.0 dev`, commit `4390581467` |
| `reference/android` | app `35.2.0 Alpha 51`, commit `eaf548e131` |
| `reference/android-library` | commit `093892600f` (commit app ghim qua JitPack) |

## 2. Phạm vi

**Trong phạm vi:** đăng nhập, xác thực bằng app token, duyệt, tải lên, tải xuống, tạo thư
mục, xóa, đổi tên, di chuyển, sao chép, yêu thích, tìm kiếm, thùng rác, phiên bản, preview,
chia sẻ, bình luận, thông báo.

**Ngoài phạm vi:** mã hóa đầu cuối (E2EE), Talk và Assistant, CalDAV/CardDAV, chia sẻ liên
server (federated), group folder, ổ đĩa ngoài, push notification qua push proxy của
Nextcloud, album ảnh (DAV `photos`), dashboard, trực tiếp sửa văn bản, OIDC/SSO.

Hành vi của client với phần ngoài phạm vi: ẩn (không quảng bá capability) hoặc nhận 404.

## 3. Xác thực

### 3.1 App token

Client bản này **không có form nhập tên và mật khẩu**. Nó chỉ đăng nhập qua Login Flow v2
(trình duyệt) hoặc deep link `nc://login/…`, rồi gửi `Authorization: Basic
base64(loginName:appPassword)` trên **mọi** request. Không session, không Bearer, không
CSRF token, và client không có luồng làm mới.

Vì vậy LaraNAS cần một loại thông tin dài hạn mới: **app token** (bảng `app_tokens`).

| Thuộc tính | Quy định |
| --- | --- |
| Giá trị | 72 ký tự ngẫu nhiên `[A-Za-z0-9]`, chỉ hiện một lần trong phản hồi poll |
| Lưu trữ | SHA-256 (hex) trong `app_tokens.token_hash`; không lưu giá trị thô ở đâu khác |
| `login_name` | `users.username`; guard từ chối nếu tên trong header Basic khác |
| Hiệu lực | Dài hạn, đến khi bị thu hồi, user bị xóa hoặc tài khoản bị khóa (`disabled_at`) |
| `name` | User-Agent của client khởi tạo luồng đăng nhập |
| `last_used_at` | Cập nhật tối đa một lần mỗi giờ để tránh ghi DB mỗi request |
| Thu hồi | `DELETE /ocs/v2.php/core/apppassword` thu hồi token của chính request đó |

App token chỉ dùng cho các endpoint trong tài liệu này, không dùng cho `/api/v1/*`.

### 3.2 Login Flow v2

| Bước | Request | Hành vi |
| --- | --- | --- |
| 1 | `POST /index.php/login/v2` (ẩn danh) | Tạo một luồng với `poll_token` và `login_token` (mỗi cái 128 ký tự ngẫu nhiên, chỉ lưu hash). Trả `{poll:{token, endpoint}, login}`. |
| 2 | `GET {login}` = `/index.php/login/v2/flow/{loginToken}` (trình duyệt) | Ghi `login_token` vào session, tạo `state_token` (64 ký tự) lưu trong session rồi chuyển đến trang đồng ý. Luồng hết hạn hoặc không tồn tại: trang 403. |
| 3a | Chưa đăng nhập | Chuyển đến `/login?redirect=<URL trang đồng ý>`. Trang `Login` hiện có chuyển đến `redirect` sau khi đăng nhập thay vì luôn về `/`. |
| 3b | Trang đồng ý | Hiện tên ứng dụng (User-Agent), địa chỉ server và tên người dùng. Hai nút: **Cấp quyền truy cập** và **Từ chối**. |
| 4 | `POST /index.php/login/v2/grant` (`stateToken`) | Kiểm `stateToken` khớp session. Ghi `user_id` vào luồng, trạng thái `granted`. Hiện trang "Đã kết nối". |
| 4' | `POST /index.php/login/v2/decline` (`stateToken`) | Trạng thái `declined`. Hiện trang "Đã từ chối". |
| 5 | `POST {poll.endpoint}` (`token=<pollToken>`), client gọi mỗi 30 giây | `pending` → 404 và body `[]`. `granted` → tạo app token, đánh dấu luồng `consumed`, trả 200 `{server, loginName, appPassword}` (một lần duy nhất). `declined`/`consumed`/hết hạn → 404. |

Luồng hết hạn sau `NEXTCLOUD_LOGIN_FLOW_TTL_MINUTES` (mặc định 20). Giá trị `server` là URL
gốc tuyệt đối (scheme + host, không có `/index.php`), lấy từ origin của request.

Các trang ở bước 2–4 thuộc nhóm `web` (có session và CSRF); form dùng `csrf_field()` của view.

### 3.3 Guard

`AppPasswordGuard` đọc header `Authorization: Basic`, tra `app_tokens` theo hash. Thiếu hoặc
sai: 401 kèm `WWW-Authenticate: Basic realm="LaraNAS"`. Đúng: đặt user cho handler như các
guard khác của LaraNAS, và kèm id của token cho handler.

## 4. Yêu cầu chức năng

Mọi endpoint OCS trả envelope v2 và `Content-Type: application/json; charset=utf-8`:

```
{"ocs":{"meta":{"status":"ok","statuscode":200,"message":"OK"},"data":…}}      thành công
{"ocs":{"meta":{"status":"failure","statuscode":404,"message":"…"},"data":[]}}  thất bại (HTTP status = statuscode)
```

Client luôn gửi `format=json`; LaraNAS luôn trả JSON.

### NC-1 Khám phá server

| Request | Phản hồi |
| --- | --- |
| `GET /status.php` (ẩn danh) | 200 JSON `{installed:true, maintenance:false, needsDbUpgrade:false, version:"31.0.0.0", versionstring:"31.0.0", edition:"", productname:"LaraNAS", extendedSupport:false}` kèm `Access-Control-Allow-Origin: *` |
| `HEAD /remote.php/dav` (ẩn danh) | 401 + `WWW-Authenticate: Basic realm="LaraNAS"`. Không được trả 404. |
| `OPTIONS /remote.php/dav` | 200, header `DAV: 1, 2, 3, extended-mkcol`, `MS-Author-Via: DAV`, `Allow` gồm `OPTIONS, GET, HEAD, PROPFIND, PROPPATCH, PUT, DELETE, MKCOL, MOVE, COPY, REPORT, SEARCH` |

Client chỉ đọc `installed` và `version` của `status.php`. Phiên bản 31 được chọn vì client
cảnh báo "server cũ" khi dưới 30, và từ 32 trở lên client mặc định server tự tạo thư mục cha
khi `PUT`.

### NC-2 Thông tin tài khoản

`GET /ocs/v2.php/cloud/user` → `data`:

```
{"id": <username>, "display-name": <name>, "displayname": <name>, "email": null,
 "groups": [], "quota": {"free": …, "used": …, "total": …, "relative": 0…100, "quota": …}}
```

`id` là `users.username` vì client dùng nó làm đoạn `{user}` trong mọi URL DAV. `quota` lấy
từ `QuotaService::usage`; không có giới hạn thì `quota = -3` (client hiểu là không giới hạn).

### NC-3 Capabilities

`GET /ocs/v2.php/cloud/capabilities`. Parser của client **strict**: nếu một nhánh có mặt mà
thiếu leaf bắt buộc thì cả lần đọc thất bại. Nội dung LaraNAS quảng bá:

```
version       {major:31, minor:0, micro:0, string:"31.0.0", edition:"", extendedSupport:false}
core          pollinterval 60, webdav-root "remote.php/dav", mod-rewrite-working true,
              previews {enabled_providers:["image"], max_width:1024, max_height:1024}
dav           chunking "1.0"
files         bigfilechunking true, chunked_upload {max_size:15728640, max_parallel_count:1},
              undelete true, versioning true, delete_from_trash true, locking "false"
files_sharing api_enabled, public {enabled, password {enforced:false, askForOptionalPassword:false},
              expire_date {enabled:false}, multiple_links:true, upload:false},
              user {send_mail:false, expire_date {enabled:false}}, resharing, federation {outgoing:false, incoming:false}
notifications ocs-endpoints ["list","get","delete","delete-all","icons","rich-strings","action-web"]
theming       name "LaraNAS", slogan "", color "#0082c9", color-text "#ffffff", color-element "#0082c9"
user_status   enabled false, supports_emoji false
provisioning_api AccountPropertyScopesVersion 2
recommendations enabled false
activity      false (đến khi làm NC-14)
```

Các nhánh sau **không** quảng bá để client ẩn chức năng tương ứng: `external`,
`groupfolders`, `assistant`, `drop_account`, `security_guard`, `downloadlimit`, `support`,
`end-to-end-encryption`, `richdocuments`, `text`, `fullnextsearch`.

`files.chunked_upload.max_size` = 15 MiB là kích thước mảnh client sẽ dùng (client lấy
`max(server, 10 240 000)`), đồng thời là mức tối đa của một body `PUT`. 15 MiB = 3 × 5 MiB để
mảnh DAV khớp đúng với phần 5 MiB của `UploadSessionService` (xem NC-7).

### NC-4 Duyệt file và thư mục — `PROPFIND /remote.php/dav/files/{user}/{path}`

`Depth: 0` trả đúng mục được yêu cầu; `Depth: 1` trả mục đó trước, rồi các con còn sống.
Phản hồi 207 `application/xml; charset=utf-8`:

```
<d:multistatus xmlns:d="DAV:" xmlns:s="http://sabredav.org/ns"
               xmlns:oc="http://owncloud.org/ns" xmlns:nc="http://nextcloud.org/ns">
  <d:response>
    <d:href>{origin}/remote.php/dav/files/{user}/{đường/dẫn/đã/mã/hoá}/</d:href>
    <d:propstat><d:prop>…</d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
    <d:propstat><d:prop>…property không hỗ trợ…</d:prop><d:status>HTTP/1.1 404 Not Found</d:status></d:propstat>
  </d:response>
  …
</d:multistatus>
```

Quy định bắt buộc (client sập cả danh sách nếu vi phạm):

- `d:response` đầu tiên là chính mục được yêu cầu.
- `d:href` **tuyệt đối**, cùng scheme và host với request, kết thúc bằng `/` nếu là thư mục.
  Client tách href theo URL gốc của nó; href tương đối làm parser lỗi.
- Property được yêu cầu mà LaraNAS không có → gom vào một `d:propstat` 404, không bỏ lặng.
- Giá trị số phải là số hợp lệ.

| Property | Nguồn |
| --- | --- |
| `d:displayname` | tên folder/file |
| `d:resourcetype` | `<d:collection/>` với thư mục, rỗng với file |
| `d:getcontentlength`, `d:getcontenttype` | `files.size`; MIME theo đuôi tên file |
| `d:getlastmodified` | `updated_at`, định dạng `Sat, 26 Dec 2026 03:00:00 GMT` |
| `d:creationdate` | `created_at`, định dạng ATOM |
| `d:getetag` | file: `"{id}v{version}"`; folder: băm từ `updated_at`, số con và `updated_at` lớn nhất của con |
| `d:quota-used-bytes`, `d:quota-available-bytes` | dung lượng đã dùng và còn lại của user, chỉ trên thư mục |
| `oc:id` | `%08d{id}` + mã instance của server |
| `oc:fileid` | id số |
| `oc:permissions` | xâu quyền, xem mục 6 |
| `oc:size` | file: `files.size`; folder: tổng dung lượng cả cây (một truy vấn đệ quy) |
| `oc:favorite` | `1` nếu có sao |
| `oc:owner-id`, `oc:owner-display-name` | người tải lên (file); bỏ qua với folder |
| `oc:comments-unread` | số bình luận chưa đọc (0 cho đến NC-13) |
| `nc:has-preview` | `true` với file ảnh có thumbnail |
| `nc:is-encrypted`, `nc:hidden` | `false` |
| `nc:mount-type` | `""` |
| `nc:creation_time`, `nc:upload_time` | giây Unix của `created_at`, `updated_at` (file) |
| `nc:note`, `nc:rich-workspace`, `nc:sharees`, `nc:system-tags`, `nc:lock*` | rỗng |

`HEAD` trên cùng đường dẫn trả 200 (kèm `ETag`) hoặc 404. Mục không tồn tại hoặc không đọc
được: 404.

### NC-5 Tải xuống — `GET /remote.php/dav/files/{user}/{path}`

200, body là nội dung file (stream), header `Content-Type`, `Content-Length`, `ETag` và
`OC-ETag` (bắt buộc, thiếu thì client tải lại vô hạn), `Last-Modified`, `OC-FileId`,
`Content-Disposition: attachment`. Ghi nhật ký tải xuống như `getfile`. Không hỗ trợ Range
(client không dùng).

### NC-6 Tạo thư mục — `MKCOL`

Tạo folder con bằng đúng logic của `POST /api/v1/folders/create` (tên duy nhất, kế thừa quyền
và vai trò, nhật ký, `changes`). 201 khi tạo; 405 nếu tên đã có; 409 nếu thư mục cha không
tồn tại; 403 nếu thiếu quyền `create`.

### NC-7 Tải lên — `PUT`

| Trường hợp | Hành vi |
| --- | --- |
| File mới | Tạo qua `UploadSessionService` (init → put_part → complete), chạy tiếp phần hậu kỳ như `POST /api/v1/upload/complete`: nhật ký, `changes`, `ThumbnailJob`, `ContentIndexJob`. Trả 201. |
| File đã có, cùng tên | Ghi đè có lưu phiên bản, cần quyền `update`. Trả 204. |
| `If-Match` lệch etag hiện tại | 412, không ghi gì |
| `X-NC-WebDAV-Auto-Mkcol: 1` | Tạo các thư mục cha còn thiếu (`ensure_subfolders`) |
| `X-OC-Mtime` (giây Unix) | Đặt `updated_at`; trả `X-OC-MTime: accepted` |
| `X-OC-Ctime` (giây Unix) | Đặt `created_at`; trả `X-OC-CTime: accepted` |
| Body rỗng | File rỗng hợp lệ (đường riêng, vì `UploadSessionService::init` từ chối kích thước 0) |
| `OC-Total-Length` khác độ dài body | 400 |
| Thiếu quyền `create` (hoặc `update` khi ghi đè) | 403 |
| Hết dung lượng | 507 |
| Ghi đè file trên 64 MiB | 413 (giới hạn sẵn của `FileVersionService`) |

Phản hồi kèm `ETag`, `OC-ETag`, `OC-FileId`, `X-NC-Permissions`.

Body tối đa 32 MiB cho mọi route DAV (`LimitBody`); route DAV không bị timeout 30 giây mặc định.

**Chia mảnh kiểu cũ** (`dav.chunking = "1.0"`), cho file lớn hơn 15 MiB:

| Request | Hành vi |
| --- | --- |
| `MKCOL /remote.php/dav/uploads/{user}/{key}` (`Destination`) | Kiểm `key` an toàn (≤ 64 ký tự `[A-Za-z0-9._-]`) và đích hợp lệ. 201. Chưa ghi DB. |
| `PROPFIND …/uploads/{user}/{key}` Depth 1 | 207: thư mục upload và các mảnh đã nhận đủ |
| `PUT …/uploads/{user}/{key}/{tên mảnh}` (`Destination`, `OC-Total-Length`) | Mảnh đầu tạo `upload_sessions` (gắn `dav_key`); mỗi mảnh 15 MiB thành 3 phần 5 MiB |
| `MOVE …/uploads/{user}/{key}/.file` (`Destination`, `Overwrite: T`, `X-OC-Mtime`) | `OC-Total-Length` (nếu có) phải bằng tổng các mảnh, nếu không 400. Ghép bằng `UploadSessionService::complete`. 201 (file mới) hoặc 204 (ghi đè). |
| `DELETE …/uploads/{user}/{key}` | Hủy phiên, xóa phần tạm |

### NC-8 Xóa — `DELETE`

Chuyển vào thùng rác bằng đúng logic của API hiện có (soft-delete, tăng `version`, nhật ký,
`changes`). 204. Mục không tồn tại: 404. Thiếu quyền `delete`: 403.

### NC-9 Đổi tên, di chuyển, sao chép — `MOVE`, `COPY`

`Destination` là URL tuyệt đối hoặc đường dẫn tuyệt đối, phải nằm dưới
`/remote.php/dav/files/{user}/`. `Overwrite: F` mà đích đã có → 412. Thư mục cha của đích không
tồn tại → 409.

| Thao tác | Quy tắc |
| --- | --- |
| File | Đi qua `QuotaService::move_file` như `POST /api/v1/file/update`. Cần `update` ở nguồn, `create` ở đích. |
| Thư mục | Đi qua `QuotaService::move_folder_tree` như `POST /api/v1/folders/update`. Không được di chuyển gốc của drive dùng chung. |
| `COPY` file | Tạo bản sao nội dung thành file mới. |
| `COPY` thư mục | 403 (chưa hỗ trợ) |
| Drive nhận không đủ chỗ | 507 |

201 khi tạo đích mới, 204 khi ghi đè đích đã có.

### NC-10 Yêu thích — `PROPPATCH`

Set `oc:favorite = 1` → thêm sao; remove → bỏ sao (`DriveViews::star/unstar`). Trả 207 với
`d:propstat` 200 cho `oc:favorite`; property khác rơi vào propstat 404.

### NC-11 Tìm kiếm — `SEARCH /remote.php/dav`

`OPTIONS` phải liệt kê `SEARCH` trong `Allow`, nếu không client tắt cả bốn mục Yêu thích, Gần
đây, Ảnh và tìm trong thư mục. Body là DASL, scope `/files/{user}`, depth `infinity`. Hỗ trợ:

| Điều kiện | Nguồn |
| --- | --- |
| `oc:favorite EQ yes` | mục có sao |
| `d:displayname LIKE %q%` | tên chứa `q`, bỏ dấu (`services::accents`), cả file và folder |
| `d:getlastmodified` GT/LT | `updated_at` trong khoảng |
| `d:getcontenttype LIKE image/%` (OR `video/%`) | `file_type` ảnh/video |
| `d:is-collection` | chỉ folder |
| `d:limit`, `d:orderby getlastmodified descending` | giới hạn 500 kết quả, mới nhất trước |

Chỉ trả mục user đọc được.

### NC-12 Tìm kiếm thống nhất — OCS

| Request | Phản hồi |
| --- | --- |
| `GET /ocs/v2.php/search/providers` | `[{id:"files", name:"Tệp", order:0}]` |
| `GET /ocs/v2.php/search/providers/files/search?term=&limit=` | `{name:"Tệp", paginated:false, entries:[{title, subline, resourceUrl, icon, rounded:false, attributes:{fileId,path}}], cursor:null}` |

### NC-13 Thùng rác — `/remote.php/dav/trashbin/{user}`

| Request | Hành vi |
| --- | --- |
| `PROPFIND …/trash` Depth 1 | Mục rỗng + các mục trong thùng rác mà user có quyền `delete` trên thư mục cha: folder và file đã xóa mềm mà cha của chúng còn sống. Tên trong href: `{tên}.d{giây xóa}` (thêm `-{id}` khi trùng). |
| Property | `nc:trashbin-filename` (tên gốc), `nc:trashbin-original-location` (đường dẫn gốc), `nc:trashbin-deletion-time` (giây Unix), kèm các property cơ bản; `oc:permissions = "GD"`. |
| `MOVE …/trash/{mục}` → `…/trashbin/{user}/restore/{tên}` | Khôi phục tại chỗ nếu cha còn sống; nếu cha đã vào thùng rác thì khôi phục vào gốc `Home` với tên không trùng. 201. |
| `DELETE …/trash/{mục}` | Xóa vĩnh viễn như `delete-permanently`. 204. |
| `DELETE …/trash` | Xóa vĩnh viễn toàn bộ thùng rác của user. 204. |

### NC-14 Phiên bản — `/remote.php/dav/versions/{user}`

| Request | Hành vi |
| --- | --- |
| `PROPFIND …/versions/{fileId}` Depth 1 | Mục gốc là file hiện tại; các con là các phiên bản, tên là số phiên bản. Đọc được khi user đọc được file. |
| `MOVE …/versions/{fileId}/{số}` → `…/versions/{user}/restore/{fileId}` | `FileVersionService::restore`. 201. |
| `GET …/versions/{fileId}/{số}` | Nội dung phiên bản |

### NC-15 Preview

`GET /index.php/core/preview?fileId=&x=&y=&a=1&mode=cover&forceIcon=0` → ảnh từ thumbnail
của file, co vừa `x × y`; 404 khi file không có thumbnail hoặc không đọc được.

`GET /index.php/avatar/{user}/{size}` → 404. Client tự vẽ chữ cái đầu của tên; LaraNAS không
có ảnh đại diện.

### NC-16 Chia sẻ — `/ocs/v2.php/apps/files_sharing/api/v1`

LaraNAS chia sẻ theo **folder** (vai trò trên folder) và bằng **link**. File được chia sẻ qua
folder chứa nó.

| Endpoint | Ánh xạ |
| --- | --- |
| `GET shares?path=&reshares=&subfiles=` | Folder: mỗi thành viên một share `share_type 0`; mỗi link một share `share_type 3` |
| `GET shares?shared_with_me=true` | Các folder user có vai trò và không phải do mình tạo |
| `POST shares` (`shareType:0`, `path`, `permissions`, `shareWith`) | Gán vai trò trên folder: có quyền sửa → `editor`, chỉ đọc → `viewer`. `path` là file → 400. |
| `POST shares` (`shareType:3`, `path`, `expireDate?`, `permissions`) | `ShareLinkService::create`. Có password → 400. Trả `token` và `url` ngay lúc tạo. |
| `PUT shares/{id}` | Đổi `permissions` (vai trò), `expireDate`, `hideDownload` |
| `DELETE shares/{id}` | Gỡ vai trò thành viên hoặc thu hồi link |
| `GET sharees?search=&itemType=&page=&perPage=` | Tìm user theo tên hoặc tên đăng nhập (bỏ dấu), trừ chính mình: `[{label, value:{shareType:0, shareWith}}]` |

Hạn chế đã biết: link tạo từ web không lấy lại được token (chỉ lưu hash), nên khi liệt kê
`url` là `null`; link tạo qua API này thì có `url`.

### NC-17 Bình luận — `/remote.php/dav/comments/files/{fileId}`

`PROPFIND` Depth 1 liệt kê bình luận của file (`services::comments`); `POST` tạo; `DELETE`
xóa; `PROPPATCH oc:readMarker` đánh dấu đã đọc. `oc:comments-unread` đếm bình luận mới hơn
dấu đọc đã lưu.

### NC-18 Thông báo — `/ocs/v2.php/apps/notifications/api/v2/notifications`

`GET` liệt kê thông báo của user dạng đối tượng Nextcloud (`notification_id`, `app`,
`datetime`, `object_type`, `object_id`, `subject`, `link`, `actions:[]`, `icon`);
`GET …/{id}`; `DELETE …/{id}` và `DELETE …/` đánh dấu đã đọc. Đăng ký push trả 404 (client bỏ
qua).

### NC-19 Trạng thái người dùng — `/ocs/v2.php/apps/user_status/api/v1`

`GET user_status` → `data: null`; `GET predefined_statuses` → `[]`. Không hỗ trợ đặt trạng
thái (capability `enabled:false`).

### NC-20 Hoạt động — `GET /ocs/v2.php/apps/activity/api/v2/activity`

Nhật ký hoạt động của user trên file và folder (`ActivityLogService`), mới nhất trước, theo
`limit`. Khi hoàn thành, đổi capability `activity` thành `true`.

### NC-21 Dọn dẹp tài khoản

| Request | Phản hồi |
| --- | --- |
| `POST /index.php/core/wipe/check` (`token=<appPassword>`, không cần xác thực) | 200 `{"wipe":false}` |
| `DELETE /ocs/v2.php/core/apppassword` | Thu hồi token của request. 200 envelope rỗng. |
| `GET /ocs/v2.php/apps/recommendations/api/v1/recommendations` | 200 `data` rỗng |
| `GET /ocs/v2.php/apps/files/api/v1/directEditing` | 404 |

### NC-22 Công tắc và tài liệu

- `NEXTCLOUD_COMPAT=false`: không đăng ký bất kỳ route nào trong tài liệu này (mặc định bật).
- Proxy ngược phải chuyển tiếp nguyên vẹn `/status.php`, `/remote.php/`, `/ocs/`, `/index.php/`
  (ghi vào `docs/setup.md`).
- `AGENTS.md` có mục riêng cho lớp tương thích này.

## 5. Ánh xạ dữ liệu

| Khái niệm Nextcloud | LaraNAS |
| --- | --- |
| `/remote.php/dav/files/{user}/` | Admin: gốc là folder `Home` chung (`Folder::home()`), path là breadcrumb `A/B/C`, không gồm tên `Home`. Người khác: **các folder mình có vai trò cao nhất** — cha của chúng không có vai trò (giống trang "Thư mục của tôi" trên web, vì họ không đọc được `Home`); hai folder trùng tên ở gốc nhận hậu số ` (2)`, ` (3)`… trong href, quyền truy cập vẫn đi theo id thật |
| `{user}` trong URL | `users.username`, hoặc tên lúc cấp app password nếu admin đã đổi username sau đó |
| File | `files` (bỏ qua `file_type = "link"`: không hiện trong DAV) |
| Thư mục | `folders` |
| Yêu thích | bảng `file_stars` qua `DriveViews::star/unstar` |
| Thùng rác | `deleted_at` của `files` và `folders` |
| Phiên bản | `file_versions` |
| Thumbnail | `ThumbnailService` |
| Chia sẻ với user | quan hệ `admin` / `editor` / `viewer` trong `access_grants` |
| Chia sẻ bằng link | `share_links` |
| Bình luận | `services::comments` |
| Thông báo | `services`/handler `notifications` hiện có |
| Hoạt động | `activity_log` |

## 6. Quy tắc quyền và hiển thị

Quyền giữ nguyên ngữ nghĩa của API hiện có (`check_folder_permission`, `content_access_denied`),
chỉ đổi hình thức trả lỗi:

- Admin toàn cầu: thấy và làm được mọi thứ.
- Folder admin (quan hệ `admin`, cấp thẳng hoặc kế thừa): đủ 4 quyền trên folder đó.
- User khác: quyền theo quan hệ (`viewer` đọc; `editor` thêm tạo và sửa); **không có quan hệ nào
  trên folder thì không thấy folder**. Tệp được chia sẻ riêng nằm ở gốc DAV của người nhận.
- Mục không đọc được: 404 (không lộ sự tồn tại).
- Thiếu quyền với mục đọc được: 403.

Xâu `oc:permissions`, theo đúng thứ tự của Nextcloud:

| Ký tự | Điều kiện |
| --- | --- |
| `R` | folder admin (được chia sẻ lại); không áp dụng cho gốc DAV |
| `G` | `read` |
| `D` | `delete` |
| `N` | `update` (đổi tên được) |
| `V` | `update` (di chuyển được) |
| `W` | `update`, chỉ file |
| `CK` | `create`, chỉ thư mục |
| `S`, `M` | không dùng |

Gốc DAV của admin đủ 4 quyền nên có `GDNVCK`; gốc DAV của người khác chỉ đọc, không tạo
được mục ngay ở gốc nên chỉ có `G`.

Liệt kê một thư mục: quyền lấy theo **lô** (một truy vấn cho cả danh sách), không hỏi quyền
từng mục. `displayname` của mỗi mục là **đoạn cuối của path client gọi** (gốc member có thể
mang hậu số), không phải tên thô trong DB.

## 7. Giới hạn và an toàn

| Mục | Giá trị |
| --- | --- |
| Body DAV | 32 MiB |
| `POST /index.php/login/v2` | 10 request/phút/IP |
| `POST /index.php/login/v2/poll` | 120 request/phút/IP |
| Xác thực Basic sai | 60 lần/phút/IP |
| Luồng đăng nhập | hết hạn sau 20 phút; dọn hàng cũ mỗi ngày |
| Href DAV | dùng origin của request (tôn trọng proxy tin cậy) |

App token đi trong header Basic trên kết nối thường, nên triển khai thật phải dùng HTTPS.

### 7.1 Điểm lệch có chủ ý so với server Nextcloud

| Tình huống | LaraNAS | Server Nextcloud |
| --- | --- | --- |
| Tạo mục trùng tên với một mục **đang nằm trong thùng rác** | 409 với thông báo rõ ràng (ràng buộc `UNIQUE (folder_id, name)` của DB tính cả hàng đã xóa mềm) | tạo mục mới bình thường |
| `PUT`/`MOVE`/`COPY` ghi đè file > 64 MiB | 413 (giới hạn `FileVersionService` của app) | không giới hạn mức này |
| `MOVE` ghi đè đích đã có | nội dung nguồn thành nội dung mới của đích qua `FileVersionService::replace` (đích giữ id, bản cũ thành phiên bản, nguồn vào thùng rác), 204 | đích bị xóa rồi nguồn chiếm chỗ |
| `MOVE`/đổi tên | không tăng `files.version`, etag giữ nguyên | — |
| `HEAD` trỏ thư mục | 200 kèm `ETag`/`OC-ETag` (client dùng HEAD làm existence-check cho cả thư mục) | — |
| `GET` trỏ thư mục | 405 | — |
| Nhật ký tải xuống | chỉ ghi cho `GET`, không ghi `HEAD` | — |
| `X-NC-WebDAV-Auto-Mkcol: 1` | tạo thư mục cha còn thiếu **kèm nhật ký + `changes` cho từng thư mục mới** (delta-sync client thấy được) | tạo im lặng |
| `X-NC-Permissions` trên phản hồi `PUT` | cùng xâu `oc:permissions` của PROPFIND | xâu riêng |
| `PROPFIND uploads/{key}` khi chưa có phiên | 207 rỗng (client PROPFIND ngay sau MKCOL; 404 làm cả lần upload thất bại) | 404 |
| Tên mảnh upload kiểu cũ | 6 chữ số, đánh số **từ 1** (`000001` là mảnh đầu), mỗi mảnh 15 MiB = 3 phần 5 MiB | — |
| `PROPFIND uploads` chỉ liệt kê mảnh **đủ các phần** | client resume an toàn | liệt kê mọi mảnh đang dở |
| Tái dùng `key` upload | phiên cũ `completed`/`expired` nhường key cho phiên mới | — |
| Thùng rác DAV: `MOVE`/`DELETE` tra tập rộng hơn PROPFIND (cha còn tồn tại, kể cả đã vào thùng rác) | client khôi phục được mục có cha bị xóa sau khi đã cache danh sách | tra cùng tập PROPFIND |
| Gốc drive dùng chung có cha đã vào thùng rác | khôi phục tại chỗ (không chuyển về Home) vì `shared_drives` trỏ vào nó | chuyển về gốc |
| File `link` trong thùng rác DAV | không xuất hiện | — |
| Shares OCS: định dạng phản hồi | **XML** (`<ocs><meta/><data><element>…`) như client Android đọc; chỉ JSON khi client xin `format=json`/`Accept: application/json`. HTTP luôn 200, mã lỗi trong `meta.statuscode` | XML/JSON theo `format` |
| Sharees OCS | **JSON** envelope `{ocs:{meta,data}}` với đủ khóa `exact.{users,groups,remotes,remote_groups,emails}` + `users,…` (client đọc bắt buộc) | JSON |
| Id share OCS | **tổng hợp** (DB không có bảng share cho vai trò): link = `1<<30 | link.id`; thành viên = `folder_id << 14 | user_id` (int32; vượt 32 767 folder / 16 383 user → tạo share thành viên 403) | bảng share riêng |
| Link trong danh sách share | `url = null`, `token` rỗng (DB chỉ lưu hash — kể cả link tạo qua API này); `token` + `url` chỉ có ở phản hồi **tạo** | trả lại token |
| `GET shares?path=<file>` | share của folder chứa + link riêng của file; `shareType:3` nhận cả file | share của file phải ở folder |
| Ai quản lý share OCS | global admin; folder admin ngoài cây shared drive; không tự đổi quyền mình; không đổi quyền folder admin khác; drive chung chỉ global admin thêm/gỡ thành viên | — |
| Bình luận DAV: dấu đọc | bảng `comment_read_markers (user_id, file_id, read_at)`; `oc:comments-unread` đếm bình luận mới hơn mốc của chính user (chưa có mốc → tất cả) | metadata của plugin |
| Xóa bình luận | tác giả hoặc admin toàn cục; người khác → 404 (không lộ sự tồn tại) | — |

## 8. Kịch bản nghiệm thu

1. Gõ địa chỉ server vào app → trình duyệt mở → đăng nhập LaraNAS → bấm **Cấp quyền truy cập**
   → app tạo tài khoản và hiện thư mục gốc.
2. Mở thư mục, tải xuống file, xem thumbnail của file ảnh.
3. Tải lên file nhỏ, file rỗng và file trên 15 MiB; đóng mở app lại thấy file với đúng thời
   gian sửa.
4. Tạo thư mục, đổi tên, di chuyển, xóa; mục đã xóa hiện trong thùng rác, khôi phục lại đúng
   chỗ.
5. Sao một file; mục đó hiện trong **Yêu thích**. Tìm tên thấy kết quả.
6. Ghi đè file vài lần → **Phiên bản** hiện các bản cũ, khôi phục được.
7. Chia sẻ folder cho user khác bằng tên tài khoản → user kia thấy trong **Được chia sẻ với
   tôi**; gỡ chia sẻ thì mất.
8. Gỡ tài khoản trong app → token bị thu hồi, request sau đó nhận 401.
9. `NEXTCLOUD_COMPAT=false` → mọi đường dẫn trên trả 404, `/api/v1` và web không đổi.
