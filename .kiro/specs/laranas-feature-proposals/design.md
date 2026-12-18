# Design Document

## Overview

Tài liệu này thiết kế **Requirement 1 đến 7 (quản lý ổ đĩa), Requirement 17 (mô hình vai trò), Requirement 21 (thay Permission_Service bằng thư viện `spatie-laravel-permission`), Requirement 18 (ma trận quyền) và Requirement 19 (gán thư mục trên ổ đĩa cho người dùng)** của `laranas-feature-proposals`, đúng nhóm ưu tiên theo thứ tự triển khai ở Requirement 16.7 (17 → 21 → 1-7 → 19 → 20 → 14-15 → 8-13). **Phần A** ngay sau mục này chứa Bước 0 (nhất quán `u64`), thiết kế đầy đủ Requirement 17 và Requirement 21; chúng nằm trước các phần còn lại vì được triển khai trước. Các Requirement 8–15 còn lại (trừ 14, 15 chỉ nêu điểm nối) và Requirement 9–13 được mô tả ở mức kiến trúc tổng quan trong phần "Các nhóm sau" vì chúng xây trên hạ tầng Disk_Registry và Role_Policy mà các nhóm này tạo ra, nhưng phần Correctness Properties và Error Handling tập trung vào bốn nhóm đã nêu — nhóm sẽ được triển khai (tasks.md) trước.

Thứ tự đọc khuyến nghị của phần thiết kế: Phần A (Bước 0, Requirement 17 vai trò, Requirement 21 thư viện phân quyền) → Requirement 1-7 (ổ đĩa) → Requirement 19 (gán thư mục, phụ thuộc cả hai nhóm trên) → Requirement 18 (ma trận quyền, cắt ngang mọi route của ba nhóm kia, nên được trình bày cuối như một lớp kiểm tra áp dụng thống nhất bằng `Role_Policy`).

LaraNAS hiện tại (Rust, framework `laravel-rust`) chỉ biết một "disk mặc định" nạp từ biến môi trường: `src/config/filesystems.rs` đăng ký `local`, `public`, `s3` qua `Filesystems::from_env`, còn `src/services/storage.rs` luôn gọi `laravel::storage::default_disk()` (ngầm định qua `storage::put/get/delete/exists`, xem `laravel-rust-http` crate `storage.rs:107` `default_disk()` và `storage.rs:74` `disk(name)`). Thiết kế mới thêm một **Disk_Registry** động nằm cạnh cơ chế disk tĩnh này — không thay thế nó — và dùng cột `files.disk_id` để mỗi file biết object của nó nằm trên disk framework nào (`disk_<id>` được build lúc khởi động bằng `laravel::storage::build(config)`).

### Nguyên tắc tương thích ngược (ràng buộc thiết kế xuyên suốt)

- `src/config/filesystems.rs` giữ nguyên nội dung hiện có; Disk_Registry chỉ *thêm* các disk framework khác bằng `Filesystems::add_disk` cho mỗi `Storage_Disk` đang bật, tên `disk_<id>`.
- Mọi hàm trong `src/services/storage.rs` (`store_upload`, `read_object`, `delete_object`, `unique_name`) giữ chữ ký cũ cho file `disk_id = NULL`; thêm biến thể `*_on_disk(disk_id, ...)` dùng nội bộ khi `disk_id` có giá trị. Điều này tránh phải sửa mọi điểm gọi hiện có trong `files.rs`, `share_links.rs`, `file_versions.rs`, `thumbnails.rs`, `upload_sessions.rs`.
- Không sửa migration đã có, với **một ngoại lệ duy nhất** theo Requirement 16.1 và 21.32 đến 21.41: thân của `2024_07_18_205049_create_permission_tables.rs` (xem A.2.17). Mọi thay đổi schema khác là migration mới, chỉ-tiến (forward-only), đúng quy ước `database/migrations/` hiện tại (xem `2026_12_06_000100_create_file_contents_table.rs` làm mẫu).

## Phần A. Nền tảng phân quyền: Bước 0, Requirement 17, Requirement 21

Phần này được triển khai trước mọi phần khác (Requirement 16.7). Thứ tự bên trong:

```
Bước 0  Nhất quán u64 cho mã người dùng/khóa ngoại   (cổng: cargo check --all-targets)
   ↓
R17     Vai trò member/manager/admin                  (chạy trên Permission_Service CŨ)
   ↓
R21     Thay permissions.rs bằng thư viện             (PERMISSIONS_BACKEND=legacy → library)
   ↓
R1-7    Quản lý ổ đĩa  →  R19 gán thư mục  →  R20 ...
```

R17 chỉ gọi các hàm công khai `ensure_role`, `assign_role`, `remove_role`, `has_role`, `role_names` với chữ ký không đổi (Requirement 21.30), nên chạy nguyên vẹn trên cả backend cũ lẫn mới. R19 không được bắt đầu trước khi các tiêu chí 21 đến 23 của Requirement 21 qua (Requirement 16.7).

**Quy ước kiểu ID cho toàn tài liệu.** Từ commit `ef450fd` và `cf1ab23`, mọi `id` model và khóa ngoại của LaraNAS là `u64`. Một số đoạn mã minh họa ở các phần B trở đi (Disk_Registry, Disk_Assignment, `RolePolicy` bản tóm tắt) viết `i64` cho `id`, `user_id`, `folder_id`, `disk_id`. Khi triển khai, đọc tất cả các giá trị đó là `u64`. Chỉ các đại lượng không phải ID (số byte, số trang, số thứ tự phiên bản, chỉ số part) giữ `i64`, vì cột SQL tương ứng là `BIGINT` có dấu và `quota.rs` đang dùng như vậy.

**Tuân thủ `laranas/AGENTS.md`** (áp dụng cho mọi mã trong Phần A):

- Tất cả route là `POST`, nằm trong khối `Authenticate::via::<JwtAuth>()` của `src/routes/api.rs`, id đi trong body JSON (không đặt id trên path).
- Handler đọc `request.parse::<Value>()`/`validate::body` và trả envelope 400 `{success:false, message}` bằng `respond::bad_request`; không dùng `Valid<T>` (trả 422) và không dùng `#[policy]`.
- Chuỗi tiếng Việt thêm vào `src/services/messages.rs`; kiểm tra quyền tường minh trong handler.
- Không sửa migration cũ, ngoại lệ duy nhất là `2024_07_18_205049_create_permission_tables.rs` (thân gọi `spatie_permission::migrate`, A.2.17); thêm đúng một migration mới `2026_12_06_000200_add_created_at_to_model_has_roles.rs` cho cột `model_has_roles.created_at`. Không migration nào khác chạm năm bảng phân quyền. Không commit/push khi người dùng chưa yêu cầu. `cargo clippy --all-targets` phải 0 cảnh báo.
- Tạo user test bằng `assign_role` hoặc `laranas:db-seed --demo`, không `INSERT` tay vào `model_has_roles`.

### A.0 Bước 0: chuyển mã người dùng và khóa ngoại sang `u64` nhất quán

**Hiện trạng đã kiểm tra (thay đổi so với mô tả trong yêu cầu).** Ở working tree hiện tại (HEAD `0e28706`, nhánh `dev`, `git status` sạch), `cargo check --lib` và `cargo check --all-targets` đều **thành công**; không tái hiện được 57 lỗi `expected i64, found u64`. Các commit `ef450fd` (Switch model IDs from i64 to u64) và `cf1ab23` (Switch all model ids and foreign keys to u64) đã đưa mọi chữ ký service về `u64` cho ID: `quota.rs` (`user_id: u64`, `folder_id: u64`), `share_links.rs`, `shared_drives.rs`, `activity_log.rs`, `upload_sessions.rs` (`session_id: u64`, `user_id: u64`), `file_versions.rs` (`file_id: u64`, `actor_id: u64`), `permissions.rs` (`user_id: u64`). Nếu người dùng vẫn thấy lỗi biên dịch trên máy khác, nguyên nhân khả dĩ là nhánh cục bộ chưa chứa `cf1ab23`; bước dưới đây vẫn được giữ làm **cổng kiểm tra** để cùng một quy tắc bảo vệ mọi mã mới của R17/R21.

Các `i64` còn lại trong `src/` là đại lượng không phải ID, được giữ nguyên:

| Nơi | Ý nghĩa của `i64` |
|---|---|
| `quota.rs` (30 chỗ), `dashboard.rs`, `trash_purge.rs`, `shared_drives::set_quota` | số byte, quota, tổng (cột `BIGINT`) |
| `file_versions.rs` (`version_number`, `new_size`), `upload_sessions.rs` (`index`, `count`, kích thước) | số thứ tự phiên bản, chỉ số part, kích thước |
| `activity_log.rs` (`page`, `per_page`), `drive_views.rs` | phân trang |
| `jwt.rs`, `auth.rs:213` | epoch giây (`Timestamp::from_second`) |

**Quy tắc cho Bước 0 (cổng, không phải việc sửa hàng loạt):**

1. Mọi tham số tên `*_id` biểu diễn khóa chính hoặc khóa ngoại của `users`, `folders`, `files`, `roles`, `permissions`, `shared_drives` (và bảng mới `storage_disks`, `disk_assignments`, `placement_rules`, `disk_migrations`, `admin_alerts`) có kiểu `u64`.
2. Không dùng `as` giữa `i64` và `u64` cho ID. Tại biên không tránh được (một cột đếm `i64` được dùng làm ID, hoặc đọc `LAST_INSERT_ID` trả `i64`), dùng `u64::try_from(x)` hoặc `i64::try_from(x)` và trả lỗi bằng `laravel::Error::msg(...)` khi giá trị âm hoặc vượt giới hạn, không cắt bớt hay lặp vòng (Requirement 21.18). Các `as` hiện có (`content.len() as i64`, `now as i64`, `.len() as u64`) là độ dài/epoch, nằm ngoài quy tắc này; có thể đổi sang `try_from` khi chạm tới tệp đó vì lý do khác, không làm riêng.
3. Cổng kiểm tra bắt buộc trước khi bắt đầu R17: `cargo check --all-targets` sạch lỗi, và lệnh sau không trả dòng nào chứa tên ID:

```powershell
Select-String -Path src\**\*.rs,tests\*.rs -Pattern '(user_id|folder_id|file_id|role_id|disk_id|drive_id|session_id)\w*\s*:\s*(Option<)?i64'
```

4. Không cần migration: cột `id`, `model_id`, khóa ngoại vẫn là `BIGINT`. Framework `laravel-rust` 0.2 giải mã `u64` từ `BIGINT` của PostgreSQL bằng `i64::try_from` và mã hóa bằng `i64::try_from`, nên mọi giá trị không âm và không vượt `i64::MAX` đọc/ghi được; giá trị lớn hơn `i64::MAX` trả lỗi (không panic, không ghi). Lập luận này là cơ sở cho Requirement 21.19.

### A.1 Requirement 17: mô hình vai trò Member, Manager, Admin (thiết kế đầy đủ)

Phần "Mô hình vai trò (Requirement 17)" ở giữa tài liệu là bản tóm tắt cũ; **A.1 là bản có hiệu lực** khi hai bản khác nhau.

#### A.1.1 Biểu diễn vai trò, không đổi lược đồ

Ba Vai_Trò_Toàn_Cục suy ra từ bảng `roles`/`model_has_roles` hiện có (Requirement 17.1, 17.3):

| Vai trò | Điều kiện | Ghi chú |
|---|---|---|
| Admin | có role `admin` (guard `api`) | trội hơn `manager` nếu có cả hai |
| Manager | có role `manager` và không có `admin` | không tự mang `Folder.{id}.*` (17.15) |
| Member | không có cả hai | mọi user hiện có không phải admin |

Role `manager` được tạo **lười** và qua đường ghi chuẩn: `permissions::ensure_role("manager")` được gọi (a) trong `seed_common::seed_base` cạnh `ensure_role("admin")` hiện có, và (b) trong `set_role` ngay trước khi gán. Không có migration chèn role: một migration ghi thẳng vào `roles` sẽ vi phạm Requirement 21.11 (một đường ghi duy nhất qua Permission_Library) và không cần thiết vì `role_of` coi role chưa tồn tại là không có role. Chạy seed hai lần không tạo trùng (`ensure_role` idempotent, xem A.2.7). Không thêm cột vào `users` (17.1).

#### A.1.2 `services::role_policy`

```rust
// src/services/role_policy.rs
use std::collections::HashSet;
use serde::Serialize;
use crate::services::permissions;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GlobalRole { Member, Manager, Admin }

impl GlobalRole {
    pub fn parse(value: &str) -> Option<Self> {
        match value { "member" => Some(Self::Member), "manager" => Some(Self::Manager), "admin" => Some(Self::Admin), _ => None }
    }
    pub fn as_str(self) -> &'static str {
        match self { Self::Member => "member", Self::Manager => "manager", Self::Admin => "admin" }
    }
}

pub struct RolePolicy;

impl RolePolicy {
    /// Một lần `role_names` (2 truy vấn) thay vì hai lần `has_role` (4 truy vấn),
    /// vì hàm này chạy ở mỗi yêu cầu qua middleware và login/refresh.
    pub async fn role_of(user_id: u64) -> laravel::Result<GlobalRole> {
        let names = permissions::role_names(user_id).await?;
        Ok(Self::from_role_names(&names))
    }

    /// Hàm thuần cho property test (Property 41).
    pub fn from_role_names(names: &[String]) -> GlobalRole {
        if names.iter().any(|n| n == "admin") { GlobalRole::Admin }
        else if names.iter().any(|n| n == "manager") { GlobalRole::Manager }
        else { GlobalRole::Member }
    }

    /// Shared_Drive mà `user_id` giữ `Folder.{root}.admin` trên `root_folder_id`.
    /// Đọc `role_names` rồi `SELECT id FROM shared_drives WHERE root_folder_id IN (...)`;
    /// không cache, nên mất role là rơi khỏi scope ngay yêu cầu kế tiếp (17.12, 18.15).
    pub async fn managed_drive_ids(user_id: u64) -> laravel::Result<HashSet<u64>>;

    /// Manager_Scope đầy đủ cho Disk_Assignment (R19): `managed_drive_ids` cộng
    /// Assigned_Folder mà user giữ `Folder.{id}.admin` trực tiếp.
    pub async fn managed_assignment_ids(user_id: u64) -> laravel::Result<HashSet<u64>>;
}
```

`managed_*` không truy vấn bảng phân quyền trực tiếp. Chúng đi qua `permissions::role_names` (wrapper), tách `Folder.{id}.admin` bằng cùng cách `folders.rs::folder_role_ids` đang dùng, nên chạy giống nhau trên hai backend. Phần `Access`, `disk_read_access`, `scoped_write_access` của Requirement 18 giữ như mục "Ma trận quyền" phía sau, chỉ đổi `i64` thành `u64`.

#### A.1.3 Middleware `require_manager_or_admin`

```rust
// src/http/middleware/require_manager_or_admin.rs  (theo require_admin.rs)
#[middleware]
pub async fn require_manager_or_admin(request: Request, next: Next) -> Response {
    let authorized = match request.user().await {
        Ok(Some(user)) => {
            let user: crate::models::User = user;
            RolePolicy::role_of(user.id).await.map(|r| r != GlobalRole::Member).unwrap_or(false)
        }
        _ => false,
    };
    if !authorized {
        return respond::forbidden(messages::permission_denied()).into_response();
    }
    next.run(request).await
}
```

Khác bản tóm tắt cũ: không dùng `?` trong middleware (hàm trả `Response`, không phải `Result`); lỗi DB coi là từ chối (đóng khi lỗi), đúng như `require_admin` dùng `unwrap_or(false)`. Đăng ký theo mẫu `mod.rs` hiện có: `#[path = "require_manager_or_admin.rs"] mod require_manager_or_admin_module; pub use require_manager_or_admin_module::require_manager_or_admin;` (cùng lý do tránh xung đột E0255 đã ghi ở `mod.rs`). `require_admin` không đổi (17.9).

#### A.1.4 Route `set-role` (POST, id trong body)

```rust
// src/routes/api.rs, trong khối route.prefix("/admin").middleware(require_admin)
route.post("/users/set-role", user_roles::update);   // POST /api/v1/admin/users/set-role
```

`set-role` không khớp các động từ CRUD của `auth.rs`, nên theo AGENTS.md đặt trong module nhỏ `src/http/handlers/user_roles.rs` với action `update` thay vì thêm hàm vào `auth.rs`. Body: `{ "user_id": 12, "role": "manager" }` (đọc bằng `validate::as_u64(&body, "user_id")` và `validate::as_str(&body, "role")`; không dùng `required_id` vì hàm đó đọc khóa `id`).

Luồng xử lý (Requirement 17.4 đến 17.8):

```
1. admin.has_role("admin") == false            → 403 forbidden(permission_denied)   (17.5, lớp thứ hai sau middleware)
2. user_id thiếu/không phải u64                 → 400 required("ID")
3. role ∉ {member, manager, admin}              → 400 messages::invalid_role()       (17.7)
4. User::find(user_id) == None                  → 400 not_found("Người dùng")
5. db::transaction {
     5a. khóa tuần tự hóa admin (A.1.5)
     5b. old = RolePolicy::role_of(user_id)
     5c. nếu old == Admin và new != Admin và (admins_còn_lại_không_tính_target == 0) → Err → 400 messages::last_admin()   (17.6)
     5d. áp dụng vai trò (bảng dưới)
   }
6. ghi activity log (người thực hiện, target, old, new)                              (17.4)
7. 200 ok_msg(messages::updated("Vai trò"), { "user": user_json, "role": new })
```

Bước 5d dùng `assign_role`/`remove_role` từng role, **không** dùng `sync_roles` của thư viện vì `sync_roles` thay toàn bộ role, kể cả `Folder.{id}.*`, trái 17.8:

| Vai trò mới | `ensure_role` | `assign_role` | `remove_role` |
|---|---|---|---|
| member | | | `admin`, `manager` |
| manager | `manager` | `manager` | `admin` |
| admin | `admin` | `admin` | `manager` |

`assign_role` và `remove_role` idempotent, nên gửi lại cùng giá trị không đổi trạng thái (Property 42). Role sai guard không bao giờ bị đụng vì mọi hàm cố định guard `api`.

**Activity log.** `ActivityLogService::try_record` hiện nhận `ShareableKind` (chỉ File/Folder). Thêm `SUBJECT_TYPE_USER = "App\\Models\\User"` và một hàm `record_subject(causer_id: Option<u64>, action: &str, subject_type: &str, subject_id: u64, properties: Option<Value>)`; `try_record` gọi lại hàm này, hành vi cũ không đổi. Hành động `ACTION_ROLE_CHANGED = "role_changed"`, `properties = { "old": "member", "new": "manager" }`. Như các log khác, lỗi ghi log chỉ `tracing::warn!`, không làm hỏng thao tác. Khi triển khai cần kiểm `activity::audit_log` hiển thị được subject không phải file/folder (hiện `subject_kind_name` trả `None` cho giá trị lạ).

#### A.1.5 Last-admin guard không bị race

Đếm rồi ghi không an toàn khi hai Admin tự hạ nhau cùng lúc: cả hai thấy "còn một admin khác" và cùng commit, kết quả bằng 0 admin. Thiết kế:

- Thao tác 5a lấy khóa mức giao dịch trước khi đếm: `SELECT pg_advisory_xact_lock({ADMIN_ROLE_LOCK_KEY})` với một hằng số cố định, thực thi chỉ khi kết nối là PostgreSQL (môi trường chạy thật và `laranas_test`). Với SQLite (các property test cũ dùng SQLite), ghi đã tuần tự nên bỏ qua. Cách nhận biết driver cần đối chiếu tài liệu `laravel-rust` 0.2 khi cài đặt (skill `database-and-models`); nếu không có API phù hợp, phương án dự phòng là cập nhật (touch) dòng role `admin` bằng ORM trong cùng giao dịch để lấy khóa dòng.
- Đếm bằng wrapper mới `permissions::count_users_with_role("admin")` (A.2.6, dùng `query_role(...).count()`), không dùng `users_with_role(...).len()` vì không cần nạp từng `User`.
- Điều kiện chặn: `old == Admin && new != Admin && (count_admin - 1) == 0`. Tự hạ mình khi còn admin khác được phép; tự giữ admin (new == Admin) luôn hợp lệ.
- `delete_user` hiện đã chặn xóa admin (`cannot_delete("Admin")`), nên không có đường thứ hai làm mất admin cuối.

#### A.1.6 Trường `role` trong phản hồi xác thực (17.11, 17.12)

`jwt::respond_with_token_pair` thêm một tham số `role: GlobalRole` và một khóa cấp cao nhất `"role"` cạnh `token_type`, giữ nguyên `success`, `access_token`, `refresh_token`, `token_type`, `expires_in`, `data.user`. Các handler `login`, `register`, `refresh` gọi `RolePolicy::role_of(user.id)` một lần (với `register`, người dùng mới là `member`). `role` đọc từ DB mỗi lần, và vì JWT không chứa vai trò nên vai trò mới có hiệu lực ngay ở yêu cầu kế tiếp, không cần đăng nhập lại (17.12).

**Tác động tới test hiện có.** `tests/regression_routes.rs` gọi `assert_keys` với danh sách khóa chính xác của envelope đăng nhập (ba chỗ: login, register, refresh). Thêm khóa `role` bắt buộc cập nhật ba danh sách đó; đây là thay đổi cộng thêm có chủ đích theo 17.11, không phải hồi quy, và phải ghi rõ trong tasks.md.

#### A.1.7 Giao diện (17.13, 17.14)

- `HandleInertiaRequests` chia sẻ `auth.role` (từ `RolePolicy::role_of`, một lần mỗi yêu cầu trang); kiểu TypeScript thêm `role: 'member' | 'manager' | 'admin'`. `TopMenu`/`MobileNav` ẩn mục điều hướng theo Permission_Matrix; máy chủ vẫn là cơ sở bảo mật.
- `list_users` thêm trường `role` cho mỗi user. Tránh N+1: dựng hai tập `permissions::user_ids_with_role("admin")` và `("manager")` bằng hai truy vấn rồi tra tập. `UserManager.tsx` thêm cột Vai trò và `<select>` gọi `POST /api/v1/admin/users/set-role`. Khóa `role` mới trong `list-user` phải được thêm vào test hồi quy tương ứng nếu có.

#### A.1.8 Xử lý lỗi của Requirement 17

| Tình huống | HTTP | Nguồn |
|---|---|---|
| Không phải Admin gọi `set-role` (17.5) | 403 | `require_admin` rồi kiểm lại trong handler |
| `set-role` làm số Admin còn lại bằng 0 (17.6) | 400 | `messages::last_admin()` (mới) |
| `role` ngoài `member/manager/admin` (17.7) | 400 | `messages::invalid_role()` (mới) |
| `user_id` thiếu hoặc không tồn tại | 400 | `required("ID")`/`not_found("Người dùng")` (theo mẫu `edit_user`) |
| Lỗi DB trong middleware `require_manager_or_admin` | 403 | đóng khi lỗi |

### A.2 Requirement 21: thay `permissions.rs` bằng `spatie-laravel-permission` (thiết kế đầy đủ)

#### A.2.1 Quyết định chính

| # | Quyết định | Lý do |
|---|---|---|
| 1 | Dùng `spatie_permission::Role` và `Permission` của thư viện làm model, đăng ký `service_provider::<User, Role>()` | Hai model của thư viện là `#[model(table = "roles")]`/`"permissions"` với `u64`, `ModelKey = u64`, `TEAM = None`, khớp lược đồ. Tự viết `RoleModel` cho `crate::models::Role` tốn thêm `PermissionModel`, quan hệ, `create_*` mà không có lợi. `crate::models::Role`/`Permission` giữ nguyên cho factory và đếm trong `seed_common`/`tests/seed.rs`. |
| 2 | `teams = false` (`PERMISSION_TEAMS=false`) | Lược đồ PHP không có `team_id`; gói với `teams=false` không truy vấn cột đó. |
| 3 | `PERMISSION_WILDCARD=false` | Tên role/permission của LaraNAS chứa dấu chấm (`Folder.3.admin`, `Folder.3.read`). Khi bật wildcard, dấu chấm là dấu phân tách phần; tắt thì khớp chuỗi nguyên văn. `folders.rs::folder_role_ids` cũng tách tên bằng `.`. |
| 4 | Sửa thân migration `2024_07_18_205049_create_permission_tables.rs` để gọi `spatie_permission::migrate(tx)`; **không** đăng ký migration nhúng của thư viện, và thêm một migration mới idempotent cho `model_has_roles.created_at` | Nguồn tạo bảng duy nhất là migration của LaraNAS (21.32, 21.34, 21.37). Chi tiết ở A.2.17. |
| 5 | Wrapper giữ nguyên chữ ký công khai kiểu `u64` của `permissions.rs` | Handler/service/test gọi `permissions::...(user.id, ...)` không phải sửa (21.1). |
| 6 | Hai backend cùng tồn tại sau công tắc `PERMISSIONS_BACKEND` | Rollback chỉ bằng cấu hình (21.26). |

#### A.2.2 Ghim phiên bản và `Cargo.lock` (đính chính yêu cầu)

Fork `https://github.com/TanNhatCMS/laravel-permission-rust`, nhánh `laravel-0.2-compat`, HEAD là commit **`3cbab6d72094c718d68c1cb1629ce47de4148915`** ("Switch default model IDs from i64 to u64"), phiên bản 0.2.0, khóa mặc định `u64`, `i64` vẫn là `PermissionKey`, phụ thuộc `laravel-rust >=0.2.0, <1.0`. Nhánh này đã có trên `origin`, nên Cargo kéo được từ GitHub.

**Đính chính Requirement 21.3.** Văn bản yêu cầu ghi `Cargo.lock` trỏ tới commit `69f40cc`. Đó là mã commit của **LaraNAS** ("Add spatie-laravel-permission dependency"), không phải commit của thư viện, nên không thể ghim. Thiết kế dùng `3cbab6d`. Đề xuất sửa 21.3 và dòng `Cargo.lock` hiện tại là `d1c7f44460f17555b31a17aa719904446b9f2e02` (bản 0.2.0 trước khi đổi khóa sang `u64`, vẫn là `i64`), vì vậy việc nâng lên `3cbab6d` là bắt buộc để `Role`/`Permission` dùng `u64`.

```toml
# laranas/Cargo.toml
spatie-laravel-permission = { git = "https://github.com/TanNhatCMS/laravel-permission-rust", rev = "3cbab6d72094c718d68c1cb1629ce47de4148915" }
```

Quy trình: sửa `Cargo.toml` (thay `branch = ...` bằng `rev = ...`), chạy `cargo update -p spatie-laravel-permission`, rồi `git diff Cargo.lock` phải chỉ cho thấy mục `spatie-laravel-permission` (nguồn thành `...?rev=3cbab6d...#3cbab6d...`). Nếu có gói khác đổi, hoàn tác và xử lý riêng (21.3: không nâng gói nào khác). Chạy `cargo check --all-targets` sau đó. CI dùng `--locked`.

#### A.2.3 Đăng ký provider, morph và cấu hình

```rust
// src/app.rs (thêm vào Application::configure())
.with_providers(|providers| {
    providers.add(spatie_permission::service_provider::<User, spatie_permission::Role>());
})
```

Provider (xem `forks/.../src/provider.rs`) cài `PermissionConfig` (đọc `PERMISSION_*` bằng `PermissionConfig::from_env` trong closure `.config(...)`), singleton `Registrar<Role>`, năm lệnh console, và một listener `Deleted<User>` dọn pivot của user bị xóa. Nó không đăng ký middleware và không đăng ký migration nhúng; lược đồ do migration của LaraNAS gọi `spatie_permission::migrate` (A.2.17, 21.15, 21.37).

**Morph type là điều kiện bắt buộc, không phải tùy chọn.** `#[model]` mặc định dùng tên snake_case của struct (`user`) làm morph. `Registrar::query_role` (dùng cho `users_with_role`) và listener `Deleted<User>` đều lọc theo `User::META.morph`, nên nếu để mặc định thì `users_with_role` luôn rỗng và xóa user không dọn được dòng `App\Models\User`. Do đó:

```rust
// src/models/user.rs
#[model(morph = "App\\Models\\User")]   // một dấu \ trong DB; khớp permissions::MODEL_TYPE
#[derive(Authenticatable)]
pub struct User { /* không đổi */ }
```

Và mọi `Subject` dựng bằng `Subject::new(MODEL_TYPE, user_id, GUARD)` trong wrapper (không dùng `Subject::for_model`, vì wrapper nhận `user_id: u64` chứ không nhận `&User`). Có một test khẳng định `User::META.morph == permissions::MODEL_TYPE == activity_log::CAUSER_TYPE_USER` (test hiện có `model_types_follow_laravel_convention` đã kiểm hai vế sau). Không có `#[morph_*]` quan hệ nào dùng `User` trong `src/` nên đổi morph không ảnh hưởng chỗ khác.

**Guard.** `GUARD = "api"` truyền tường minh trong mọi `Subject` và mọi `find_role`/`create_role`; `PERMISSION_GUARD=api` đặt làm mặc định cho lệnh console của thư viện.

**Biến môi trường** (thêm vào `.env.example` và `src/testing.rs::configure` với `with_envs`):

```
PERMISSION_GUARD=api
PERMISSION_TEAMS=false
PERMISSION_WILDCARD=false
PERMISSION_EVENTS=false
PERMISSION_CACHE_KEY=laranas.permission.names
PERMISSION_CACHE_SECONDS=86400
PERMISSIONS_BACKEND=legacy          # đổi mặc định sang library chỉ sau khi 21.21-21.24 qua (21.26)
```

#### A.2.4 Cấu trúc module và công tắc `PERMISSIONS_BACKEND`

```
src/services/permissions/
  mod.rs       API công khai (chữ ký cũ), chọn backend, FolderPermissions, MODEL_TYPE, GUARD
  legacy.rs    nội dung permissions.rs hiện tại, chuyển nguyên văn (chỉ thêm `pub(super)`)
  library.rs   wrapper mới trên spatie_permission
```

Hai tệp con là tạm thời: `legacy.rs` bị xóa trong một thay đổi riêng sau khi mọi test (kể cả PostgreSQL) qua và người dùng xác nhận (21.26, 21.31). Giai đoạn đặc tả này không xóa tệp nào.

```rust
// src/config/permissions.rs (theo mẫu config/jwt.rs)
#[derive(Debug, Clone, Section)]
pub struct PermissionsConfig {
    #[env("PERMISSIONS_BACKEND", default = "legacy")]
    pub backend: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend { Legacy, Library }

// singleton theo mẫu `jwt_auth` trong http/guards.rs: giá trị lạ -> lỗi khi resolve lần đầu
#[singleton]
async fn permissions_backend(config: Section<PermissionsConfig>) -> laravel::Result<Backend> { /* parse */ }
```

```rust
// src/services/permissions/mod.rs
pub async fn has_role(user_id: u64, role: &str) -> laravel::Result<bool> {
    match backend().await? {
        Backend::Legacy => legacy::has_role(user_id, role).await,
        Backend::Library => library::has_role(user_id, role).await,
    }
}
```

Mỗi `Application` có một giá trị `Backend` cố định lúc khởi động, nên tại mọi thời điểm chỉ một backend ghi và không có yêu cầu nào chạy hai backend song song (21.27). Ngoại lệ được chấp nhận và ghi lại: provider luôn đăng ký, nên listener `Deleted<User>` của thư viện luôn dọn pivot của user bị xóa, kể cả ở chế độ `legacy`; việc này chỉ xóa dòng của đúng user đó và sửa lỗi mồ côi sẵn có (hiện `delete_user` không dọn `model_has_roles`). Nếu người dùng muốn nghiêm ngặt hơn, đăng ký provider có điều kiện theo `Backend` (cần đối chiếu chữ ký closure `with_providers` trong tài liệu framework).

Các hàm `legacy::` và `library::` đều `pub` (ẩn khỏi tài liệu) để test gọi trực tiếp cả hai trong cùng DB và kiểm tra tương đương/đọc chéo (Property 45).

#### A.2.5 Dựng `Subject` và lấy `Registrar`

```rust
// src/services/permissions/library.rs
use spatie_permission::{Error as PermError, Identifier, Registrar, Role, Scope, Subject, Permission};

async fn registrar() -> laravel::Result<Registrar<Role>> {
    laravel::resolve::<Registrar<Role>>().await     // singleton của provider
}

fn subject(user_id: u64) -> Subject {
    Subject::new(super::MODEL_TYPE, user_id, super::GUARD)
}

fn is_missing_role(e: &laravel::Error) -> bool {
    matches!(e.downcast_ref::<PermError>(), Some(PermError::RoleDoesNotExist(..)))
}
fn is_missing_permission(e: &laravel::Error) -> bool {
    matches!(e.downcast_ref::<PermError>(), Some(PermError::PermissionDoesNotExist(..)))
}
```

Subject chỉ cần `user_id`, không cần session hay `Request` (21.16): `User::has_role(&self, ...)` và middleware dùng user do `JwtAuth` (Bearer) hoặc session (không Bearer) đã nạp, rồi truyền `self.id`. Chuỗi `id` trong `Subject` được thư viện `parse` lại thành `u64` (`PermissionKey::parse`) rồi mã hóa `i64::try_from` khi bind; `id > i64::MAX` trả lỗi, không ghi dòng nào.

#### A.2.6 Bảng ánh xạ từng hàm công khai (đã đối chiếu với mã nguồn fork)

Tên phương thức dưới đây lấy từ `src/user.rs`, `src/registrar.rs`, `src/assignments.rs`, `src/scopes.rs`, `src/models.rs` của fork ở commit `3cbab6d`.

| Hàm hiện có trong `permissions.rs` | Thay bằng (API thật của thư viện) | Hành vi cần giữ / khác biệt |
|---|---|---|
| `has_role(user_id, role)` | `registrar.user(subject(id))?.has_role(role)` | `Identifier::Name` từ `&str`; role không tồn tại trả `Ok(false)` (thư viện tự bắt `RoleDoesNotExist`). 2 truy vấn như bản cũ. |
| `has_permission(user_id, perm)` | `user.check_permission_to(perm)` | Permission không tồn tại trả `Ok(false)` (bắt `PermissionDoesNotExist`). **Không** dùng `has_permission_to` vì hàm đó trả lỗi khi permission không tồn tại. Tính cả quyền trực tiếp lẫn qua role. |
| `role_names(user_id)` | `user.get_role_names()` | Sắp theo khóa chính role; chỉ role guard `api` (bản cũ không lọc guard; dữ liệu hiện chỉ có guard `api`, có test xác nhận). |
| `role_id_by_name(name)` | `registrar.find_role(name, GUARD, None)` và bắt `RoleDoesNotExist` thành `None`; lấy `role.id` | Còn caller là `tests/seed.rs:192`, nên giữ hàm mỏng, không xóa. |
| `permission_id_by_name(name)` | `registrar.find_permission(name, GUARD)` và bắt `PermissionDoesNotExist` thành `None`; lấy `permission.id` | Còn caller là `tests/seed.rs:193`. |
| `ensure_role(name)` | tìm `find_role`; thiếu thì `registrar.create_role(name, GUARD, None)` trong savepoint; lỗi tạo thì tìm lại | An toàn khi đồng thời, xem A.2.7. Trả `u64`. |
| `ensure_permission(name)` | tương tự với `find_permission`/`registrar.create_permission(name, GUARD)` | `create_permission` đã tự `forget_cached_permissions` sau commit. |
| `give_permission_to_role(role_id, perm_id)` | `Role::find(role_id)` rồi `registrar.role(&role).await?.give_permission_to(perm_id)` | `perm_id: u64` thành `Identifier::Id`; gắn lặp lại không lỗi. Role không tồn tại trả `laravel::Error::msg`. Chữ ký `(u64, u64)` giữ nguyên vì `folder.rs` và hai test còn dùng. |
| `assign_role(user_id, role_name)` | `ensure_role(name)` rồi `user.assign_role(&role)` | `&Role` chuyển thành `Identifier::Role{id, guard}` (kiểm guard). Thư viện dùng `insert_or_ignore`, không cung cấp `created_at`, nên cột nhận `CURRENT_TIMESTAMP` mặc định (21.7). Gắn lặp lại không đổi `created_at`. |
| `remove_role(user_id, role_name)` | `user.remove_role(role_name)`, bắt `RoleDoesNotExist` thành `Ok(())` | Thư viện trả lỗi khi role không tồn tại; bản cũ là no-op, nên wrapper phải bắt. Role chưa gắn thì xóa 0 dòng, không lỗi. Lỗi này phát sinh ở bước `SELECT`, không làm hỏng giao dịch PostgreSQL. |
| `users_with_role(role_name)` | `registrar.query_role(&Scope{guard: GUARD, team: None}, &[Identifier::Name(name.into())], false, User::query())` rồi `.order_by(User::id).get()` | `query_role` báo lỗi với role không tồn tại; wrapper bắt thành `Ok(vec![])`. Phụ thuộc morph của `User` (A.2.3). |
| `count_users_with_role(name)` (mới) | như trên nhưng gọi `.count()` | Cho last-admin guard (A.1.5). |
| `user_ids_with_role(name)` (mới) | như trên, `select_column(User::id)` | Cho cột Vai trò của `list_users` (A.1.7), tránh N+1. |
| `folder_permissions(user_id, folder_id)` | wrapper của LaraNAS: `has_role("admin")` thì `FolderPermissions::all_true()`; ngược lại bốn lần `check_permission_to("Folder.{id}.create|read|update|delete")` | Giữ đúng ngữ nghĩa cũ. Xem tối ưu ở A.2.9. |
| `roles_with_created_at(user_id)` | giữ truy vấn thô hiện có trên `model_has_roles` + `roles` (chỉ đọc) | Thư viện không trả `created_at` của bảng trung gian (21.10). Chỉ `authorize.rs:206` (`listFoldersOfUser`) gọi. Không thay bằng thứ tự khóa chính của `get_role_names()`. |
| `FolderPermissions`, `from_csv`, `all_true` | giữ nguyên là kiểu của LaraNAS | di chuyển sang `mod.rs`, không đổi |
| `MODEL_TYPE`, `GUARD` | giữ nguyên hằng | `CAUSER_TYPE_USER` vẫn bằng `MODEL_TYPE` |

`User::has_role`, `has_permission_to`, `assign_role`, `remove_role`, `role_names`, `folder_permissions` (`src/models/user.rs`) và `Folder::members`, `Folder::init_authored_folder` (`src/models/folder.rs`) giữ chữ ký, vì chúng chỉ gọi `permissions::*` (21.1). Hai test và `seed_common.rs` gọi `permissions::*`/`User::assign_role` nên cũng không phải sửa.

#### A.2.7 `ensure_role`/`ensure_permission` và race

`Registrar::find_or_create_role` của thư viện tìm rồi tạo nhưng không xử lý hai yêu cầu tạo cùng lúc (`create_role` lỗi khi trùng; bảng có `UNIQUE (name, guard_name)`). Trên PostgreSQL còn một bẫy: lệnh `INSERT` lỗi **làm hỏng cả giao dịch** đang mở, nên tìm lại trong cùng giao dịch sẽ lỗi `current transaction is aborted`. Do đó phần tạo chạy trong một giao dịch lồng nhau (savepoint):

```rust
pub async fn ensure_role(name: &str) -> laravel::Result<u64> {
    let registrar = registrar().await?;
    if let Some(role) = find_role_opt(&registrar, name).await? {
        return Ok(role.id);
    }
    // savepoint: lỗi trùng chỉ hủy phần INSERT, giao dịch ngoài vẫn dùng được
    match laravel::db::transaction(async |_| registrar.create_role(name, super::GUARD, None).await).await {
        Ok(role) => Ok(role.id),
        Err(create_error) => match find_role_opt(&registrar, name).await? {
            Some(role) => Ok(role.id),     // yêu cầu kia đã tạo xong
            None => Err(create_error),     // lỗi thật, không nuốt
        },
    }
}

async fn find_role_opt(registrar: &Registrar<Role>, name: &str) -> laravel::Result<Option<Role>> {
    match registrar.find_role(name, super::GUARD, None).await {
        Ok(role) => Ok(Some(role)),
        Err(e) if is_missing_role(&e) => Ok(None),
        Err(e) => Err(e),
    }
}
```

Không phân loại mã lỗi trùng khóa (dễ vỡ theo driver): nếu tạo lỗi mà tìm lại thấy dòng thì coi là thua cuộc đua, nếu không thấy thì trả lỗi gốc. Trên PostgreSQL, `INSERT` thứ hai chờ giao dịch thứ nhất commit rồi mới báo trùng, nên tìm lại luôn thấy dòng. `ensure_permission` cùng mẫu. Dùng lại cho `assign_role`, vì `Folder::init_authored_folder`, upload tạo thư mục và `set_role` có thể chạy đồng thời.

#### A.2.8 Bộ nhớ đệm

- Quyết định `has_role`/`check_permission_to` **không bao giờ đệm**: thư viện đọc DB ở mỗi lần kiểm tra (`docs/cache-and-events.md`), nên thu hồi role có hiệu lực ở lần kiểm tra kế (21.12, và 17.12). LaraNAS không thêm lớp đệm quyết định.
- Chỉ danh mục tên permission (`cached_permission_names`, dùng cho liệt kê quản trị) được đệm theo `PERMISSION_CACHE_KEY` với TTL `PERMISSION_CACHE_SECONDS`; LaraNAS hiện không gọi hàm này. Khóa đặt `laranas.permission.names` để không đụng `spatie.permission.names` nếu dùng chung kho; `PERMISSION_CACHE_STORE` bỏ trống, dùng kho mặc định (`CACHE_STORE=database`, `memory` khi test).
- Tạo permission qua `registrar.create_permission` tự làm mới danh mục sau commit; `delete_permission` cũng vậy. `delete_role` không đụng danh mục (role không nằm trong đó). Không còn SQL trực tiếp nào ghi permission, nên không cần gọi `forget_cached_permissions()` thủ công (21.13); nếu sau này có, phải gọi ngay sau.
- Lỗi kho cache lan ra như lỗi thường; lỗi sau commit không hoàn tác lần ghi đã commit.

#### A.2.9 Hiệu năng và tối ưu có điều kiện

`has_permission_to` của thư viện (đường `enable_wildcard_permission = false`) tải toàn bộ quyền của user qua `get_all_permissions()` (quyền trực tiếp: 2 truy vấn; qua role: `roles()` 2 + `role_has_permissions` 1 + nạp permission 1), khoảng 6 đến 8 truy vấn mỗi lần, so với 3 của bản cũ. `folder_permissions` gọi bốn lần, cộng `has_role("admin")`, khoảng 34 truy vấn so với 14. Hàm này nằm trên đường liệt kê thư mục/file (`serialize.rs::permissions_json`), nên nhân với số mục.

Thiết kế theo hai bước, không tối ưu sớm:

1. Triển khai đúng bảng ánh xạ (bốn lần `check_permission_to`), khớp Requirement 21.8.
2. Đo trên danh sách 50 thư mục bằng người dùng không phải admin. Nếu chậm hơn đáng kể so với `legacy`, thay phần thân bằng một lần `user.get_all_permissions()` rồi suy ra bốn giá trị bool bằng so khớp tên trong bộ nhớ (cùng kết quả, vì wildcard tắt và guard cố định). Thay đổi này phải kèm Property 53 (tương đương với bốn lần kiểm riêng lẻ) để chứng minh không đổi hành vi.

Admin toàn cục đi đường tắt `all_true()` sau một `has_role`, nên không bị ảnh hưởng.

#### A.2.10 Xóa user

`delete_user` gọi `target.delete()` (xóa bằng ORM), nên sự kiện `Deleted<User>` phát ra và listener của provider gọi `delete_model_assignments("App\\Models\\User", id)` trong giao dịch xóa, dọn `model_has_roles` và `model_has_permissions` (21.14; bản cũ để lại dòng mồ côi). Các đường xóa bằng query builder hoặc tắt sự kiện (hiện không có) phải tự gọi `registrar.delete_model_assignments(MODEL_TYPE, &id.to_string())` trong cùng giao dịch. `shared_drives::detach_user` chạy trước khi xóa, không đổi.

#### A.2.11 Đường ghi duy nhất (21.11)

Sau khi chuyển, các lệnh ghi vào năm bảng phân quyền chỉ nằm trong `library.rs` (thông qua thư viện). `legacy.rs` là mã tạm. Cổng kiểm tra cho CI (loại trừ `legacy.rs` và tệp ngoại lệ):

```powershell
Select-String -Path src\**\*.rs,tests\*.rs -Pattern 'db::table\("(model_has_roles|model_has_permissions|role_has_permissions|roles|permissions)"\)' |
  Where-Object { $_.Path -notmatch 'permissions\\legacy\.rs|permissions\\library\.rs' }
```

Kết quả hiện tại (đã kiểm): ngoài `permissions.rs`, chỉ `tests/seed.rs:36` (một lệnh `count`, chỉ đọc). Có thêm **một ngoại lệ cần người dùng xác nhận**: `tests/migration_preservation_prop.rs` dùng `INSERT INTO roles | permissions | model_has_roles | model_has_permissions | role_has_permissions` thô (12 chỗ) để dựng dữ liệu "trước khi migrate" với `created_at` cố định nhằm chứng minh migration giữ nguyên dữ liệu. Test này cố ý mô phỏng dữ liệu cũ do phần mềm khác ghi, nên không thể đi qua thư viện mà không phá mục đích. Đề xuất ghi ngoại lệ rõ ràng này vào Requirement 21.11 (cho phép fixture dữ liệu cũ trong đúng tệp đó), vì áp dụng nguyên văn "kể cả test" sẽ buộc viết lại test bảo toàn dữ liệu.

#### A.2.12 Kiểu ID và biên

- Khóa của `Role`, `Permission` và `ModelKey` đều `u64` (mặc định của gói ở `3cbab6d`), khớp `User.id: u64` (21.17). `i64` vẫn là `PermissionKey` hợp lệ nhưng LaraNAS không dùng.
- Giá trị `0` và `i64::MAX` đọc/ghi nhất quán; giá trị `> i64::MAX` trả `Err` (không panic, không ghi) vì `i64::try_from` thất bại khi bind (21.18 đến 21.20, Property 47).
- Wrapper không có phép ép `as` cho ID. Chuyển `Role.id`/`Permission.id` sang kiểu trả về `u64` là đồng nhất, không cần chuyển đổi.
- Không đổi lược đồ: `id`, `role_id`, `permission_id`, `model_id` vẫn `BIGINT`; framework 0.2 giải mã `u64` từ `BIGINT` bằng `i64::try_from` (A.0, 21.19).
- `crate::models::Role` có `created_at: Timestamp` không null, trong khi thư viện khai `Option<Timestamp>`. Dòng do thư viện tạo bằng `create!` được ORM điền `created_at`/`updated_at` (cần xác nhận bằng test A.2.13, vì nếu NULL thì `Role::query().count()`/factory của LaraNAS giải mã thất bại).

#### A.2.13 Chiến lược kiểm thử trên PostgreSQL (21.21 đến 21.23)

Fork chỉ kiểm thử trên SQLite (`docs/testing.md`); LaraNAS chạy PostgreSQL. Các test hành vi phân quyền (A.2.6, Property 48 đến 55) **không dùng SQLite**. Riêng test lược đồ và migration của A.2.17 (Property 56 đến 65) chạy trên cả PostgreSQL và SQLite, vì Requirement 21.38 yêu cầu cả hai; phần SQLite dựng DB tạm bằng `DATABASE_URL=sqlite://...` theo mẫu `tests/migration_preservation_prop.rs` (`database-sqlite` đã có ở dev-dependencies).

- **Môi trường.** `cargo test` đọc `.env.testing` (`DATABASE_URL=postgres://.../laranas_test`, `FILESYSTEM_DISK=local`). Lược đồ do migration của LaraNAS tạo (migration `2024_07_18_205049` gọi `spatie_permission::migrate` cộng migration `created_at` mới, A.2.17), không phải migration nhúng của thư viện. Mỗi test dùng `app::testing::create()` (có `refresh_database()`): chạy trong giao dịch được rollback trên bản sao DB riêng, nên không dọn tay và không tham chiếu id cố định (sequence không reset).
- **Bảo vệ không chạy nhầm SQLite.** Mỗi tệp test mới mở đầu bằng khẳng định chuỗi `DATABASE_URL` bắt đầu bằng `postgres`.
- **Tệp test.**
  - `tests/permissions_library.rs`: `#[laravel::test]` cho từng hàm ở bảng A.2.6 (21.22): role/permission không tồn tại, gắn/gỡ lặp lại, tên có dấu chấm (`Folder.3.admin`) khi wildcard tắt, quyền trực tiếp (`model_has_permissions`) và qua role, `users_with_role` theo `User::id`, `roles_with_created_at` theo thời điểm gắn, giá trị biên `0` và `i64::MAX` cho `assign_role` và `has_role` (21.20), truy vấn xác nhận pivot (`SELECT r.name, r.guard_name, m.model_type, m.created_at ...` ra `api`, `App\Models\User`, `created_at` không null, 21.7), và `User::META.morph == MODEL_TYPE`.
  - `tests/permissions_demo.rs` (21.23): chạy `laranas:db-seed --demo`, kiểm `user1` có đủ bốn quyền trên folder 2 (`Folder.2.admin`), `user2` (`Folder.3.editor`) và `user3` (`Folder.4.viewer`) chỉ có quyền đúng role trên folder của mình và không có quyền trên folder khác.
  - `tests/permissions_library_prop.rs`: property test (Property 41 đến 55), 100 ca mỗi property, sinh ca bằng `TestRunner` như `tests/audit_authorization_prop.rs` nhưng trên PostgreSQL; tên role/permission có hậu tố `uuid` để các ca không va nhau.
  - `tests/permissions_race.rs`: kiểm race của `ensure_role`/`ensure_permission`. Giao dịch rollback không đủ để thấy tranh chấp, nên test này tạo `Application` bằng `crate::configure()` (không `refresh_database`) trỏ vào `laranas_test`, bắn N tác vụ đồng thời với cùng một tên có `uuid`, rồi dọn chính các dòng đó bằng `registrar.delete_role`/`delete_permission` (vẫn qua thư viện).
- **Tương đương và đọc chéo giữa hai backend.** `legacy::*` và `library::*` đều gọi được trực tiếp, nên: (a) cùng một chuỗi thao tác sinh từ một seed chạy trên bản DB của test A bằng `legacy::` và test B bằng `library::`, so sánh kết quả quan sát được; (b) trong một test, ghi bằng `legacy::assign_role` rồi đọc bằng `library::has_role`/`role_names`, và ngược lại (không cần chuyển dữ liệu, 21.25, 21.26).
- **Cổng CI.** Bộ test này chạy với `--locked` trên PostgreSQL trước khi xóa `legacy.rs` (21.21). Test cũ (`tests/auth.rs`, `admin.rs`, `audit_authorization_prop.rs`, `comments_prop.rs`, ...) phải xanh với `PERMISSIONS_BACKEND=legacy` và `=library`; chạy `cargo test` hai lần với hai giá trị.

#### A.2.14 Rollout và rollback

1. PR 1 (R17 trên backend cũ): `role_policy`, middleware, `set-role`, trường `role`, giao diện. Chưa đụng `permissions.rs`.
2. PR 2 (R21, mặc định `legacy`): sửa thân migration `2024_07_18_205049` và thêm migration `2026_12_06_000200` (A.2.17, chỉ sau khi người dùng xác nhận, 21.31), đổi `Cargo.toml` thành `rev`, cập nhật `Cargo.lock`, chia `permissions.rs` thành `mod.rs`/`legacy.rs`/`library.rs`, đăng ký provider, morph `User`, test PostgreSQL. Chưa đổi hành vi mặc định.
3. PR 3: đặt mặc định `PERMISSIONS_BACKEND=library` khi 21.21 đến 21.24 qua; cập nhật `laranas/docs/laranas-compatibility-report.md` (kết luận "Adopted", giải thích từng chặn cũ, ghi commit `3cbab6d` và kết quả PostgreSQL, 21.28) và `laranas/AGENTS.md` (`permissions` là wrapper trên `spatie-laravel-permission`, giữ quy tắc guard `api`, `model_type`, tạo user test qua đường ứng dụng, 21.29).
4. Rollback bất kỳ lúc nào: đặt `PERMISSIONS_BACKEND=legacy` và khởi động lại; hoặc hoàn tác PR. Không có chuyển dữ liệu nào để đảo ngược (21.25).
5. PR 4 (riêng, sau xác nhận của người dùng): xóa `legacy.rs` và công tắc.

#### A.2.15 Điểm cần người dùng xác nhận hoặc khác với văn bản yêu cầu

| # | Nội dung | Đề xuất |
|---|---|---|
| 1 | Requirement 21.3 ghi `69f40cc` là commit của thư viện; thực tế là commit của LaraNAS. | Sửa 21.3 thành `3cbab6d72094c718d68c1cb1629ce47de4148915`. |
| 2 | Yêu cầu nêu 57 lỗi `expected i64, found u64`; ở HEAD `0e28706`, `cargo check --all-targets` thành công. | Giữ Bước 0 làm cổng kiểm tra; không còn sửa hàng loạt. |
| 3 | 21.11 cấm mọi `INSERT` thô "kể cả test", nhưng `tests/migration_preservation_prop.rs` cần fixture dữ liệu cũ. | Cho phép ngoại lệ có ghi chú trong đúng tệp đó. |
| 4 | 17.2 nói "migration hoặc seed tạo role `manager`". | Chỉ seed và tạo lười trong `set-role`; không migration ghi dữ liệu (tránh vi phạm 21.11). |
| 5 | Provider luôn đăng ký nên listener `Deleted<User>` chạy cả ở chế độ `legacy`. | Chấp nhận (chỉ dọn mồ côi); hoặc đăng ký có điều kiện nếu muốn nghiêm ngặt. |
| 6 | `folder_permissions` nhiều truy vấn hơn khi dùng thư viện. | Đo sau PR 2; chỉ tối ưu khi có số liệu, kèm Property 54. |
| 7 | Phương án B: sửa thân một migration đã chạy (ngoại lệ của 16.1). Cài đặt mới có tên chỉ mục và khóa chính do thư viện sinh, khác môi trường hiện có (21.33). | Chấp nhận; không ứng dụng nào tra theo tên chỉ mục. Ghi vào `laranas-compatibility-report.md` (16.1). |
| 8 | `schema::migrate` đọc `PermissionConfig.teams` từ `laravel::config()`. | Provider/config phải đăng ký trước khi chạy migration; test cấu hình khẳng định `teams = false` (A.2.17.4). |

#### A.2.16 Xử lý lỗi của Requirement 21

| Tình huống | Kết quả |
|---|---|
| Role/permission không tồn tại ở `has_*`, `remove_role`, `users_with_role` | `Ok(false)` / `Ok(())` / `Ok(vec![])`, không lỗi (giống bản cũ) |
| `ensure_*` thua cuộc đua tạo trùng | tìm lại và trả id của dòng đã có |
| `ensure_*` lỗi tạo mà không có dòng nào | trả lỗi gốc (HTTP 500 theo envelope mặc định) |
| `user_id > i64::MAX` | `Err`, không ghi, không panic |
| Giá trị `PERMISSIONS_BACKEND` lạ | ứng dụng không khởi động (lỗi khi resolve singleton đầu tiên) |
| `PERMISSION_TEAMS=true` hoặc `PERMISSION_WILDCARD=true` đặt nhầm | test cấu hình (smoke) khẳng định hai giá trị `false`; sai thì CI đỏ. `PERMISSION_TEAMS=true` còn làm `schema::migrate` tạo thêm cột `team_id`, nên phải bị chặn trước khi migrate (A.2.17.4) |
| Migration `created_at` chạy khi cột đã có | không làm gì, không lỗi (`has_column`, A.2.17.3) |
| Migration `created_at` chạy khi `model_has_roles` chưa tồn tại | trả lỗi rõ ràng (thứ tự tên bảo đảm bảng đã được tạo bởi `2024_07_18_205049`) |

#### A.2.17 Lược đồ phân quyền: sửa migration cũ và migration `created_at` mới (Requirement 21.32 đến 21.41)

Phần này thay mọi chỗ trước đây nói "migration phân quyền giữ nguyên, không có migration". Phương án B: nguồn tạo năm bảng cho **cài đặt mới** là thư viện (gọi từ migration của LaraNAS); **cơ sở dữ liệu hiện có** không chạy lại gì.

##### A.2.17.1 Migration đã sửa `2024_07_18_205049_create_permission_tables.rs` (21.32, 21.33)

Giữ nguyên tên tệp. Thân thay bằng một lời gọi:

```rust
// database/migrations/2024_07_18_205049_create_permission_tables.rs
use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    spatie_permission::migrate(tx).await
}
```

Đã đối chiếu với `forks/laravel-permission-rust/src/schema.rs` ở commit `3cbab6d`. Module `schema` là private ở rev này, nên migration gọi `spatie_permission::migrate(tx)`, bản re-export công khai của `schema::migrate`. Hàm này đọc `laravel::config().get::<PermissionConfig>()`; nếu `teams = false` thì gọi `migrate_for::<Role>`, tạo theo thứ tự `permissions`, `roles`, `role_has_permissions`, `model_has_roles`, `model_has_permissions`. Cột khóa do `R::Key::column(...)` tạo (`big_integer` unsigned; PostgreSQL bỏ qua `unsigned`, nên là `BIGINT`, 21.40). Khác bản cũ:

| Mục | Bản cũ (viết tay) | Bản thư viện (`teams = false`) |
|---|---|---|
| Tên chỉ mục `model_id, model_type` | `model_has_roles_model_id_model_type_index` | do builder tự sinh |
| Khóa chính của pivot | `model_has_roles_role_model_type_primary` | do builder tự sinh |
| `model_has_roles.created_at` | có (`use_current`) | **không có**, do migration mới bổ sung (A.2.17.2) |
| `roles`/`permissions` `created_at`, `updated_at` | `timestamps()` | `timestamps()` (qua `additional_columns`) |
| Khóa ngoại cascade | có | có |

Cài đặt mới nhận tên chỉ mục và khóa chính do thư viện sinh (21.33, được chấp nhận); môi trường hiện có giữ tên cũ. Không đoạn mã nào của LaraNAS tra cứu theo các tên đó (kiểm bằng `Select-String` trên `src/` khi triển khai).

##### A.2.17.2 Migration mới `2026_12_06_000200_add_created_at_to_model_has_roles_table.rs` (21.34, 21.35)

**Đặt tên.** `database/migrations/` hiện có migration mới nhất là `2026_12_06_000100_create_file_contents_table.rs`, và quy ước tên là `YYYY_MM_DD_HHMMSS_<mô_tả>.rs` (các tệp `2026_12_05_000100` đến `001200`, `2026_12_06_000100`). Tên mới `2026_12_06_000200_add_created_at_to_model_has_roles_table` sắp sau migration phân quyền (`2024_...` < `2026_...`) và sau mọi migration đang có, nên thỏa 21.34. Khi triển khai, nếu ngày thực tế đã có migration mới hơn, lấy số thứ tự kế tiếp sau migration mới nhất tại thời điểm đó.

**Kiểm tra tồn tại: API thật của `laravel-rust-database` 0.2.0** (đọc ở `~/.cargo/registry/src/.../laravel-rust-database-0.2.0/src/db/`, không suy từ Laravel PHP):

| Nhu cầu | API đã xác minh | Nơi |
|---|---|---|
| Lấy Schema từ transaction | `tx.schema()` (`&mut self` trả `Schema<'_>`) | `schema.rs:80` |
| Cột đã có chưa | `schema.has_column(table, column).await?` trả `Result<bool>`, so khớp không phân biệt hoa thường, chạy trên PostgreSQL, MySQL/MariaDB và SQLite | `schema/inspect.rs:179` (qua `has_columns`, `inspect.rs:237`) |
| Bảng đã có chưa | `schema.has_table(table).await?` | `schema/inspect.rs:142` |
| Thêm cột vào bảng có sẵn | `schema.alter(table, |table| { ... }).await?` | `schema.rs:171` |
| Cột timestamp mặc định giờ hiện tại | `table.timestamp("created_at").use_current()` | `schema/blueprint.rs:825` |

```rust
// database/migrations/2026_12_06_000200_add_created_at_to_model_has_roles_table.rs
use laravel::db::AnyTransaction;

// `schema::migrate` cua thu vien khong tao `model_has_roles.created_at`; ban cu
// viet tay co cot nay (`listFoldersOfUser` sort theo no). CSDL hien co da co cot
// -> khong lam gi. Cai moi -> them cot.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    if tx.schema().has_column("model_has_roles", "created_at").await? {
        return Ok(());
    }
    tx.schema()
        .alter("model_has_roles", |table| {
            table.timestamp("created_at").use_current();
        })
        .await
}
```

Hành vi theo từng tình huống:

| Tình huống | Kết quả |
|---|---|
| Cài mới trên PostgreSQL | `has_column` trả false; `ALTER TABLE ... ADD COLUMN created_at timestamp ... DEFAULT CURRENT_TIMESTAMP NOT NULL`; bảng rỗng nên không đụng dòng nào |
| Cài mới trên SQLite | SQLite không cho `ADD COLUMN` với mặc định không hằng số. Builder tự xử lý: `adds_in_place` trả false cho `ColumnValue::CurrentTimestamp`, nên `needs_rebuild` đúng và builder dựng lại bảng (`schema/compile.rs:163`, `1108` đến `1135`). Bảng còn rỗng nên an toàn; khóa ngoại và khóa chính được giữ qua đường rebuild của builder (kiểm bằng test) |
| CSDL hiện có (đã có cột) | `has_column` trả true, thoát ngay, không đổi lược đồ hay dữ liệu |
| Chạy lại lần hai | giống dòng trên, idempotent |

Migration này forward-only, không có `down`. Trên CSDL hiện có, migration này vẫn được ghi vào bảng `migrations` một lần (nó "chạy" nhưng không làm gì), đúng 21.36.

**Tác động tới test hiện có.** `tests/migration_preservation_prop.rs` coi mọi migration có tên sau `2026_12_03_100000_create_refresh_tokens_table` là "mới" và áp dụng lên snapshot cũ. Migration `created_at` thuộc nhóm đó nhưng không đổi dữ liệu nên snapshot không đổi. Test này chạy cả hai bước (cũ rồi mới) bằng cùng thân migration phân quyền đã sửa; do đó nó **không** chứng minh được kịch bản 21.39. Kịch bản đó cần test riêng ở A.2.17.5.

##### A.2.17.3 CSDL hiện có không chạy lại migration đã sửa (21.36, 21.41)

Đã đọc `laravel-rust-database` 0.2.0:

- `src/db/migrations.rs` (`Migrator::pending`, khoảng dòng 268): lấy tên đã chạy từ bảng `migrations` (`SELECT migration, batch FROM migrations`), tạo `BTreeSet` các tên, rồi lọc `migrations.by_name()` theo `!ran.contains(migration.name)`. Chỉ so tên. Không có checksum hay hash nội dung trong đường `migrate`.
- `src/db/migrations/refresh.rs`: `fnv1a` (khoảng dòng 198) chỉ tính dấu vân tay của bản dựng và schema dump để đặt tên khe CSDL test cho `refresh_database`. Khi thân migration hoặc mã crate đổi, các khe test được dựng lại một lần. Việc này không đụng CSDL thật và không tạo cảnh báo.

Hệ quả: sửa thân `2024_07_18_205049` không bị phát hiện và không báo lỗi trên CSDL hiện có, năm bảng giữ nguyên lược đồ cũ kể cả `created_at`, tên chỉ mục và khóa chính cũ. Kết quả kiểm tra này được ghi vào `laranas/docs/laranas-compatibility-report.md` cùng lý do dùng ngoại lệ 16.1 (21.41, 16.1). Rủi ro còn lại: nếu về sau crate đổi cơ chế để so nội dung, ngoại lệ này sẽ bị phát hiện; test A.2.17.5 (Property 65) là chốt chặn.

##### A.2.17.4 Phụ thuộc cấu hình: `schema::migrate` cần `PermissionConfig` trước khi migrate

`schema::migrate` gọi `laravel::config().get::<PermissionConfig>().is_some_and(|c| c.teams)`. Hai điều kiện rút ra:

1. Nếu `PermissionConfig` chưa được đăng ký, `get` trả `None` nên `teams` coi là `false` (an toàn, nhưng âm thầm). Nếu đã đăng ký với `PERMISSION_TEAMS=true`, thư viện tạo thêm cột `team_id` và đổi khóa chính, sai lược đồ LaraNAS.
2. `PermissionConfig` do `service_provider::<User, Role>()` cài qua closure `.config(...)` (`provider.rs`, `PermissionConfig::from_env(env)`), nên provider phải có trong `Application::configure()` của `src/app.rs` (A.2.3) và `PERMISSION_TEAMS=false` phải có trong `.env.example`, `.env.testing` (nếu có) và `src/testing.rs::configure` (`with_envs`).

Thiết kế khóa điều này bằng ba lớp:

- Cấu hình: `PERMISSION_TEAMS=false` đặt tường minh ở mọi nơi nêu trên, không dựa vào mặc định của thư viện.
- Thứ tự: provider đăng ký trong `src/app.rs::configure()`, là chỗ duy nhất cả `cargo run -- migrate` lẫn `app::testing::create()` (`refresh_database`) đều đi qua. Việc `.config(...)` của provider chạy trước migration trong cả hai đường **chưa được xác minh trong mã framework** (chưa đọc `laravel-rust` phần khởi tạo `Application`), nên được xác minh bằng test: sau khi chạy toàn bộ migration, `model_has_roles` không có cột `team_id` (Property 56) và `PermissionConfig.teams == false` (smoke test cấu hình ở A.2.16).
- Kiểm tra sớm (tùy chọn khi triển khai): migration phân quyền có thể trả lỗi nếu `PERMISSION_TEAMS` bật, bằng cách đọc cùng `PermissionConfig` trước khi gọi `schema::migrate`; không bắt buộc vì test đã chặn.

Đường chạy migration của test cũng dùng cùng `migrations()` (`laravel::db::migrations!(fn migrations = "database/migrations")` trong `src/app.rs`), nên không có bản sao lược đồ nào khác cần giữ đồng bộ. `with_schema(schema!("database/schema"))` chỉ có `.gitkeep`, tức không có schema dump che lấp migration.

##### A.2.17.5 Lược đồ giống nhau trên SQLite và PostgreSQL; chiến lược test (21.38 đến 21.40)

SQLite nhận đúng lược đồ như PostgreSQL vì cả hai đi qua cùng hai migration và cùng schema builder (builder tự dịch kiểu và tự dựng lại bảng khi cần, A.2.17.2). Không có lược đồ SQLite viết riêng.

| Tệp test | Nội dung |
|---|---|
| `tests/permissions_schema.rs` (PostgreSQL, `laranas_test`, `#[laravel::test]`) | khẳng định `DATABASE_URL` bắt đầu bằng `postgres`; sau toàn bộ migration: đủ năm bảng, `model_has_roles.created_at` tồn tại, không `team_id`, `assign_role` ghi `created_at` khác null (21.38); `information_schema.columns` cho `roles.id`, `permissions.id`, `role_has_permissions.role_id`/`permission_id`, `model_has_roles.role_id`/`model_id`, `model_has_permissions.permission_id`/`model_id` đều `data_type = 'bigint'` (21.40) |
| `tests/permissions_schema_sqlite_prop.rs` (SQLite tạm, theo mẫu `tests/migration_preservation_prop.rs`: DB tạm mỗi ca, `Migrator` và `Migrations::__new`) | cùng khẳng định cho SQLite với cơ sở dữ liệu trống (21.38) và property cho idempotence (Property 59) |
| `tests/permissions_old_schema.rs` (PostgreSQL và SQLite) | dựng lược đồ cũ bằng bản sao của thân cũ nằm trong chính tệp test (hàm `legacy_permission_tables(tx)`, chính là DDL viết tay cũ, có `created_at` và tên chỉ mục cũ), ghi dữ liệu mẫu role/permission/pivot bằng fixture INSERT (ngoại lệ fixture đã ghi ở A.2.11, cùng loại với `migration_preservation_prop.rs`), ghi tên mọi migration cũ vào bảng `migrations`, rồi chạy `migrate` với mã mới (21.39) |

Test `permissions_old_schema.rs` xác nhận: không bảng nào bị tạo lại (so sánh tên chỉ mục và khóa chính trước và sau), dữ liệu mẫu còn nguyên, migration `created_at` không đổi lược đồ, và Permission_Library đọc/ghi đúng (`has_role`, `check_permission_to`, `assign_role`, `roles_with_created_at`). Cách dựng tập `Migrations` tùy biến (thay thân phân quyền bằng bản cũ cho giai đoạn "trước") theo mẫu `split` và `Migrations::__new` của `migration_preservation_prop.rs`; chi tiết API được đối chiếu lại lúc triển khai.

Test PostgreSQL mới đi qua `app::testing::create()` nên được hưởng giao dịch rollback của `refresh_database`; test cần chạy chính migration (như `permissions_old_schema.rs` và phần "chạy lại") dùng DB tạm riêng, không dùng `laranas_test` dùng chung, để không để lại bảng.

Thứ tự trên cài mới: `2024_07_18_205049` tạo `model_has_roles`, các migration sau đó (`2024_07_25` đến `2026_12_06_000100`) có tên chỉ tạo bảng khác hoặc sửa `files`, rồi `2026_12_06_000200` thêm cột. Khi triển khai cần grep `model_has_roles` trong `database/migrations/` để xác nhận không migration trung gian nào chạm bảng này.

## Architecture

```
                     ┌────────────────────────────┐
request vào API      │   Browser_Shell (Inertia)   │
──────────────────▶  └──────────────┬─────────────┘
                                     │ POST /api/v1/admin/disks/*
                                     ▼
                     ┌────────────────────────────┐
                     │ handlers::admin_disks (mới) │  require_admin middleware
                     └──────────────┬─────────────┘
                                     │
                     ┌───────────────▼────────────────┐
                     │   services::disk_registry       │  DiskRegistry (logic thuần)
                     │   - CRUD Storage_Disk            │
                     │   - chọn disk đặt file (Placement)│
                     │   - usage/health cache            │
                     └───────┬───────────────┬─────────┘
                              │               │
              ┌───────────────▼──┐      ┌─────▼──────────────┐
              │ models::StorageDisk│      │ services::storage   │  (đã có, mở rộng)
              │ bảng storage_disks │      │ store_upload_on_disk │
              └────────────────────┘      │ read/delete_on_disk  │
                                           └─────────┬────────────┘
                                                      │ laravel::storage::disk("disk_<id>")
                                           ┌──────────▼───────────┐
                                           │ laravel-rust Disk     │  local / s3 (framework)
                                           └────────────────────────┘

Hàng đợi:  jobs::disk_health_check (mỗi 5 phút, Requirement 3)
           jobs::disk_migration    (Disk_Migration_Job hàng đợi, Requirement 5)
```

### Vị trí trong cây mã nguồn hiện có

| Thành phần | Tệp mới | Theo mẫu của |
|---|---|---|
| Model `StorageDisk` | `src/models/storage_disk.rs` | `src/models/share_link.rs` |
| Model `DiskMigration` | `src/models/disk_migration.rs` | `src/models/upload_session.rs` |
| Service đăng ký/CRUD disk | `src/services/disk_registry.rs` | `src/services/quota.rs` (cấu trúc Service + hàm thuần cho property test) |
| Service đo dung lượng & cache | `src/services/disk_usage.rs` | `src/services/dashboard.rs` |
| Service health check | `src/services/disk_health.rs` | `src/services/trash_purge.rs` |
| Service di chuyển dữ liệu | `src/services/disk_migration.rs` | `src/services/file_versions.rs` (copy + xác minh trước khi đổi con trỏ) |
| Service chọn disk khi upload | `src/services/placement.rs` | — (mới, logic thuần nhỏ) |
| Handlers admin | `src/http/handlers/admin_disks.rs` | `src/http/handlers/shared_drives.rs` (đã nằm dưới `/admin`) |
| Job kiểm tra sức khỏe | `src/jobs/disk_health_check.rs` | `src/jobs/trash_purge.rs` |
| Job di chuyển dữ liệu | `src/jobs/disk_migration.rs` | `src/jobs/thumbnail.rs` (job có tham số) |
| Migration | `database/migrations/2026_12_1x_..._create_storage_disks_table.rs` và tiếp theo | `2026_12_05_000900_create_user_quotas_table.rs` |

## Data Models

### Bảng `storage_disks` (Requirement 1.1)

```rust
// database/migrations/2026_12_10_000100_create_storage_disks_table.rs
use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("storage_disks", |table| {
            table.id();
            table.string("name");
            // "local" | "s3"
            table.string("driver");
            // JSON: mount_path (local) hoặc bucket/region/endpoint/access_key/
            // secret_key mã hoá (s3). Không bao giờ trả secret_key thô ra API/log.
            table.json("config");
            table.boolean("is_default").default(false);
            table.boolean("is_enabled").default(true);
            table.boolean("read_only").default(false);
            // "online" | "degraded" | "offline"; cập nhật bởi disk_health_check.
            table.string("health_status").default("online");
            table.text("health_message").nullable();
            table.timestamp("health_checked_at").nullable();
            table.timestamps();
        })
        .await
}
```

Migration tiếp theo tạo đúng một dòng Default_Disk từ `FILESYSTEM_DISK`/`AWS_*` (Requirement 1.2, 7.1) — đây là một **seed trong migration**, không phải thay đổi migration cũ, theo đúng mẫu "migration ghi dữ liệu" đã dùng ở `2026_12_05_...` khi cần giá trị khởi tạo.

### Bảng `disk_migrations` (Requirement 5.2)

```rust
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("disk_migrations", |table| {
            table.id();
            table.foreign_id("source_disk_id").constrained_to("storage_disks");
            table.foreign_id("target_disk_id").constrained_to("storage_disks");
            // "queued" | "running" | "cancelled" | "completed" | "failed"
            table.string("status").default("queued");
            table.big_integer("total_files").default(0_i64);
            table.big_integer("moved_files").default(0_i64);
            table.big_integer("failed_files").default(0_i64);
            table.big_integer("bytes_moved").default(0_i64);
            table.timestamp("started_at").nullable();
            table.timestamp("finished_at").nullable();
            table.timestamps();
        })
        .await
}
```

### Cột mới trên `files` (Requirement 4.1)

```rust
// database/migrations/2026_12_10_000300_add_disk_id_to_files_table.rs
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .table("files", |table| {
            table
                .foreign_id("disk_id")
                .nullable()
                .constrained_to("storage_disks")
                .null_on_delete();
        })
        .await
}
```

`disk_id = NULL` tiếp tục có nghĩa "Default_Disk", khớp Requirement 4.1 và giữ hành vi của mọi file hiện có mà không cần backfill.

### Bảng `placement_rules` (Requirement 4.11)

```rust
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("placement_rules", |table| {
            table.id();
            // Đúng một trong hai được đặt (kiểm tra ở service, không ở CHECK
            // constraint — PG/SQLite có cú pháp CHECK khác nhau, service đủ).
            table.foreign_id("folder_id").nullable().constrained_to("folders").cascade_on_delete();
            table.foreign_id("shared_drive_id").nullable().constrained_to("shared_drives").cascade_on_delete();
            table.foreign_id("disk_id").constrained_to("storage_disks");
            table.timestamps();
        })
        .await
}
```

### Model `StorageDisk`

```rust
// src/models/storage_disk.rs
use laravel::model::model;
use laravel::time::Timestamp;
use serde_json::Value;

#[model]
pub struct StorageDisk {
    pub id: i64,
    pub name: String,
    pub driver: String,       // "local" | "s3"
    pub config: Value,        // xem DiskConfig::from_json / to_json
    pub is_default: bool,
    pub is_enabled: bool,
    pub read_only: bool,
    pub health_status: String,
    pub health_message: Option<String>,
    pub health_checked_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
```

`config` (JSON) được đọc/viết qua một struct Rust kiểu `DiskConfig { Local { mount_path }, S3 { bucket, region, endpoint, access_key, secret_key_encrypted } }` trong `services::disk_registry`, không phải trực tiếp bằng `Value` ở handler — tránh rò `secret_key` qua `Debug`/log ngẫu nhiên (Requirement 1.9).

## Components and Interfaces

Tất cả route mới nằm trong `src/routes/api.rs`, dưới `route.prefix("/admin").middleware(require_admin)` đã có sẵn (cùng khối với `shared-drives::*`), giữ đúng hợp đồng `{success, message?, data?}` của `src/http/respond.rs`.

```rust
// bổ sung trong khối route.prefix("/admin")... đã có
route.post("/disks", admin_disks::index);
route.post("/disks/create", admin_disks::store);
route.post("/disks/update", admin_disks::update);
route.post("/disks/delete", admin_disks::destroy);
route.post("/disks/default", admin_disks::set_default);
route.post("/disks/rescan", admin_disks::rescan);
route.post("/disks/usage", admin_disks::usage);          // nhận disk_id trong body
route.post("/disks/migrate", admin_disks::migrate);
route.post("/disks/migrations/list", admin_disks::migrations_show);
route.post("/disks/migrations/cancel", admin_disks::migrations_cancel);
route.post("/placement-rules", admin_disks::placement_rules_index);
route.post("/placement-rules/create", admin_disks::placement_rules_store);
route.post("/placement-rules/delete", admin_disks::placement_rules_destroy);
```

Yêu cầu nêu `GET`/`{id}` trong URL (ví dụ `GET /api/v1/admin/disks/{id}/usage`) theo kiểu REST chuẩn, nhưng **toàn bộ API hiện có của LaraNAS là POST với id trong body** (xem ghi chú đầu `src/routes/api.rs`: "Tat ca API goc deu POST, giu nguyen method"). Thiết kế này giữ quy ước đó để nhất quán với phần còn lại của ứng dụng — các route trên nhận `disk_id`/`id` trong JSON body, không trong path. Đây là một lệch có chủ đích với văn bản yêu cầu nhằm tuân thủ Requirement 16.2 (giữ nguyên quy ước route hiện có); tasks.md sẽ ghi rõ lựa chọn này.

### `services::disk_registry::DiskRegistry`

```rust
pub struct DiskRegistry;

impl DiskRegistry {
    pub async fn list_with_usage() -> laravel::Result<Vec<DiskSummary>>;
    pub async fn create(input: CreateDiskInput) -> Result<StorageDisk, DiskError>;
    pub async fn update(id: i64, input: UpdateDiskInput) -> Result<(), DiskError>;
    pub async fn delete(id: i64) -> Result<(), DiskError>;
    pub async fn set_default(id: i64) -> laravel::Result<()>;
    pub async fn rescan(id: i64) -> laravel::Result<RescanReport>;

    /// Validate mount_path: tồn tại, là thư mục, ghi được, nằm dưới
    /// `DISKS_MAX_LOCAL_MOUNT_ROOT` nếu biến đó được đặt, và không có `..`
    /// hoặc symlink thoát ra ngoài root (Requirement 1.6, 7.7, 7.8).
    pub fn validate_mount_path(path: &Path) -> Result<(), DiskError>;

    /// Thử ghi + đọc + xoá một object test trên bucket S3 trước khi tạo
    /// dòng (Requirement 1.5, 1.7).
    pub async fn probe_s3(config: &S3DiskConfig) -> Result<(), DiskError>;

    /// Build `laravel::storage::Disk` của framework cho một Storage_Disk,
    /// dùng ở `services::storage::*_on_disk`.
    pub fn framework_disk(disk: &StorageDisk) -> laravel::Result<laravel::storage::Disk>;
}

pub enum DiskError {
    InvalidMountPath(String),   // -> 400
    ConnectionFailed(String),   // -> 400
    HasFiles(i64),              // -> 409, kèm số file
    IsDefault,                  // -> 409
    DriverOrMountPathLocked,    // -> 400 (đang có file, Requirement 1.11)
}
```

`validate_mount_path` và `probe_s3` là các hàm **thuần hoặc gần-thuần** (không phụ thuộc DB) để property test chạy được không cần fixture nặng.

### `services::placement::choose_disk`

```rust
/// Chọn Storage_Disk cho file mới trong `folder_id` (Requirement 4.3–4.5).
/// Thứ tự ưu tiên: rule theo folder gốc > rule theo Shared_Drive > Default_Disk.
pub async fn choose_disk(folder_id: i64) -> laravel::Result<StorageDisk>;

/// Phần thuần của choose_disk, dùng cho property test: cho một tập rule
/// và folder/drive đã biết, trả chỉ số rule khớp (nếu có) hoặc None.
pub fn match_rule(rules: &[PlacementRule], folder_chain: &[i64], drive_id: Option<i64>) -> Option<&PlacementRule>;
```

### `services::storage` (mở rộng, không phá API cũ)

```rust
// Giữ nguyên các hàm cũ (store_upload, read_object, delete_object, unique_name)
// hoạt động trên Default_Disk như hiện tại.

/// Như store_upload nhưng ghi vào disk cụ thể; trả lỗi service-level khi
/// disk bị disable/read-only/offline (503) hoặc hết dung lượng (507)
/// (Requirement 4.6, 4.7).
pub async fn store_upload_on_disk(disk: &StorageDisk, file: &UploadedFile, name: &str) -> Result<String, UploadToDiskError>;

/// path -> framework Disk đúng của file (disk_id hoặc Default_Disk), rồi gọi
/// `.get()/.delete()/.exists()` (Requirement 4.8, 4.9).
pub async fn read_object_for_file(file: &File) -> laravel::Result<Bytes>;
pub async fn delete_object_for_file(file: &File) -> laravel::Result<()>;
```

Mọi điểm gọi hiện có trong `files.rs`, `share_links.rs`, `file_versions.rs` cho luồng **ghi mới** sẽ gọi `placement::choose_disk` rồi `store_upload_on_disk`; cho luồng **đọc/xoá file đã tồn tại** sẽ đổi từ `storage::get/delete` trực tiếp sang `storage_service::read_object_for_file(&file)` / `delete_object_for_file(&file)` — đây là thay đổi tại điểm gọi, không đổi chữ ký hàm cũ, nên các route `/api/v1/file/*`, `/api/v1/folder/*` giữ đúng `{success, message?, data?}` và mã trạng thái (Requirement 4.10).

### Health check (Requirement 3)

```rust
// src/jobs/disk_health_check.rs — đăng ký trong src/console/mod.rs:
// schedule.job(crate::jobs::DiskHealthCheckJob).every_minutes(5);
#[derive(Queueable)]
pub struct DiskHealthCheckJob;

#[job]
impl DiskHealthCheckJob {
    pub async fn handle(self) -> laravel::Result<()> {
        DiskHealthService::check_all_enabled().await
    }
}
```

```rust
pub struct DiskHealthService;

impl DiskHealthService {
    pub async fn check_all_enabled() -> laravel::Result<()>;

    /// Chạy probe trên một disk, đo thời gian, cập nhật health_status/
    /// health_message/health_checked_at, và gửi thông báo Admin khi
    /// chuyển từ online sang offline/degraded (Requirement 3.4–3.7).
    pub async fn check_one(disk: &StorageDisk) -> laravel::Result<HealthResult>;

    /// Phần thuần: phân loại trạng thái từ kết quả probe + thời gian đo
    /// (Requirement 3.5, 3.6). Tách riêng để property test không cần I/O.
    pub fn classify(probe_ok: bool, elapsed: Duration) -> HealthStatus; // Online | Degraded | Offline
}
```

### Di chuyển dữ liệu (Requirement 5)

```rust
// src/jobs/disk_migration.rs
#[derive(Queueable)]
pub struct DiskMigrationJob {
    pub migration_id: i64,
}

#[job]
impl DiskMigrationJob {
    pub async fn handle(self) -> laravel::Result<()> {
        DiskMigrationService::run(self.migration_id).await
    }
}
```

```rust
pub struct DiskMigrationService;

impl DiskMigrationService {
    /// Tạo Disk_Migration_Job ở trạng thái queued + dispatch job hàng đợi
    /// (Requirement 5.1); từ chối nếu target == source (5.10), nếu target
    /// không đủ free (5.9), hoặc đã có job queued/running trên source (5.11).
    pub async fn create(source_id: i64, target_id: i64) -> Result<DiskMigration, MigrateError>;

    /// Xử lý từng file: copy sang đích, so sánh Content_Hash nguồn/đích,
    /// chỉ sau đó cập nhật files.disk_id và xoá nguồn (Requirement 5.3).
    /// Hash khác -> xoá bản đích, giữ nguồn, failed_files += 1, ghi log (5.4).
    /// Bỏ qua file đã có disk_id == target (resume, 5.6).
    async fn migrate_one(migration: &DiskMigration, file: &File) -> laravel::Result<StepOutcome>;

    pub async fn cancel(migration_id: i64) -> laravel::Result<()>;
}
```

Trong lúc `files.disk_id` chưa được cập nhật cho một file, mọi request đọc file đó vẫn thấy `disk_id` cũ nên tự động đọc từ nguồn (Requirement 5.5) — không cần cờ trạng thái riêng, đây là hệ quả tự nhiên của việc chỉ đổi `disk_id` *sau khi* xác minh hash ở đích.

## Error Handling

| Tình huống | Mã HTTP | Nguồn envelope |
|---|---|---|
| `mount_path` không hợp lệ (1.6), thoát `DISKS_MAX_LOCAL_MOUNT_ROOT` (7.8) | 400 | `respond::bad_request` |
| Kết nối S3 probe thất bại khi tạo disk (1.7) | 400 | `respond::bad_request` |
| Không phải Admin gọi `/api/v1/admin/disks/*` (1.8) | 403 | `require_admin` middleware (đã có) |
| Đổi `driver`/`mount_path` khi disk có file (1.11) | 400 | `respond::bad_request` |
| Disk đích/nguồn chọn để upload bị disable/read-only/offline (4.6) | 503 | handler mới `respond::fail(503, ...)` |
| Disk local hết chỗ so với file upload (4.7) | 507 | `respond::fail(507, ...)` kèm `free` bytes |
| Xoá disk còn file (6.1) hoặc đang là default (6.2) | 409 | `respond::fail(409, ...)` |
| Tắt `is_enabled` khi disk còn file (6.5) | 409 | `respond::fail(409, ...)` |
| Tạo migration khi đích không đủ chỗ (5.9) | 507 | `respond::fail(507, ...)` |
| `target_disk_id == source_disk_id` (5.10) | 400 | `respond::bad_request` |
| Đọc/tải file thuộc disk `offline` (3.8) | 503 | middleware kiểm tra trước khi gọi `read_object_for_file` |

Tất cả theo đúng mẫu `src/http/respond.rs` hiện có (`fail(status, message)`), không cần thêm cơ chế lỗi mới.

## Mô hình vai trò (Requirement 17)

> **Bản tóm tắt.** Thiết kế đầy đủ và có hiệu lực của Requirement 17 nằm ở **A.1** (Phần A, đầu tài liệu): `role_of` dùng `role_names`, middleware không dùng `?`, `set-role` ở module `user_roles` với khóa chống race admin cuối cùng, trường `role` trong phản hồi xác thực. Các chữ ký `i64` trong mục này đọc là `u64`.

### Nguyên tắc

Không thêm cột `role`/`is_admin` vào `users` (Requirement 17.1). Ba Vai_Trò_Toàn_Cục suy ra từ bảng role/permission kiểu Spatie đã có (`model_has_roles`, `roles`), giống hệt cách `admin` đang hoạt động:

- **Admin**: `has_role(user_id, "admin")` đúng.
- **Manager**: `has_role(user_id, "manager")` đúng và không có `admin`.
- **Member**: không có cả hai.

Role `manager` được tạo bằng `permissions::ensure_role("manager")` — hàm này đã tồn tại (`src/services/permissions.rs:162`), không cần hạ tầng mới. Seed/migration chỉ gọi hàm đó, không chèn permission nào cho `manager` lúc tạo; `manager` không tự mang `Folder.{id}.*` nào (Requirement 17.15) — quyền thư mục của Manager chỉ đến từ việc được cấp `Folder_Role` như bất kỳ user khác.

### `services::role_policy::RolePolicy`

Thành phần trung tâm mới, theo mẫu `struct Service` thuần của `quota.rs`/`permissions.rs`, dùng cho mọi handler và middleware mới của Requirement 1–7, 17, 18, 19 (Requirement 17.10):

```rust
// src/services/role_policy.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GlobalRole {
    Member,
    Manager,
    Admin,
}

pub struct RolePolicy;

impl RolePolicy {
    /// Admin -> Admin; "manager" -> Manager; khác -> Member (Requirement 17.3).
    pub async fn role_of(user_id: u64) -> laravel::Result<GlobalRole> {
        if permissions::has_role(user_id, "admin").await? {
            return Ok(GlobalRole::Admin);
        }
        if permissions::has_role(user_id, "manager").await? {
            return Ok(GlobalRole::Manager);
        }
        Ok(GlobalRole::Member)
    }

    /// Tập Shared_Drive mà `user_id` giữ Folder_Role `admin` trên thư mục
    /// gốc (Manager_Scope phần Shared_Drive, Requirement 17 Glossary).
    pub async fn managed_drive_ids(user_id: u64) -> laravel::Result<HashSet<u64>>;

    /// Manager_Scope đầy đủ cho Disk_Assignment: managed_drive_ids cộng mọi
    /// Assigned_Folder mà `user_id` giữ Folder_Role `admin` trực tiếp
    /// (Requirement 19 Glossary "Manager_Scope").
    pub async fn managed_assignment_ids(user_id: u64) -> laravel::Result<HashSet<u64>>;
}
```

`managed_drive_ids`/`managed_assignment_ids` đọc trực tiếp từ `model_has_roles` ở mỗi lời gọi (không cache) — đúng tinh thần Requirement 17.12 ("vai trò đọc từ CSDL ở mỗi yêu cầu") và tự động phản ánh Requirement 18.15 (mất Folder_Role `admin` trên Shared_Drive thì rơi khỏi Manager_Scope ngay yêu cầu kế tiếp, không cần thao tác dọn dẹp).

### Middleware mới

```rust
// src/http/middleware/require_manager_or_admin.rs — mẫu require_admin.rs
#[middleware]
pub async fn require_manager_or_admin(request: Request, next: Next) -> Response {
    let authorized = match request.user().await {
        // Không dùng `?` (hàm trả Response); lỗi DB coi là từ chối. Xem A.1.3.
        Ok(Some(user)) => RolePolicy::role_of(user.id).await.map(|r| r != GlobalRole::Member).unwrap_or(false),
        _ => false,
    };
    if !authorized {
        return respond::forbidden(messages::permission_denied()).into_response();
    }
    next.run(request).await
}
```

Dùng cho các route đọc chung (`/admin/disks/list`, `/usage`, `/migrations/show`, `/admin/disks/assignments/list`, `/show`). Route chỉ-Admin tiếp tục dùng `require_admin` sẵn có không đổi.

### Route và handler mới

```rust
// thêm trong src/routes/api.rs, nhóm Authenticate::via::<JwtAuth>()
// set-role nằm TRONG khối route.prefix("/admin").middleware(require_admin) dưới dạng
// route.post("/users/set-role", user_roles::update); (xem A.1.4)
route.post("/disk-assignments/mine", disk_assignments::mine);  // mọi user đã xác thực, không require_admin
```

### `set_role` (Requirement 17.4–17.8)

```rust
// Bản phác cũ; bản có hiệu lực là user_roles::update ở A.1.4 (không dùng users_with_role().len())
pub async fn set_role(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    if !admin.has_role("admin").await? {
        return Ok(respond::forbidden(messages::permission_denied()));
    }
    // user_id, role trong body; role ngoài {member,manager,admin} -> 400 (17.7).
    // Last-admin guard (17.6): nếu target hiện là admin và role mới khác
    // "admin", đếm admin còn lại SAU khi đổi (loại target khỏi đếm nếu role
    // hiện tại là admin); bằng 0 -> 400. Đếm bằng
    // `permissions::users_with_role("admin").len()` trong cùng transaction
    // để tránh race giữa đếm và ghi.
    // Đổi role: remove_role("admin"), remove_role("manager") rồi assign_role
    // theo role mới (idempotent, không phá Folder_Role — Requirement 17.8).
    // Ghi activity log: causer=admin.id, target=user_id, role cũ, role mới.
}
```

## Ma trận quyền (Requirement 18)

`RolePolicy` là điểm kiểm tra duy nhất; không có cơ chế kiểm quyền thứ hai cho Requirement 1–7/19. Mỗi handler mới gọi một trong ba kiểu kiểm tra, tương ứng ba cột của Permission_Matrix ở Requirement 18:

```rust
// src/services/role_policy.rs (tiếp)
pub enum Access {
    Denied,         // -> 403 messages::permission_denied()
    ReadRedacted,   // -> đọc được, che `config`/`mount_path` (Manager xem disk)
    Full,           // -> cho thao tác
}

impl RolePolicy {
    /// Dùng cho route đọc disk (list/usage/show/migrations/show).
    pub fn disk_read_access(role: GlobalRole) -> Access {
        match role {
            GlobalRole::Admin => Access::Full,
            GlobalRole::Manager => Access::ReadRedacted,
            GlobalRole::Member => Access::Denied,
        }
    }

    /// Dùng cho route ghi Placement_Rule hoặc Disk_Assignment phạm vi
    /// Shared_Drive/Manager_Scope (Requirement 4.12-4.13, 19.16-19.20).
    /// `scope_ids` là Manager_Scope của người gọi; `target_scope_id` là
    /// Shared_Drive hoặc assignment đích.
    pub fn scoped_write_access(role: GlobalRole, scope_ids: &HashSet<i64>, target_scope_id: i64) -> Access {
        match role {
            GlobalRole::Admin => Access::Full,
            GlobalRole::Manager if scope_ids.contains(&target_scope_id) => Access::Full,
            _ => Access::Denied,
        }
    }
}
```

Mọi handler mới của Requirement 1, 4 (Placement_Rule), 6, 19 gọi một trong hai hàm trên rồi `match` kết quả thành phản hồi; không handler nào tự viết lại logic `has_role`/Manager_Scope. Hàm thuần `scoped_write_access`/`disk_read_access` không chạm DB nên property test chạy không cần fixture (Requirement 18.2, 18.5, 18.6, 18.16, 18.17 đều là các lát của cùng hai hàm này với đầu vào vai trò/scope khác nhau).

Che `config` (Requirement 18.3): khi `Access::ReadRedacted`, lớp serialize JSON của `StorageDisk`/`DiskAssignment` bỏ hẳn khoá `config`/`mount_path` khỏi object trả về (không trả `null` — tránh để lộ rằng trường tồn tại với kiểu dữ liệu nào), còn `id`, `name`, `driver`, `is_default`, `is_enabled`, `read_only`, Disk_Health, Disk_Usage giữ nguyên.

## Gán thư mục trên ổ đĩa cho người dùng (Requirement 19)

### Vị trí trong cây mã nguồn

| Thành phần | Tệp mới | Theo mẫu của |
|---|---|---|
| Model `DiskAssignment` | `src/models/disk_assignment.rs` | `src/models/share_link.rs` |
| Service gán/CRUD + Effective_Quota | `src/services/disk_assignments.rs` | `src/services/shared_drives.rs` (cấu trúc `Service` + `enum Error`, cùng mô hình folder gốc cấp quyền đệ quy) |
| Handler admin | `src/http/handlers/disk_assignments.rs` | `src/http/handlers/shared_drives.rs` |
| Migration | `database/migrations/2026_12_10_000600_create_disk_assignments_table.rs` | `2026_12_05_001000_create_shared_drives_table.rs` |

Lựa chọn này lặp lại đúng mô hình Shared_Drive đã có: một `Disk_Assignment` cũng là "một thư mục gốc cấp quyền cho nhiều người", chỉ khác là Shared_Drive không gắn với một Storage_Disk cụ thể còn Disk_Assignment có `disk_id` và `quota_bytes` riêng, và một assignment chỉ có đúng một Assigned_User chính (chủ gán) thay vì nhiều thành viên ngang hàng — vẫn dùng chung cơ chế `Folder.{id}.admin|editor|viewer` (Requirement 19.15) nên `Assigned_Folder.assign_roles_to_user`/`remove_roles_from_user` (đã có trong `folder.rs:174`) được tái dùng nguyên vẹn cho `permissions/set`/`permissions/remove`.

### Bảng `disk_assignments` (Requirement 19.1)

```rust
// database/migrations/2026_12_10_000600_create_disk_assignments_table.rs
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("disk_assignments", |table| {
            table.id();
            table.foreign_id("disk_id").constrained_to("storage_disks");
            table.foreign_id("user_id").constrained_to("users");
            table.foreign_id("folder_id").constrained_to("folders");
            // Chuẩn hoá: không dấu `/` đầu/cuối, rỗng nghĩa là gốc Mount_Path.
            table.string("subpath").nullable();
            // null = không giới hạn theo assignment (Requirement 19 Glossary).
            table.big_integer("quota_bytes").nullable();
            table.big_integer("used_bytes").default(0_i64);
            // "active" | "revoked".
            table.string("status").default("active");
            table.foreign_id("created_by").constrained_to("users");
            table.timestamps();
            table.index(["disk_id", "status"]);
            table.index(["user_id", "status"]);
        })
        .await
}
```

Không sửa `users`, `folders`, `files` hay `user_quotas` ngoài cột `files.disk_id` đã thêm ở Requirement 4 (Requirement 19.1). `folder_id` không nullable: mọi assignment — kể cả tạo bằng `name` (19.4) — luôn có một `Folder` thật phía sau; nhánh `name` tạo `Folder` mới trước khi insert `disk_assignments`, trong cùng transaction.

### Model

```rust
// src/models/disk_assignment.rs
#[model]
pub struct DiskAssignment {
    pub id: i64,
    pub disk_id: i64,
    pub user_id: i64,
    pub folder_id: i64,
    pub subpath: Option<String>,
    pub quota_bytes: Option<i64>,
    pub used_bytes: i64,
    pub status: String, // "active" | "revoked"
    pub created_by: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
```

### `services::disk_assignments::DiskAssignmentService`

```rust
pub enum AssignmentError {
    DiskUnavailable,         // -> 503 (19.6)
    UserInvalid(Vec<String>),// -> 422 data.errors (19.7)
    InvalidSubpath(String),  // -> 400 (19.8)
    Conflict { with_id: i64 },// -> 409 (19.5, 19.9)
    LockedByFiles,           // -> 400, đổi disk_id/subpath khi có file (19.12)
    Revoked,                 // -> 409, tạo Folder_Role mới trên assignment revoked (19.38)
    Forbidden,                // -> 403 (Manager ngoài Manager_Scope, Requirement 18/19.20)
}

pub struct DiskAssignmentService;

impl DiskAssignmentService {
    /// Tạo mới (nhánh `name`: tạo Folder gốc mới; nhánh `folder_id`: gán
    /// folder có sẵn). Trong một transaction: validate disk (19.6), validate
    /// subpath (19.8), kiểm xung đột tổ tiên/con cháu theo folder_id hoặc
    /// subpath chuẩn hoá trên cùng disk (19.5, 19.9), insert `disk_assignments`,
    /// gọi `folder.init_authored_folder()` nếu Folder mới, gọi
    /// `folder.assign_roles_to_user(&user, role)` (19.4). Với disk `local`
    /// và subpath chưa tồn tại: tạo thư mục trong Mount_Path (19.10); với
    /// `s3`: không tạo object, subpath chỉ là tiền tố.
    pub async fn create(input: CreateAssignmentInput, actor: &User) -> Result<DiskAssignment, AssignmentError>;

    /// Đổi `name`: cập nhật `folders.name`. Đổi `disk_id`/`subpath` khi
    /// assignment đang có file (`used_bytes > 0` hoặc còn file sống trong
    /// cây) -> `LockedByFiles` (19.12).
    pub async fn update(id: i64, input: UpdateAssignmentInput, actor: &User) -> Result<(), AssignmentError>;

    /// Đổi `user_id`: gỡ Folder_Role của Assigned_User cũ, cấp Folder_Role
    /// cho người mới theo `role` yêu cầu, giữ `folder_id`, `subpath`,
    /// `disk_id`, `quota_bytes`, `used_bytes`, mọi `files.user_id` không đổi.
    /// Nếu assignment đang `revoked`, đặt lại `status = "active"` (19.35,
    /// 19.36, 19.41). Chạy trong một transaction.
    pub async fn reassign(id: i64, new_user_id: i64, role: &str, actor: &User) -> Result<(), AssignmentError>;

    /// Đặt `status = "revoked"`, gỡ mọi Folder_Role của Assigned_User trên
    /// Assigned_Folder. KHÔNG xoá Folder, file, File_Version, nội dung trên
    /// Storage_Disk hay `quota_bytes` (19.37, 19.39: không có biến thể xoá).
    pub async fn revoke(id: i64, actor: &User) -> Result<(), AssignmentError>;

    /// Đặt Assignment_Quota; giá trị mới có thể nhỏ hơn `used_bytes` hiện
    /// tại — vẫn lưu, không xoá/cắt/chuyển gì, trả `warning` khi vậy (19.30).
    pub async fn set_quota(id: i64, quota_bytes: Option<i64>, actor: &User) -> Result<SetQuotaResult, AssignmentError>;

    /// Effective_Quota còn lại cho một lần ghi của `user_id` vào cây của
    /// assignment: `min(User_Quota còn lại, Assignment_Quota còn lại)`;
    /// Assignment_Quota `None` nghĩa là không giới hạn (vô hạn) nên chỉ
    /// User_Quota áp dụng (19.27, 19.29).
    pub fn effective_remaining(user_remaining: i64, assignment_quota: Option<i64>, assignment_used: i64) -> i64;

    /// Tìm Disk_Assignment `active` chứa `folder_id` (đi ngược lên cha),
    /// dùng ở `placement::choose_disk` (ưu tiên hơn Placement_Rule,
    /// Requirement 4.14) và ở kiểm tra quota khi ghi (19.27).
    pub async fn assignment_for_folder(folder_id: i64) -> laravel::Result<Option<DiskAssignment>>;

    /// Tất cả Disk_Assignment `active` của chính `user_id`, hoặc mà
    /// `user_id` giữ bất kỳ Folder_Role trên Assigned_Folder (19.14).
    pub async fn mine(user_id: i64) -> laravel::Result<Vec<DiskAssignment>>;

    /// Gọi TRƯỚC khi xoá tài khoản (giống `SharedDriveService::detach_user`):
    /// đặt mọi Disk_Assignment của `user_id` thành `revoked`, giữ nguyên file
    /// và thư mục (19.40).
    pub async fn detach_user(user_id: i64) -> laravel::Result<()>;
}
```

### Effective_Quota và kế toán `used_bytes` (Requirement 19.25–19.33)

`QuotaService` (đã có) mở rộng thêm nhánh thứ ba cho `QuotaAccount`, song song với `User`/`Drive` hiện có:

```rust
// src/services/quota.rs (mở rộng)
pub enum QuotaAccount {
    User(i64),
    Drive(i64),
    Assignment(i64), // disk_assignments.id — MỚI
}

impl QuotaService {
    /// Mở rộng `account_for`: nếu `folder_id` nằm trong cây một
    /// Disk_Assignment active, tài khoản LUÔN là `Assignment(id)` đó (ưu
    /// tiên hơn cả Drive — một Assigned_Folder không bao giờ đồng thời là
    /// gốc Shared_Drive, ràng buộc kiểm ở `create`). Giữ nguyên nhánh
    /// User/Drive cho mọi folder khác (Requirement 19.29 "file ngoài mọi
    /// Disk_Assignment chỉ áp dụng User_Quota như trước").
    pub async fn account_for(user_id: i64, folder_id: i64) -> laravel::Result<QuotaAccount>;

    /// Req 19.25/19.27: kiểm Effective_Quota trước khi ghi vào một
    /// Disk_Assignment — khác `check_upload_in` ở chỗ phải xét ĐỒNG THỜI
    /// User_Quota của người ghi (không phải chủ assignment) và
    /// Assignment_Quota, trả giới hạn nào chặt hơn đang bị vượt.
    pub async fn check_upload_in_assignment(
        writer_user_id: i64,
        assignment: &DiskAssignment,
        incoming_bytes: i64,
    ) -> laravel::Result<Option<AssignmentQuotaExceeded>>; // -> HTTP 413, limit_source "user" | "assignment"

    /// `adjust_account(Assignment(id), delta)`: trong CÙNG MỘT transaction
    /// với `adjust_account(User(writer_user_id), delta)` — cả hai số đều
    /// cập nhật hoặc đều không, không có trạng thái nửa-cập-nhật (19.25).
    /// Gọi thay cho `adjust_in` tại mọi điểm ghi/xoá nội dung khi
    /// `account_for` trả `Assignment`.
}
```

`limit_source` theo Requirement 19.28: nếu cả hai giới hạn bị vượt, trả `"assignment"`; nếu chỉ `User_Quota` bị vượt, trả `"user"`; nếu chỉ `Assignment_Quota` bị vượt, trả `"assignment"`. Tức `limit_source = "user"` chỉ khi User_Quota là giới hạn chặt hơn VÀ bị vượt.

Thứ tự kiểm tra tại điểm ghi (áp dụng `files.rs`, upload chunked, WebDAV `PUT` tương lai): (1) Storage_Disk khả dụng (Requirement 4.6) → (2) `free` đủ nếu disk `local` (Requirement 4.7, 19.33 — kiểm tra này luôn chạy trước và độc lập với quota) → (3) Effective_Quota (19.27-19.28). Thứ tự này đảm bảo 19.33 ("disk thiếu `free` vẫn bị từ chối dù Effective_Quota còn đủ") tự động đúng vì bước 2 chạy trước và không phụ thuộc bước 3.

`used_bytes` quá hạn mức (Requirement 19.30, 19.31): không có cờ trạng thái riêng. Tại mỗi lần ghi, `check_upload_in_assignment` tính lại `incoming_bytes` so với phần còn lại (có thể âm) — phần còn lại âm thì mọi `incoming_bytes >= 0` đều bị từ chối, nhưng thao tác đọc/tải xuống/xoá/di chuyển ra ngoài cây/thay thế bằng nội dung không lớn hơn không gọi `check_upload_in_assignment` (chúng không có nhánh "incoming lớn hơn 0 cần kiểm trước" — thay thế bằng nội dung nhỏ hơn hoặc bằng kích thước cũ có `delta <= 0`, không kiểm quota) nên luôn được phép, khớp 19.31.

### Route và handler

```rust
// src/routes/api.rs, nhóm Authenticate::via::<JwtAuth>()
route.prefix("/admin").middleware(require_admin_or_manager_group /* xem dưới */).group(|route| {
    route.post("/disks/assignments/list", disk_assignments::index);
    route.post("/disks/assignments/show", disk_assignments::show);
    route.post("/disks/assignments/create", disk_assignments::store);     // chỉ Admin trong handler
    route.post("/disks/assignments/update", disk_assignments::update);
    route.post("/disks/assignments/reassign", disk_assignments::reassign);
    route.post("/disks/assignments/revoke", disk_assignments::revoke);
    route.post("/disks/assignments/quota", disk_assignments::set_quota);
    route.post("/disks/assignments/permissions/list", disk_assignments::permissions_list);
    route.post("/disks/assignments/permissions/set", disk_assignments::permissions_set);
    route.post("/disks/assignments/permissions/remove", disk_assignments::permissions_remove);
});
// NGOÀI prefix("/admin") — mọi user đã đăng nhập, không cần require_admin:
route.post("/disk-assignments/mine", disk_assignments::mine);
```

Không có middleware `require_admin_or_manager_group` thật — route trong `prefix("/admin")` tiếp tục dùng `require_admin` hiện có (chặn Member hoàn toàn, Requirement 18.6, 19.17 "Member gửi bất kỳ route ghi nào của Disk_Assignment -> 403"); mỗi handler bên trong tự tinh chỉnh bằng `RolePolicy::scoped_write_access` để cho Manager đi qua đúng phạm vi:

```rust
// src/http/handlers/disk_assignments.rs — mẫu dùng chung mọi route ghi
pub async fn reassign(Authenticated(actor): Authenticated<User>, request: Request) -> respond::ApiResult {
    // require_admin đã chặn Member ở middleware tầng route.
    let role = RolePolicy::role_of(actor.id).await?;
    let assignment = /* load theo id trong body, 404 nếu không có */;
    if role == GlobalRole::Manager {
        let scope = RolePolicy::managed_assignment_ids(actor.id).await?;
        if RolePolicy::scoped_write_access(role, &scope, assignment.id) == Access::Denied {
            return Ok(respond::forbidden(messages::permission_denied()));
        }
    }
    match DiskAssignmentService::reassign(assignment.id, new_user_id, &role_str, &actor).await {
        Ok(()) => { /* ghi activity log + respond::ok */ }
        Err(err) => Ok(assignment_error_response(err)),
    }
}
```

Nhưng `require_admin` hiện có chặn thẳng mọi non-admin, kể cả Manager — mâu thuẫn với Requirement 19.2/19.16 cho Manager viết trong Manager_Scope. Vì vậy các route ghi của `disks/assignments/*` (trừ `create`, luôn chỉ-Admin theo Permission_Matrix) đặt **ngoài** `prefix("/admin").middleware(require_admin)`, dùng `require_manager_or_admin` mới thay cho `require_admin` ở mức route, còn việc phân biệt "Manager chỉ trong scope" do handler tự kiểm bằng `scoped_write_access` ở trên:

```rust
// routes/api.rs — route ghi Disk_Assignment nằm NGOÀI prefix admin, dùng
// require_manager_or_admin; handler tự lọc Admin-only (create) và
// Manager-in-scope (update/reassign/revoke/quota/permissions/*).
route.prefix("/admin/disks/assignments").middleware(require_manager_or_admin).group(|route| {
    route.post("/list", disk_assignments::index);
    route.post("/show", disk_assignments::show);
    route.post("/create", disk_assignments::store);          // handler: role != Admin -> 403
    route.post("/update", disk_assignments::update);
    route.post("/reassign", disk_assignments::reassign);
    route.post("/revoke", disk_assignments::revoke);
    route.post("/quota", disk_assignments::set_quota);
    route.post("/permissions/list", disk_assignments::permissions_list);
    route.post("/permissions/set", disk_assignments::permissions_set);
    route.post("/permissions/remove", disk_assignments::permissions_remove);
});
route.post("/disk-assignments/mine", disk_assignments::mine); // mọi user
```

### Hạn mức Manager (Requirement 19.24, `DISK_ASSIGNMENT_MANAGER_MAX_QUOTA_GB`)

```rust
// src/config/uploads.rs hoặc file config mới cùng mẫu — đọc 1 lần lúc khởi động
pub fn disk_assignment_manager_max_quota_bytes(env: &Env) -> Option<i64> {
    env.get::<i64>("DISK_ASSIGNMENT_MANAGER_MAX_QUOTA_GB")
        .map(|gb| gb.saturating_mul(1_073_741_824))
}
```

Handler `set_quota`: nếu `role == Manager` và (`quota_bytes` là `None` hoặc vượt giá trị trên) → 403 (Requirement 19.24); Admin không bị giới hạn này.

## Cơ chế tạm thời cho cảnh báo Admin/Manager (Requirement 2.8, 3.7, 19.32)

Requirement 11 (`Notification_Center` đầy đủ: bảng `notifications`, đẩy realtime, email) thuộc nhóm triển khai sau (Requirement 16.7 đặt nhóm 8-13 cuối cùng). Ba cảnh báo của nhóm 1-7/19 — đĩa gần đầy (2.8), Disk_Health chuyển cạnh (3.7), và Disk_Assignment gần đầy (19.32) — không thể chờ đến lúc đó, nên thiết kế này chọn **cơ chế tạm**, thay thế hoàn toàn khi Requirement 11 triển khai:

- **Lựa chọn: ghi vào `activity_log` (đã có) kèm một bảng tối giản mới `admin_alerts`**, không dựng `notifications` đầy đủ trước hạn.
- `activity_log`: mỗi lần cảnh báo được phép gửi (xem rate-limit dưới) ghi một dòng `causer_id = NULL`, `subject_type` là `"StorageDisk"` hoặc `"DiskAssignment"`, `description` là một trong `disk_low_space`, `disk_health_degraded`, `disk_health_offline`, `assignment_quota_near_limit`, `properties` chứa số liệu (`free`, `total`, `used_bytes`, `quota_bytes`). Đây là **nguồn sự thật** cho việc truy vết đã cảnh báo lúc nào — tái dùng nguyên bảng, không migration mới.
- `admin_alerts` (migration mới, tối giản) là **hàng đợi hiển thị** cho Admin/Manager thấy cảnh báo chưa đọc, vì activity log vốn là nhật ký chỉ-thêm không có khái niệm "đã đọc":

```rust
// database/migrations/2026_12_10_000700_create_admin_alerts_table.rs
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("admin_alerts", |table| {
            table.id();
            table.foreign_id("user_id").constrained_to("users").cascade_on_delete(); // Admin hoặc Manager nhận
            table.string("kind"); // disk_low_space | disk_health | assignment_quota
            table.string("subject_type"); // "StorageDisk" | "DiskAssignment"
            table.big_integer("subject_id");
            table.json("data");
            table.timestamp("read_at").nullable();
            table.timestamps();
            table.index(["user_id", "read_at"]);
        })
        .await
}
```

- `services::admin_alerts::AdminAlertService::notify(kind, subject_type, subject_id, data, recipients)` chèn một dòng `admin_alerts` cho mỗi người nhận (mọi Admin cộng — tuỳ ngữ cảnh — mọi Manager trong Manager_Scope liên quan) VÀ một dòng `activity_log` dùng chung cho mục đích truy vết; cùng một transaction.
- **Rate limit mỗi 24 giờ cho mỗi đối tượng** (Requirement 2.8, 19.32) được tính bằng truy vấn `activity_log` (không phải `admin_alerts`, vì `admin_alerts` có N dòng cho N người nhận còn `activity_log` ghi đúng 1 dòng cho sự kiện): `SELECT COUNT(*) FROM activity_log WHERE subject_type = ... AND subject_id = ... AND description = ... AND created_at > now() - 24h`; lớn hơn 0 thì bỏ qua lần gọi `notify` này.
- Chuyển cạnh trạng thái Disk_Health (Requirement 3.7, không rate-limit theo 24h mà theo cạnh `online -> {offline,degraded}`) không cần đếm — `DiskHealthService::check_one` tự biết trạng thái trước/sau trong cùng lần gọi (xem `classify`), chỉ gọi `notify` khi đúng cạnh đó.
- Route đọc cho Admin/Manager xem cảnh báo của mình dùng lại mẫu `/api/v1/notifications/list`/`read` của Requirement 11 (`/api/v1/admin/alerts/list`, `/api/v1/admin/alerts/read`) để khi Requirement 11 triển khai, `admin_alerts` được thay bằng `notifications` mà không đổi hợp đồng route — tasks.md ghi rõ đây là nợ kỹ thuật có chủ đích, không phải thiết kế cuối cùng.

## Error Handling (Requirement 17, 18, 19)

| Tình huống | Mã HTTP | Nguồn envelope |
|---|---|---|
| Không phải Admin gọi `set-role` (17.5) | 403 | `respond::forbidden` |
| `set-role` làm số Admin còn lại bằng 0 (17.6) | 400 | `respond::bad_request` |
| `role` ngoài `member`/`manager`/`admin` (17.7) | 400 | `respond::bad_request` |
| Vai trò không đủ quyền theo Permission_Matrix (18.2) | 403 | `respond::forbidden`, message cố định `messages::permission_denied()` |
| Member gọi route dưới `/admin/disks`, `/admin/backups`, `/admin/dedup` (18.6) | 403 | `require_admin` / `require_manager_or_admin` middleware |
| Manager gọi `enable`/`disable`/`create`(disk)/backups create/restore (18.8, 18.16) | 403 | handler tự kiểm, `respond::forbidden` |
| Tạo Disk_Assignment khi disk disabled/read-only/offline (19.6) | 503 | `respond::fail(503, ...)` |
| `user_id` không tồn tại hoặc bị khoá (19.7) | 422 | `respond::fail(422, ...)` kèm `data.errors` |
| `subpath` không hợp lệ (19.8) | 400 | `respond::bad_request` |
| Folder/subpath xung đột tổ tiên-con cháu với assignment active khác (19.5, 19.9) | 409 | `respond::fail(409, ...)` kèm `id` xung đột |
| Đổi `disk_id`/`subpath` khi assignment có file (19.12) | 400 | `respond::bad_request` kèm hướng dẫn dùng Disk_Migration_Job |
| Tạo Folder_Role mới trên assignment `revoked` (19.38) | 409 | `respond::fail(409, ...)` |
| `quota_bytes` âm, không nguyên hoặc > 2^53 (19.23) | 422 | `respond::fail(422, ...)` |
| Manager đặt `quota_bytes` vượt trần hoặc null (19.24) | 403 | `respond::forbidden` |
| Ghi vượt Effective_Quota (19.28) | 413 | `respond::fail(413, ...)` kèm `used`, `quota`, `limit_source` |
| Manager ghi ngoài Manager_Scope (18.5, 19.20) | 403 | `respond::forbidden` |

## Các nhóm sau (tổng quan kiến trúc, chưa thiết kế chi tiết)

Các Requirement 8–15 dựng trên Disk_Registry:

- **WebDAV/S3 Gateway (8):** route mới `/dav`, `/s3` tái dùng `Permission_Service` (`src::services::permissions`) và `placement::choose_disk`/`storage::store_upload_on_disk` cho ghi, giống luồng upload hiện có.
- **Sync/backup/dedup (9, 10):** `files.content_hash` (cột mới, cùng kiểu thêm cột như `disk_id`) tái dùng cho cả dedup (10) và xác minh di chuyển (5.3); Backup_Archive dùng `DiskRegistry::framework_disk` để ghi lên `BACKUP_TARGET_DISK_ID`.
- **Notification/Tag/Album/Lock (11, 12):** bảng mới độc lập, không phụ thuộc Disk_Registry; theo mẫu `activity_log` (append-only) cho `notifications`.
- **Hardening Share_Link/PWA/i18n (13):** phần lớn ở `Browser_Shell`; phần server (rate limit mật khẩu, `max_downloads`) tái dùng mẫu rate-limit sẽ dựng ở Requirement 14.
- **2FA/SSO/rate limiting (14), Metrics/health (15):** `Health_Endpoint` (15.1–15.3) đọc trực tiếp `DiskHealthService` cho trạng thái Default_Disk — lý do Requirement 16.7 đặt nhóm 14–15 ngay sau nhóm đĩa.

## Correctness Properties

*A property is a characteristic or behavior that should hold true across all valid executions of a system—essentially, a formal statement about what the system should do. Properties serve as the bridge between human-readable specifications and machine-verifiable correctness guarantees.*

### Property 1: Danh sách Storage_Disk đầy đủ và đúng hình dạng

For any số lượng và cấu hình Storage_Disk hợp lệ đã đăng ký, `GET /api/v1/admin/disks` (gọi `list_with_usage`) phải trả về đúng tập id đó, mỗi phần tử chứa `id`, `name`, `driver`, `is_default`, `is_enabled`, `read_only`, Disk_Health và Disk_Usage, và không có `secret_key` thô trong bất kỳ phần tử nào.

**Validates: Requirements 1.3, 1.9**

### Property 2: Tạo disk local hợp lệ luôn thành công, mount_path không hợp lệ luôn bị từ chối

For any đường dẫn `mount_path` là một thư mục tồn tại, ghi được, và nằm dưới `DISKS_MAX_LOCAL_MOUNT_ROOT` khi biến đó được đặt, `validate_mount_path` phải chấp nhận và `create` phải tạo đúng một Storage_Disk mới. For any đường dẫn không tồn tại, không phải thư mục, không ghi được, chứa `..`, hoặc (qua symlink) thoát ra ngoài `DISKS_MAX_LOCAL_MOUNT_ROOT`, `validate_mount_path` phải từ chối và không có dòng `storage_disks` nào được tạo.

**Validates: Requirements 1.4, 1.6, 7.7, 7.8**

### Property 3: Mọi route admin đĩa từ chối người dùng không phải Admin

For any route trong nhóm `/api/v1/admin/disks/*` hoặc `/api/v1/admin/placement-rules/*` và for any người dùng không có vai trò `admin`, gọi route đó phải trả HTTP 403 và không làm thay đổi bất kỳ bảng `storage_disks`, `disk_migrations`, hoặc `placement_rules` nào.

**Validates: Requirements 1.8**

### Property 4: `secret_key` không bao giờ lộ nguyên văn

For any giá trị `secret_key` dùng khi tạo hoặc cập nhật một Storage_Disk loại `s3`, giá trị lưu trong cột `config` phải khác chuỗi gốc (dạng mã hoá), và chuỗi gốc không xuất hiện trong bất kỳ phản hồi API hay dòng log nào được tạo trong quá trình đó.

**Validates: Requirements 1.9**

### Property 5: Cập nhật trường cho phép luôn ghi activity log; đổi driver/mount_path khi có file luôn bị khoá

For any Storage_Disk và for any thay đổi hợp lệ tới `name`, `is_enabled`, hoặc `read_only`, `update` phải áp dụng đúng thay đổi và tạo đúng một dòng activity log mới. For any Storage_Disk đang có ít nhất một file, for any yêu cầu đổi `driver` hoặc `mount_path` của disk đó, `update` phải từ chối với lỗi `DriverOrMountPathLocked` và không thay đổi dòng `storage_disks`.

**Validates: Requirements 1.10, 1.11**

### Property 6: Disk_Usage của disk `s3` luôn bằng tổng `files.size` của disk đó; `local` không có `total`/`free` sai dấu

For any tập file ngẫu nhiên được gán vào một Storage_Disk loại `s3`, `used` trả về từ usage phải bằng tổng `files.size` của đúng các file thuộc disk đó (không tính file thuộc disk khác), và `total`/`free` phải là `null`. For any Storage_Disk loại `local`, `total` và `free` trả về không bao giờ âm và `free <= total`.

**Validates: Requirements 2.1, 2.3**

### Property 7: Phân loại mức cảnh báo dung lượng theo ngưỡng phần trăm

For any cặp số `(total, free)` với `total > 0` và `0 <= free <= total`, hàm phân loại cảnh báo phải trả `red` khi và chỉ khi `free < 0.05 * total`, `yellow` khi và chỉ khi `0.05 * total <= free < 0.10 * total`, và không cảnh báo khi `free >= 0.10 * total`.

**Validates: Requirements 2.6, 2.7**

### Property 8: Thông báo đĩa sắp đầy không vượt quá một lần mỗi 24 giờ cho mỗi disk

For any chuỗi thời điểm kiểm tra của một Storage_Disk loại `local` mà `free` dưới 5% `total`, số thông báo gửi tới Admin trong bất kỳ cửa sổ 24 giờ nào cho disk đó không được vượt quá 1.

**Validates: Requirements 2.8**

### Property 9: Phân loại Disk_Health theo kết quả và thời gian probe

For any kết quả probe (thành công hoặc thất bại) và for any thời gian đo được, `classify` phải trả `Offline` khi probe thất bại, `Degraded` khi probe thành công nhưng thời gian đo lớn hơn 2000 ms, và `Online` khi probe thành công trong vòng 2000 ms — đúng một trong ba giá trị cho mọi tổ hợp đầu vào.

**Validates: Requirements 3.4, 3.5, 3.6**

### Property 10: Thông báo chỉ gửi đúng lúc chuyển cạnh trạng thái sức khoẻ

For any chuỗi trạng thái Disk_Health liên tiếp của một Storage_Disk, thông báo tới Admin được gửi khi và chỉ khi trạng thái ngay trước là `online` và trạng thái mới là `offline` hoặc `degraded`; không gửi khi trạng thái không đổi hoặc khi chuyển giữa `offline` và `degraded`.

**Validates: Requirements 3.7**

### Property 11: Disk offline chặn đúng file của nó, không ảnh hưởng disk khác

For any tập nhiều Storage_Disk với trạng thái sức khoẻ khác nhau và for any tập file được gán vào các disk đó, một yêu cầu đọc hoặc tải file phải trả HTTP 503 khi và chỉ khi disk chứa file đó có Disk_Health là `offline`; yêu cầu tới file thuộc disk không `offline` không bị ảnh hưởng bởi trạng thái của disk khác.

**Validates: Requirements 3.8**

### Property 12: Đặt default luôn đúng một disk có `is_default = true`

For any tập Storage_Disk đã đăng ký và for any disk được chỉ định làm default mới, sau khi `set_default` hoàn tất, đúng một dòng `storage_disks` có `is_default = true` và đó là disk vừa chỉ định.

**Validates: Requirements 4.2**

### Property 13: Chọn disk đặt file theo đúng thứ tự ưu tiên của Placement_Rule và Disk_Assignment

For any tập Placement_Rule (theo folder gốc hoặc theo Shared_Drive), for any tập Disk_Assignment `active`, và for any folder đích của file mới, `choose_disk` phải trả về: disk của Disk_Assignment `active` chứa folder đó nếu có (ưu tiên cao nhất); nếu không, disk của rule khớp theo folder gốc nếu có; nếu không, disk của rule khớp theo Shared_Drive chứa folder đó nếu có; nếu không có rule nào khớp, disk có `is_default = true`.

**Validates: Requirements 4.3, 4.4, 4.5, 4.14**

### Property 14: Upload bị từ chối đúng lúc disk không khả dụng hoặc không đủ chỗ

For any Storage_Disk và for any kích thước file upload, yêu cầu upload vào disk đó phải bị từ chối với HTTP 503 khi và chỉ khi disk có `is_enabled = false`, `read_only = true`, hoặc Disk_Health là `offline`; với disk khả dụng loại `local`, yêu cầu phải bị từ chối với HTTP 507 kèm số byte `free` trong thông báo khi và chỉ khi kích thước file lớn hơn `free` của disk đó.

**Validates: Requirements 4.6, 4.7**

### Property 15: Đọc/xoá/tạo phiên bản luôn tác động đúng disk của file (kể cả khi `disk_id` là null)

For any file có `disk_id` xác định hoặc `disk_id = NULL`, các thao tác đọc, xoá, và tạo phiên bản trên file đó phải luôn được thực hiện trên đúng Storage_Disk tương ứng với `disk_id` (hoặc Default_Disk khi `disk_id` là null), và nội dung đọc lại sau khi ghi phải khớp với nội dung đã ghi (round-trip).

**Validates: Requirements 4.8, 4.9**

### Property 16: Di chuyển dữ liệu chỉ đổi `disk_id` sau khi xác minh hash khớp; hash lệch giữ nguyên nguồn

For any tập file được xử lý bởi một Disk_Migration_Job, với mỗi file: nếu Content_Hash của bản sao tại đích khớp bản tại nguồn, file đó phải có `disk_id` bằng đích sau khi job xử lý xong file đó, nội dung tại đích phải khớp nội dung gốc, và nội dung tại nguồn phải không còn tồn tại. Nếu Content_Hash không khớp, `disk_id` của file phải không đổi, nội dung tại nguồn phải còn nguyên, bản sao lỗi tại đích phải bị xoá, và `failed_files` phải tăng đúng 1.

**Validates: Requirements 5.3, 5.4**

### Property 17: Chạy lại Disk_Migration_Job sau khi dừng không xử lý lại file đã chuyển

For any Disk_Migration_Job bị dừng giữa chừng và chạy lại, mọi file đã có `disk_id` bằng `target_disk_id` trước khi chạy lại phải không làm tăng `moved_files` hay `failed_files` thêm lần nữa trong lượt chạy lại đó.

**Validates: Requirements 5.6**

### Property 18: Tạo migration bị từ chối khi đích không đủ chỗ hoặc trùng nguồn, và không tạo quá một job đang hoạt động trên mỗi nguồn

For any yêu cầu tạo Disk_Migration_Job, yêu cầu phải bị từ chối với HTTP 507 khi và chỉ khi disk đích không đủ `free` cho tổng kích thước file cần chuyển, phải bị từ chối với HTTP 400 khi `target_disk_id` bằng `source_disk_id`, và với mọi Storage_Disk nguồn, tại mọi thời điểm không bao giờ có nhiều hơn một dòng `disk_migrations` ở trạng thái `queued` hoặc `running` cho nguồn đó.

**Validates: Requirements 5.9, 5.10, 5.11**

### Property 19: Xoá disk bị chặn đúng lúc còn file hoặc là default; xoá disk rỗng không đụng tới file vật lý

For any Storage_Disk đang có ít nhất một file hoặc phiên bản file, yêu cầu xoá disk đó phải bị từ chối với HTTP 409 kèm số file còn lại. For any Storage_Disk có `is_default = true`, yêu cầu xoá phải bị từ chối với HTTP 409. For any Storage_Disk không còn file nào, yêu cầu xoá phải xoá đúng dòng `storage_disks` đó và không gọi bất kỳ thao tác xoá object vật lý nào.

**Validates: Requirements 6.1, 6.2, 6.3**

### Property 20: Vô hiệu hoá disk bị chặn khi còn file

For any Storage_Disk và for any số lượng file hiện có trên disk đó, yêu cầu đặt `is_enabled = false` phải bị từ chối với HTTP 409 khi disk còn ít nhất một file, và phải thành công khi disk không còn file nào.

**Validates: Requirements 6.5**

### Property 21: Rescan phân loại đúng orphan và không thay đổi dữ liệu

For any tập đường dẫn tồn tại trong bảng `files` của một disk và for any tập object thực tế tồn tại trên disk đó, `rescan` phải trả về đúng tập "orphan DB" (đường dẫn trong `files` không có object tương ứng) và đúng tập "orphan disk" (object tồn tại không có dòng `files` tương ứng), và sau khi `rescan` chạy xong, nội dung bảng `files` và nội dung thực tế trên disk phải không đổi.

**Validates: Requirements 6.7**

### Property 22: Khởi động chỉ nạp các Storage_Disk đang bật thành disk framework

For any tập Storage_Disk với trạng thái `is_enabled` hỗn hợp, sau khi LaraNAS khởi động, tập tên disk framework `disk_<id>` được đăng ký phải đúng bằng tập id của các Storage_Disk có `is_enabled = true`; không có `disk_<id>` nào được đăng ký cho disk đang tắt.

**Validates: Requirements 7.2**

### Property 23: Vai_Trò_Toàn_Cục được đổi đúng và ghi log, trừ khi làm mất Admin cuối cùng hoặc giá trị không hợp lệ

For any người dùng và for any giá trị `role` yêu cầu, khi người gọi là Admin: nếu `role` thuộc `member`, `manager`, `admin` và việc đổi không làm số Admin còn lại bằng 0, `set-role` phải đặt đúng Vai_Trò_Toàn_Cục mới và tạo đúng một dòng activity log mới; nếu việc đổi làm số Admin còn lại bằng 0, `set-role` phải từ chối với HTTP 400 và không đổi vai trò của ai; nếu `role` không thuộc ba giá trị trên, `set-role` phải từ chối với HTTP 400 và không đổi vai trò nào. For any người gọi không phải Admin, `set-role` phải trả HTTP 403 và không đổi vai trò nào.

**Validates: Requirements 17.4, 17.5, 17.6, 17.7**

### Property 24: Đổi vai trò không đụng tới Folder_Role

For any người dùng đang là Manager với một tập Folder_Role bất kỳ đã được cấp, khi Admin đổi người đó về Member, tập Folder_Role của người đó phải không đổi; chỉ role toàn cục `manager` bị gỡ.

**Validates: Requirements 17.8**

### Property 25: Vai trò đọc từ CSDL áp dụng ngay, giữ nguyên các trường phản hồi khác

For any người dùng với Vai_Trò_Toàn_Cục bất kỳ, phản hồi `/api/v1/auth/login` hoặc `/api/v1/auth/refresh` của người đó phải chứa trường `role` đúng bằng kết quả `RolePolicy::role_of`, và mọi trường đã có trước đó của phản hồi (`access_token`, `refresh_token`, `token_type`, `expires_in`) phải không đổi giá trị hay vị trí. For any người dùng vừa bị Admin đổi vai trò, yêu cầu kế tiếp của người đó (không cần đăng nhập lại) phải thấy hành vi của vai trò mới.

**Validates: Requirements 17.11, 17.12**

### Property 26: `require_manager_or_admin` cho qua đúng Manager và Admin

For any người dùng với Vai_Trò_Toàn_Cục bất kỳ, middleware `require_manager_or_admin` phải cho yêu cầu đi qua khi và chỉ khi người dùng là Manager hoặc Admin.

**Validates: Requirements 17.10**

### Property 27: Vai trò `manager` không tự cấp quyền đọc hoặc sửa file

For any Manager và for any file hoặc thư mục mà Manager đó không giữ Folder_Role nào, một yêu cầu đọc hoặc sửa mục đó của Manager phải bị từ chối giống như một Member không có Folder_Role, không phụ thuộc việc người đó có role `manager` hay không.

**Validates: Requirements 17.15**

### Property 28: Hành động ngoài Permission_Matrix luôn bị từ chối đúng mã và thông báo, hành động trong phạm vi luôn được phép

For any hành động nằm trong Permission_Matrix và for any Vai_Trò_Toàn_Cục của người gọi, nếu ô Permission_Matrix tương ứng là "Không" hoặc người gọi là Manager thao tác ngoài Manager_Scope khi ô là "Phạm vi", yêu cầu phải trả HTTP 403 với thông báo `Bạn không có quyền thực hiện hành động này.` và không làm thay đổi dữ liệu liên quan; nếu ô là "Đầy đủ" hoặc là "Phạm vi" và đối tượng thuộc Manager_Scope của người gọi, yêu cầu phải được xử lý bình thường. For any Admin, mọi hành động trong Permission_Matrix phải được phép, không bị chặn bởi kiểm tra quyền thư mục.

**Validates: Requirements 18.2, 18.3, 18.5, 18.6, 18.8, 18.11, 18.16, 18.17, 19.19, 19.20**

### Property 29: `config` và `mount_path` không xuất hiện trong phản hồi cho Manager

For any Storage_Disk hoặc Disk_Assignment và for any phản hồi trả về cho một Manager (`list`, `show`, `usage`, `migrations/show`, `assignments/list`, `assignments/show`), khoá `config` và `mount_path` không xuất hiện trong object JSON trả về; các trường còn lại (`id`, `name`, `driver`, `is_default`, `is_enabled`, `read_only`, Disk_Health, Disk_Usage, hoặc các trường tương ứng của Disk_Assignment) vẫn xuất hiện đầy đủ.

**Validates: Requirements 18.3, 18.4, 19.13**

### Property 30: Hoạt động quản trị của Manager luôn được ghi log kèm vai trò

For any hành động ghi mà một Manager thực hiện thành công trong Manager_Scope (Placement_Rule, mở khoá file của người khác, mọi route ghi của Disk_Assignment), hệ thống phải tạo đúng một dòng activity log chứa người thực hiện và Vai_Trò_Toàn_Cục của họ là `manager`.

**Validates: Requirements 18.12**

### Property 31: Mất Folder_Role `admin` trên Shared_Drive loại khỏi Manager_Scope ngay yêu cầu kế tiếp, không ảnh hưởng dữ liệu đã tạo

For any Manager và for any Shared_Drive mà họ từng giữ Folder_Role `admin` trên thư mục gốc, sau khi Folder_Role đó bị gỡ, Manager_Scope tính lại ở yêu cầu kế tiếp của Manager đó không còn chứa Shared_Drive đó, và mọi Placement_Rule hoặc Disk_Assignment mà Manager đã tạo trước đó trên Shared_Drive đó vẫn còn nguyên không đổi.

**Validates: Requirements 18.15**

### Property 32: Tạo Disk_Assignment hợp lệ luôn thành công đúng hình dạng; mọi điều kiện không hợp lệ luôn bị từ chối đúng mã

For any disk khả dụng (`is_enabled = true`, `read_only = false`, Disk_Health khác `offline`), for any người dùng hợp lệ chưa bị khoá, và for any `subpath` hợp lệ không xung đột với assignment `active` khác trên cùng disk (không trùng, không là tổ tiên hay con cháu theo `folder_id` hoặc `subpath` chuẩn hoá), `create` phải tạo đúng một Disk_Assignment `active` mới, cấp đúng Folder_Role yêu cầu cho Assigned_User, và (với disk `local`) tạo đúng thư mục `subpath` nếu chưa tồn tại mà không tạo object nào trên disk `s3`. For any disk không khả dụng, `create` phải từ chối với HTTP 503. For any `user_id` không tồn tại hoặc bị khoá, `create` phải từ chối với HTTP 422 kèm `data.errors`. For any `subpath` tuyệt đối, chứa `..`, ký tự điều khiển, dài hơn 255 ký tự, hoặc thoát symlink ra ngoài Mount_Path, `create` phải từ chối với HTTP 400. For any cặp assignment `active` trên cùng disk có `folder_id` hoặc `subpath` chuẩn hoá trùng, là tổ tiên hoặc con cháu của nhau, yêu cầu tạo assignment thứ hai phải từ chối với HTTP 409 kèm `id` của assignment xung đột, và không tạo assignment nào trên Folder không liên quan mà vẫn tiếp tục thành công.

**Validates: Requirements 19.4, 19.5, 19.6, 19.7, 19.8, 19.9, 19.10**

### Property 33: Cập nhật Disk_Assignment chỉ cho đổi tên khi còn file; đổi disk/subpath luôn bị khoá khi còn file

For any Disk_Assignment, for any yêu cầu đổi `name`, `update` phải áp dụng thay đổi đó bất kể assignment có file hay không. For any Disk_Assignment đang có ít nhất một file, for any yêu cầu đổi `disk_id` hoặc `subpath` của assignment đó, `update` phải từ chối với HTTP 400 và không thay đổi dòng `disk_assignments`; for any Disk_Assignment không có file nào, yêu cầu đổi `disk_id` hoặc `subpath` phải được chấp nhận.

**Validates: Requirements 19.12**

### Property 34: Member chỉ thấy đúng Disk_Assignment của mình, không có dữ liệu nhạy cảm hoặc của người khác

For any tập Disk_Assignment ngẫu nhiên, trong đó một phần thuộc về hoặc cấp Folder_Role cho một Member cụ thể và phần còn lại không liên quan đến Member đó, kết quả `POST /api/v1/disk-assignments/mine` của Member đó phải đúng bằng tập các Disk_Assignment `active` mà Member đó là Assigned_User hoặc giữ Folder_Role trên Assigned_Folder, và object trả về không chứa `mount_path`, `config`, hay bất kỳ trường nào của Disk_Assignment thuộc về người dùng khác.

**Validates: Requirements 19.14**

### Property 35: `permissions/set` và `permissions/remove` luôn dùng đúng Folder_Role, giữ nguyên file, và luôn ghi log

For any Disk_Assignment, for any người dùng và `role` hợp lệ, khi người gọi là Admin hoặc Manager trong Manager_Scope: `permissions/set` phải cấp hoặc đổi đúng Folder_Role của người dùng đó trên Assigned_Folder qua Permission_Service và tạo một dòng activity log; `permissions/remove` phải gỡ đúng Folder_Role đó, không xoá hay thay đổi bất kỳ file nào trong cây, và tạo một dòng activity log — kể cả khi kết quả làm Assigned_Folder không còn người giữ Folder_Role `admin` nào ngoài quyền vượt trội của Admin toàn cục (yêu cầu vẫn được chấp nhận trong trường hợp này, log có ghi chú thư mục chỉ còn Admin truy cập được).

**Validates: Requirements 19.16, 19.17, 19.18**

### Property 36: Đổi và lưu Assignment_Quota tuân đúng ràng buộc giá trị và trần của Manager

For any giá trị `quota_bytes` là số nguyên không âm và không vượt 2^53, hoặc `null`, khi người gọi là Admin, `set_quota` phải lưu đúng giá trị đó làm Assignment_Quota. For any giá trị `quota_bytes` âm, không phải số nguyên, hoặc lớn hơn 2^53, `set_quota` phải từ chối với HTTP 422 và không đổi Assignment_Quota hiện có. For any Manager trong Manager_Scope và for any `quota_bytes` lớn hơn `DISK_ASSIGNMENT_MANAGER_MAX_QUOTA_GB` (đổi sang byte) hoặc bằng `null`, `set_quota` phải từ chối với HTTP 403; for any giá trị không âm, nguyên, không vượt 2^53 và không vượt trần đó, `set_quota` phải thành công.

**Validates: Requirements 19.22, 19.23, 19.24**

### Property 37: Mọi lần ghi hoặc xoá trong cây Disk_Assignment cập nhật đồng thời và chính xác hai số kế toán trong cùng một giao dịch

For any Disk_Assignment và for any chuỗi thao tác tạo, xoá vĩnh viễn, hoặc thay thế file hay File_Version trong cây của assignment đó, sau mỗi thao tác: `used_bytes` của Disk_Assignment phải thay đổi đúng bằng độ lệch kích thước của thao tác, `used_bytes` của User_Quota của người thực hiện ghi/xoá phải thay đổi đúng cùng độ lệch đó, và không tồn tại trạng thái quan sát được ở giữa hai lần cập nhật (cả hai cùng phản ánh thao tác hoặc cả hai đều chưa). FOR ALL Disk_Assignment ở bất kỳ thời điểm nào, `used_bytes` phải bằng tổng kích thước các file và File_Version hiện có trong cây của Assigned_Folder; sau khi Admin chạy tính lại quota, `used_bytes` tính lại phải bằng giá trị đó.

**Validates: Requirements 19.25, 19.26**

### Property 38: Effective_Quota luôn là giới hạn chặt hơn giữa User_Quota và Assignment_Quota, và luôn được kiểm trước khi ghi nội dung

For any phần còn lại của User_Quota của người ghi, for any Assignment_Quota (có giá trị hoặc `null`) và `used_bytes` hiện tại của assignment, và for any kích thước lần ghi, một lần ghi làm tăng dung lượng trong cây Disk_Assignment phải được chấp nhận khi và chỉ khi kích thước đó không vượt cả phần còn lại của User_Quota và phần còn lại của Assignment_Quota (coi phần còn lại là vô hạn khi Assignment_Quota là `null`); khi bị từ chối, phản hồi phải là HTTP 413 kèm `used`, `quota`, và `limit_source` bằng `"assignment"` nếu Assignment_Quota bị vượt (kể cả khi cả hai bị vượt), ngược lại bằng `"user"`. For any Storage_Disk loại `local` có `free` nhỏ hơn kích thước lần ghi, yêu cầu phải bị từ chối với HTTP 507 ngay cả khi Effective_Quota còn đủ.

**Validates: Requirements 19.27, 19.28, 19.29, 19.33**

### Property 39: Hạ Assignment_Quota dưới `used_bytes` không xoá dữ liệu nhưng chặn mọi lần ghi tăng cho tới khi giảm xuống dưới hạn mức; các thao tác không tăng dung lượng luôn được phép khi vượt hạn mức

For any Disk_Assignment và for any giá trị Assignment_Quota mới nhỏ hơn `used_bytes` hiện tại, `set_quota` phải lưu giá trị mới, không xoá, cắt hay chuyển bất kỳ file nào, và trả về `warning` kèm `used_bytes` và `quota_bytes` trong phản hồi. For any Disk_Assignment có `used_bytes` lớn hơn Assignment_Quota, mọi yêu cầu ghi làm tăng dung lượng phải bị từ chối cho tới khi `used_bytes` không còn lớn hơn Assignment_Quota, còn các yêu cầu đọc, tải xuống, xoá, di chuyển ra ngoài cây, hoặc thay thế bằng nội dung có kích thước không lớn hơn phải luôn được chấp nhận.

**Validates: Requirements 19.30, 19.31**

### Property 40: `reassign` và `revoke` không bao giờ xoá hay thay đổi nội dung, chỉ đổi đúng quyền và trạng thái được nêu

For any Disk_Assignment có một tập file thuộc nhiều chủ khác nhau, `reassign` sang một `new_user_id` phải đổi `user_id` của assignment, gỡ mọi Folder_Role của Assigned_User cũ, cấp Folder_Role cho người mới theo `role` yêu cầu, và giữ nguyên `folder_id`, `subpath`, `disk_id`, Assignment_Quota, `used_bytes`, số lượng file, Content_Hash của từng file, và `files.user_id` của từng file; nếu assignment đang `revoked`, `reassign` phải đặt lại `status` thành `active`. For any Disk_Assignment `active`, `revoke` phải đặt `status` thành `revoked`, gỡ mọi Folder_Role của Assigned_User trên Assigned_Folder, và giữ nguyên Assigned_Folder, mọi file, File_Version, nội dung trên Storage_Disk, và Assignment_Quota; sau đó, mọi yêu cầu `permissions/set` tạo Folder_Role mới trên assignment đó phải bị từ chối với HTTP 409 cho tới khi được gán lại. For any người dùng bị xoá tài khoản có N Disk_Assignment `active`, toàn bộ N assignment đó phải chuyển thành `revoked` và mọi file, thư mục liên quan phải được giữ nguyên.

**Validates: Requirements 19.35, 19.36, 19.37, 19.38, 19.40, 19.41**

### Property 41: Phân loại vai trò toàn cục là hàm thuần của tập tên role

For any tập tên role bất kỳ của một người dùng, `RolePolicy::from_role_names` phải trả `Admin` khi và chỉ khi tập đó chứa `"admin"`, phải trả `Manager` khi và chỉ khi tập đó chứa `"manager"` và không chứa `"admin"`, và phải trả `Member` trong mọi trường hợp còn lại — đúng một trong ba giá trị cho mọi tập đầu vào.

**Validates: Requirements 17.1, 17.3**

### Property 42: Đổi vai trò là idempotent và không bao giờ để lại hơn một trong hai role toàn cục

For any người dùng và for any dãy lệnh `set-role` hợp lệ liên tiếp (mỗi lệnh có `role` thuộc `member`, `manager`, `admin`), sau mỗi lệnh thành công, người dùng đó phải có đúng role toàn cục vừa đặt và không còn role toàn cục nào khác trong hai role `admin`/`manager`; gửi lại cùng `role` hai lần liên tiếp phải cho kết quả giống nhau và không tạo thêm dòng `model_has_roles`.

**Validates: Requirements 17.4, 17.8**

### Property 43: `set-role` chỉ Admin được phép, không đổi vai trò khi bị từ chối

For any người dùng gọi và for any người dùng đích, nếu người gọi không có role `admin`, yêu cầu `set-role` phải trả HTTP 403 và vai trò toàn cục của người đích phải không đổi.

**Validates: Requirements 17.5**

### Property 44: Last-admin guard chặn đúng lúc, không bao giờ sai cả hai chiều

For any tập người dùng có role `admin` và for any người đích trong tập đó, yêu cầu đổi người đích sang `member` hoặc `manager` phải bị từ chối với HTTP 400 khi và chỉ khi người đích là admin cuối cùng (số admin còn lại sau khi loại người đích bằng 0); khi tập admin có nhiều hơn một người, yêu cầu đổi một người đích bất kỳ trong tập phải thành công. For any hai yêu cầu `set-role` đồng thời cùng hạ hai admin khác nhau của một tập có đúng hai admin, tối đa một trong hai yêu cầu được chấp nhận.

**Validates: Requirements 17.6**

### Property 45: `role` ngoài tập hợp lệ luôn bị từ chối, không đổi dữ liệu

For any chuỗi `role` không thuộc `{member, manager, admin}`, yêu cầu `set-role` của một Admin phải trả HTTP 400 và vai trò toàn cục của người đích phải không đổi.

**Validates: Requirements 17.7**

### Property 46: Vai trò đọc được áp dụng ngay ở yêu cầu kế tiếp và không làm sai các trường khác của phản hồi xác thực

For any người dùng, phản hồi `login`/`register`/`refresh` của người đó phải chứa `role` đúng bằng `RolePolicy::role_of(user_id)` tại thời điểm xử lý yêu cầu đó, và các trường `access_token`, `refresh_token`, `token_type`, `expires_in`, `data.user` phải giữ đúng giá trị như trước khi thêm trường `role`. For any người dùng vừa bị đổi vai trò, yêu cầu kế tiếp của người đó (không đăng nhập lại) phải phản ánh vai trò mới mà không cần token mới.

**Validates: Requirements 17.11, 17.12**

### Property 47: `require_manager_or_admin` cho qua đúng Manager và Admin, chặn Member và lỗi

For any người dùng với vai trò toàn cục bất kỳ hoặc không xác thực được, middleware `require_manager_or_admin` phải cho yêu cầu đi qua khi và chỉ khi người dùng xác thực được và vai trò là Manager hoặc Admin; mọi trường hợp lỗi khi đọc vai trò phải bị từ chối, không được cho qua.

**Validates: Requirements 17.10**

### Property 48: Tương đương hai backend cho mọi hàm ánh xạ ở bảng Requirement 21.8

For any thao tác đọc (`has_role`, `has_permission`, `role_names`, `role_id_by_name`, `permission_id_by_name`, `users_with_role`, `roles_with_created_at`, `folder_permissions`) và for any trạng thái dữ liệu phân quyền giống nhau được tạo bằng cùng một chuỗi lệnh ghi, kết quả trả về của backend `legacy` và backend `library` phải giống nhau; dữ liệu ghi bằng một backend phải đọc được đúng bằng backend còn lại.

**Validates: Requirements 21.1, 21.8, 21.25, 21.26**

### Property 49: `ensure_role`/`ensure_permission` là tìm-hoặc-tạo an toàn khi đồng thời

For any tên role hoặc permission chưa tồn tại và for any số lượng lệnh gọi `ensure_role`/`ensure_permission` đồng thời với cùng tên đó, đúng một dòng được tạo trong bảng tương ứng, và mọi lệnh gọi phải trả về cùng một khóa chính của dòng đó mà không có lệnh gọi nào trả lỗi do tranh chấp tạo trùng.

**Validates: Requirements 21.8, 21.21**

### Property 50: `remove_role` và các hàm tra cứu không lỗi khi role/permission không tồn tại hoặc chưa gắn

For any tên role hoặc permission không tồn tại, `has_role`, `has_permission`, `remove_role` không được trả lỗi: `has_role`/`has_permission` phải trả `false`, `remove_role` phải thành công và không đổi dữ liệu, và `users_with_role` phải trả danh sách rỗng. For any role đã tồn tại nhưng chưa gắn cho một người dùng, `remove_role` của người dùng đó phải thành công và không đổi dữ liệu.

**Validates: Requirements 21.8**

### Property 51: Pivot `model_has_roles`/`model_has_permissions` luôn ghi đúng `model_type`, `guard_name` và có `created_at`

For any lệnh gán role hoặc permission trực tiếp cho một người dùng qua backend `library`, dòng pivot tạo ra phải có `model_type = "App\\Models\\User"`, dòng `roles`/`permissions` liên quan phải có `guard_name = "api"`, và với `model_has_roles`, cột `created_at` phải khác null.

**Validates: Requirements 21.6, 21.7**

### Property 52: Mã người dùng ở biên không làm sai lệch hay panic

For any mã người dùng bằng 0 hoặc bằng `i64::MAX`, `assign_role` rồi `has_role` với cùng mã đó phải trả kết quả nhất quán (role vừa gán được tìm thấy) mà không panic. For any mã người dùng lớn hơn `i64::MAX`, mọi lệnh ghi hoặc đọc qua lớp phân quyền phải trả lỗi thay vì panic hoặc ghi sai giá trị.

**Validates: Requirements 21.17, 21.18, 21.19, 21.20**

### Property 53: Xóa người dùng luôn dọn sạch pivot phân quyền của người đó, không ảnh hưởng người khác

For any người dùng có một tập role và permission trực tiếp bất kỳ, sau khi người dùng đó bị xóa bằng đường xóa ORM, không còn dòng `model_has_roles` hoặc `model_has_permissions` nào có `model_id` bằng id người đó và `model_type = "App\\Models\\User"`; pivot của mọi người dùng khác không đổi.

**Validates: Requirements 21.14**

### Property 54: `folder_permissions` cho kết quả giống nhau bất kể cách tính nội bộ

For any người dùng và for any thư mục, nếu người dùng có role `admin` toàn cục, `folder_permissions` phải trả cả bốn quyền `true`; nếu không, kết quả bốn quyền `create/read/update/delete` phải bằng đúng kết quả của bốn lần gọi `has_permission` độc lập với các tên quyền `Folder.{id}.create|read|update|delete` tương ứng, không phụ thuộc việc có tối ưu bằng `get_all_permissions()` hay không (A.2.9).

**Validates: Requirements 21.8**

### Property 55: Chỉ một backend ghi tại một thời điểm; không có lệnh SQL ghi trực tiếp vào bảng phân quyền ngoài lớp wrapper

For any cấu hình `PERMISSIONS_BACKEND` cố định trong một tiến trình ứng dụng, mọi lệnh ghi vào năm bảng phân quyền trong một yêu cầu phải đi qua đúng một backend được chọn; không tồn tại đường mã nào trong `src/` (ngoài `legacy.rs`/`library.rs` và ngoại lệ fixture đã ghi ở A.2.11) gọi `db::table` ghi trực tiếp vào `roles`, `permissions`, `model_has_roles`, `model_has_permissions`, `role_has_permissions`.

**Validates: Requirements 21.11, 21.27**

### Property 56: Migration phân quyền đã sửa tạo đúng năm bảng với khóa BIGINT, không có `team_id` và không có `created_at` trên pivot

For any driver trong {PostgreSQL, SQLite} và `PERMISSION_TEAMS=false`, chạy riêng migration `2024_07_18_205049_create_permission_tables` (thân gọi `spatie_permission::migrate`) trên cơ sở dữ liệu trống tạo đúng năm bảng `permissions`, `roles`, `role_has_permissions`, `model_has_roles`, `model_has_permissions`; không bảng nào có cột `team_id`; `model_has_roles` không có cột `created_at`; và `PermissionConfig.teams` đọc được từ `laravel::config()` bằng `false` tại thời điểm chạy migration.

**Validates: Requirements 21.32**

### Property 57: Cài đặt mới nhận lược đồ phân quyền đầy đủ, tên chỉ mục và khóa chính không bị ràng buộc

For any driver trong {PostgreSQL, SQLite}, chạy toàn bộ migration trên cơ sở dữ liệu trống tạo đủ năm bảng với đúng tập cột (tên và kiểu logic) của lược đồ hiện có, kể cả `model_has_roles.created_at`, và cặp (khóa ngoại, khóa duy nhất `(name, guard_name)`) đầy đủ; tên chỉ mục và khóa chính không được so sánh với bản cũ.

**Validates: Requirements 21.33**

### Property 58: Migration `created_at` sắp sau migration phân quyền và thêm cột timestamp mặc định giờ hiện tại

For any tên tệp trong `database/migrations/`, migration `created_at` sắp sau `2024_07_18_205049_create_permission_tables` theo thứ tự tên và sau mọi migration có sẵn trước nó; for any driver trong {PostgreSQL, SQLite} và cơ sở dữ liệu trống đã chạy migration phân quyền, sau migration này `model_has_roles.created_at` tồn tại, kiểu timestamp, không null và có mặc định giờ hiện tại (chèn một dòng không đặt `created_at` cho giá trị khác null).

**Validates: Requirements 21.34**

### Property 59: Migration `created_at` là idempotent và không đổi gì khi cột đã có

For any driver trong {PostgreSQL, SQLite}, for any trạng thái đầu của `model_has_roles` (có hoặc không có cột `created_at`) và for any tập dòng sẵn có, chạy migration `created_at` hai lần cho cùng kết quả lược đồ với chạy một lần, không lỗi và không tạo cột trùng; khi cột đã có ở trạng thái đầu, lược đồ và mọi dòng (kể cả giá trị `created_at`) giữ nguyên.

**Validates: Requirements 21.35**

### Property 60: Cơ sở dữ liệu hiện có không chạy lại migration phân quyền đã sửa

For any cơ sở dữ liệu đã chạy `2024_07_18_205049` bằng thân cũ và chứa dữ liệu role, permission, pivot bất kỳ, chạy `migrate` với mã mới không tạo lại bảng nào: tên chỉ mục, tên khóa chính và mọi dòng của năm bảng giữ nguyên, bảng `migrations` không có thêm dòng nào cho `2024_07_18_205049`, và migration `created_at` được ghi một dòng nhưng không đổi lược đồ.

**Validates: Requirements 21.36**

### Property 61: Nguồn tạo bảng phân quyền duy nhất là migration của LaraNAS

For any lần khởi tạo `Application` với `service_provider::<User, Role>()` đã đăng ký, chạy toàn bộ migration không phát sinh lỗi "bảng đã tồn tại", năm bảng được tạo đúng một lần, và bảng `migrations` không chứa tên migration nào do thư viện cung cấp.

**Validates: Requirements 21.37**

### Property 62: Cài mới ghi `created_at` khác null khi gán role

For any driver trong {PostgreSQL, SQLite}, cơ sở dữ liệu trống đã chạy toàn bộ migration, for any mã người dùng hợp lệ và tên role hợp lệ, `assign_role` tạo dòng `model_has_roles` có `created_at` khác null, và `roles_with_created_at` trả đúng thứ tự thời điểm gắn.

**Validates: Requirements 21.38**

### Property 63: Permission_Library đọc và ghi đúng trên lược đồ cũ

For any dữ liệu mẫu role, permission, pivot sinh ngẫu nhiên trên cơ sở dữ liệu dựng bằng thân migration cũ rồi nâng cấp bằng mã mới, `has_role`, `check_permission_to`, `assign_role` và `roles_with_created_at` cho cùng kết quả quan sát được như trên cài đặt mới có cùng dữ liệu logic, và lược đồ không đổi sau các lần gọi.

**Validates: Requirements 21.39**

### Property 64: Khóa phân quyền trên PostgreSQL luôn là BIGINT và nhận mọi mã hợp lệ

For any cột khóa của năm bảng phân quyền (`id`, `role_id`, `permission_id`, `model_id`) trên PostgreSQL sau toàn bộ migration, `information_schema.columns.data_type` bằng `bigint`; và for any mã `u64` trong `[0, i64::MAX]`, ghi qua `assign_role` rồi đọc lại qua `has_role` cho cùng mã.

**Validates: Requirements 21.40**

### Property 65: Bộ theo dõi migration chỉ so tên, không so nội dung

For any danh sách migration đã chạy chứa tên `2024_07_18_205049_create_permission_tables`, thay thân migration đó bằng bất kỳ thân nào khác (kể cả thân luôn trả lỗi) rồi chạy `migrate` không chạy lại thân đó, không lỗi và không đổi lược đồ; migration chưa chạy vẫn được chạy theo thứ tự tên.

**Validates: Requirements 21.36, 21.41**

## Testing Strategy

**Unit tests (ví dụ cụ thể và điểm nối framework):**
- Cổng Bước 0: `cargo check --all-targets` sạch; lệnh `Select-String` ở A.0 mục 3 không trả dòng nào (Requirement 21.17, 21.18).
- `tests/permissions_library.rs` (PostgreSQL, `laranas_test`): từng hàm ở bảng A.2.6, pivot `model_type`/`guard_name`/`created_at` đúng (Requirement 21.6, 21.7, 21.22).
- `tests/permissions_demo.rs`: ba user demo `laranas:db-seed --demo` có đúng quyền trên đúng folder, không có quyền ngoài phạm vi (Requirement 21.23).
- `tests/permissions_race.rs`: N lệnh `ensure_role`/`ensure_permission` đồng thời cùng tên trên `laranas_test` không tạo trùng, không lỗi (Requirement 21.8, 21.21) — bổ sung ví dụ cụ thể cho Property 49.
- Test tương đương hai backend: cùng chuỗi lệnh ghi qua `legacy::` và đọc lại qua `library::` (và ngược lại) trên cùng dữ liệu (Requirement 21.25, 21.26) — ví dụ cụ thể cho Property 48.
- Test xóa user qua ORM dọn đúng pivot (`Deleted<User>` listener) (Requirement 21.14) — ví dụ cụ thể cho Property 53.
- Test vai trò trong phản hồi `login`/`register`/`refresh`: cập nhật ba danh sách `assert_keys` trong `tests/regression_routes.rs` để gồm khóa `role` (Requirement 17.11).
- Test `set-role`: không phải Admin (403), role không hợp lệ (400), last-admin (400), đổi `manager` → `member` giữ nguyên `Folder.{id}.*` (Requirement 17.4–17.8).
- Schema của `storage_disks`, `disk_migrations`, cột `files.disk_id`, bảng `placement_rules`, `disk_assignments`, `admin_alerts` tồn tại đúng cột (Requirement 1.1, 5.2, 4.1, 19.1).
- Migration seed Default_Disk chạy trên fixture có `files`/`folders` sẵn, xác nhận đúng 1 dòng tạo và dữ liệu cũ không đổi (Requirement 1.2).
- Tạo disk `s3` gọi `probe_s3` qua `storage::fake` hoặc mock HTTP, cả nhánh thành công và lỗi kết nối (Requirement 1.5, 1.7).
- `DiskHealthService::check_one` trên disk `local` thật (thư mục tạm) xác nhận file `.laranas-health` được ghi/đọc (Requirement 3.2); trên `s3` fake xác nhận ghi/đọc/xoá với tiền tố `.laranas-health/` (Requirement 3.3).
- Lệnh schedule đăng ký `DiskHealthCheckJob` mỗi 5 phút trong `src/console/mod.rs` (Requirement 3.1).
- `DiskMigrationJob` dừng giữa chừng khi `cancel` được gọi, trạng thái cuối `cancelled` (Requirement 5.7); `GET` (POST body) migrations trả đúng các trường (Requirement 5.8).
- Thêm disk `local` có dữ liệu sẵn trong `mount_path`: không có dòng `files` mới nào được tạo từ việc đăng ký (Requirement 6.6).
- Khởi động trên DB trống tạo Default_Disk đúng từ `FILESYSTEM_DISK`/`AWS_*` (Requirement 7.1); migration nhóm đĩa chạy không lỗi trên SQLite rỗng và Postgres có dữ liệu (Requirement 7.6).
- Mọi route mới có test tính năng (`#[laravel::test]`) kiểm tra người dùng không phải Admin nhận 403 (Requirement 16.4) — đồng thời được bao phủ bởi Property 3 ở trên.
- Seed tạo role `manager` idempotent: chạy migration/seed hai lần, số role và số user không đổi (Requirement 17.2).
- Không có cột `role`/`is_admin` trên `users` sau migration của Requirement 17 (kiểm schema, Requirement 17.1, 17.3).
- Test tương thích ngược: `require_admin`, `has_role("admin")`, `list_users`/`edit_user`/`delete_user`/`audit_log`/dashboard giữ hành vi cũ (Requirement 17.9); bộ test của spec `laranas-drive-parity` chạy lại không lỗi (Requirement 16.3, 18.14).
- Migration `disk_assignments` trên DB đã có dữ liệu: không tạo Disk_Assignment nào, `files`/`folders`/`users`/`user_quotas` không đổi, chạy không lỗi trên SQLite rỗng và PostgreSQL có dữ liệu (Requirement 19.3).
- Mỗi ô "Không" và mỗi ô "Phạm vi" của Permission_Matrix có một test tính năng cụ thể gọi đúng route với vai trò bị cấm (mong đợi 403) và vai trò được phép (mong đợi 200) (Requirement 18.13) — đây là danh sách ví dụ cụ thể bổ sung cho Property 28, không thay thế nó.
- `DiskMigrationService` dùng disk `local` làm cả nguồn và đích thật, kiểm Content_Hash khớp và `files.disk_id` cập nhật đúng (Requirement 16.5).

**Property-based tests (≥100 lần lặp mỗi property, gắn tag `Feature: laranas-feature-proposals, Property N: ...`):**
- Property 41–47 (vai trò) chạy trên PostgreSQL thật vì cần bảng `model_has_roles` đầy đủ; Property 41 tách riêng là hàm thuần (`from_role_names`) nên có thể chạy không cần DB.
- Property 56–65 (lược đồ phân quyền, A.2.17) nằm trong `tests/permissions_schema.rs` (PostgreSQL), `tests/permissions_schema_sqlite_prop.rs` (SQLite) và `tests/permissions_old_schema.rs` (cả hai). Các tiêu chí 21.32, 21.33, 21.34, 21.37, 21.40 vốn là kiểm tra lược đồ/cấu hình, nên mỗi tiêu chí còn có một test ví dụ đơn (smoke) kiểm cùng khẳng định; phần "for any" của property chỉ biến thiên driver, trạng thái đầu và dữ liệu mẫu. DB tạm riêng cho test chạy chính migration, không dùng khe `laranas_test` dùng chung.
- Property 48–55 (thư viện phân quyền) nằm trong `tests/permissions_library_prop.rs`, chạy trên `laranas_test` (không SQLite), tên role/permission sinh kèm hậu tố UUID để tránh va chạm giữa các ca.
- Property 1–40 ở trên, triển khai bằng `proptest`, theo đúng mẫu đã dùng trong `tests/upload_*_prop.rs`, `tests/trash_purge_window_prop.rs`, và `tests/shared_drive_quota_prop.rs` (đĩa `local` giả qua `storage::fake("local")`, dữ liệu sinh ngẫu nhiên qua `proptest::prelude::*`).
- Các phần thuần (`validate_mount_path`, `classify`, `match_rule`, hàm phân loại cảnh báo phần trăm, `RolePolicy::scoped_write_access`/`disk_read_access`, `DiskAssignmentService::effective_remaining`) được test property mà không cần fixture DB/queue, giữ chi phí chạy thấp.
- Property liên quan I/O disk thật (Property 2, 6, 9, 11, 14, 15, 16, 19, 21, 32) dùng `storage::fake` cho disk `local` và mock/`Fake` tương đương cho `s3`, theo đúng mô hình `tests/thumbnail_deletion_prop.rs`.
- Property về kế toán quota đồng thời (Property 37, 38) theo đúng mẫu `tests/quota_atomic_prop.rs`/`tests/quota_usage_sum_prop.rs` đã có cho User_Quota: sinh ngẫu nhiên chuỗi thao tác ghi/xoá, kiểm bất biến sau mỗi bước bằng truy vấn lại `used_bytes` thực tế thay vì tin vào giá trị cache.
- Property về vai trò và Manager_Scope (Property 23–31, 35) không cần I/O disk, chỉ cần fixture user/role/folder nhẹ qua `factories.rs` hiện có, mở rộng thêm factory `DiskAssignmentFactory` theo mẫu `FolderFactory`/`UserFactory`.
