# Implementation Plan: LaraNAS Nền tảng phân quyền (Requirement 17, 21) và Quản lý ổ đĩa (Requirement 1–7)

## Overview

Kế hoạch này triển khai trong `e:\workspace\projects\laranas` bằng Rust (framework `laravel-rust`, test bằng `proptest` và `#[laravel::test]`) theo đúng thứ tự của Requirement 16.7 và Phần A của `design.md`:

1. **Phần A (làm trước)**: Bước 0 cổng nhất quán `u64` (A.0), Requirement 17 vai trò Member/Manager/Admin chạy trên Permission_Service cũ (A.1), Requirement 21 chuyển `permissions.rs` sang `spatie-laravel-permission` ghim `rev = 3cbab6d72094c718d68c1cb1629ce47de4148915` với công tắc `PERMISSIONS_BACKEND` (A.2).
2. **Nhóm quản lý ổ đĩa (Requirement 1–7)**: giữ nguyên các task cũ (migration và model, Disk_Registry, dung lượng và sức khỏe, chọn đĩa khi ghi, di chuyển và rescan, nạp đĩa lúc khởi động, handler admin, giao diện), chỉ đổi số thứ tự (task cũ N thành N+6) và giữ nguyên thứ tự phụ thuộc giữa chúng.
3. **Gỡ `legacy.rs`**: task riêng, chỉ được thực hiện sau khi người dùng xác nhận rõ ràng.

Ràng buộc xuyên suốt:
- Không sửa migration đã có, với **một ngoại lệ duy nhất** theo Requirement 16.1 và 21.32 đến 21.41: thân của `2024_07_18_205049_create_permission_tables.rs` (giữ nguyên tên tệp, thân gọi `spatie_permission::migrate`, design A.2.17, phương án B). Mọi thay đổi schema khác là migration mới, forward-only; riêng năm bảng phân quyền chỉ có thêm đúng một migration mới `2026_12_06_000200_add_created_at_to_model_has_roles_table.rs`. Không có migration nào ghi dữ liệu vào năm bảng phân quyền (Requirement 21.11).
- Mọi `id` model và khóa ngoại là `u64`; mã minh họa `i64` trong `design.md` cho ID phải đọc là `u64`. `i64` chỉ dành cho số byte, số thứ tự, phân trang, epoch. Không dùng `as` giữa `i64` và `u64` cho ID (dùng `try_from`).
- Tuân thủ `laranas/AGENTS.md`: mọi route mới là `POST`, `id` nằm trong body JSON, đặt trong khối `Authenticate::via::<JwtAuth>()` (route admin trong khối `route.prefix("/admin")` dùng `require_admin`); lỗi trả envelope `{success:false, message}` bằng `respond::*` với thông báo tiếng Việt trong `src/services/messages.rs`; không dùng `Valid<T>` và `#[policy]`; user test tạo bằng `assign_role` hoặc `laranas:db-seed --demo`, không `INSERT` tay vào `model_has_roles`. `cargo clippy --all-targets` phải 0 cảnh báo.
- Giữ nguyên chữ ký công khai của `permissions::*` (kiểu `u64`), `User::has_role`, `assign_role`, `remove_role`, `role_names`, `folder_permissions`, `Folder::members`, `Folder::init_authored_folder` (Requirement 21.1).
- Test phân quyền mới chạy trên PostgreSQL `laranas_test` (mỗi tệp mở đầu bằng khẳng định `DATABASE_URL` bắt đầu bằng `postgres`), không dùng SQLite.
- Giữ nguyên chữ ký `storage::put/get/delete`, `store_upload`, `read_object`, `delete_object` và `src/config/filesystems.rs`. File có `disk_id = NULL` thuộc Default_Disk.
- Route admin ổ đĩa theo quy ước hiện có của LaraNAS: POST, `id` trong body JSON (lệch có chủ đích so với văn bản `GET /api/v1/admin/disks/{id}/usage` của requirements, nêu trong design.md).
- **Không xóa bất kỳ tệp nguồn nào** trong quá trình triển khai. `src/services/permissions.rs` được chuyển (di chuyển bằng công cụ giữ lịch sử, nội dung nguyên văn) thành `src/services/permissions/legacy.rs`; việc xóa `legacy.rs` chỉ nằm ở Task 17 và bị chặn bởi xác nhận tường minh của người dùng. Ngoài ra không xóa gì ngoài những gì logic nghiệp vụ yêu cầu (xóa object nguồn sau khi di chuyển ổ đĩa đã xác minh hash).
- Không commit hoặc push khi người dùng chưa yêu cầu.

## Tasks

- [x] 1. A.0 Cổng nhất quán `u64` (Bước 0)
  - [x] 1.1 Xác nhận cổng `u64` trước khi bắt đầu Requirement 17
    - Chạy `cargo check --all-targets`; kết quả phải sạch lỗi. Design đã kiểm chứng ở HEAD `0e28706` (nhánh `dev`, working tree sạch) là đã sạch; nếu máy cục bộ lỗi `expected i64, found u64` thì nhánh thiếu commit `cf1ab23`, cập nhật nhánh thay vì sửa hàng loạt
    - Chạy lệnh quét `Select-String -Path src\**\*.rs,tests\*.rs -Pattern '(user_id|folder_id|file_id|role_id|disk_id|drive_id|session_id)\w*\s*:\s*(Option<)?i64'`; không được trả dòng nào. Nếu có, đổi sang `u64` và dùng `u64::try_from`/`i64::try_from` tại biên không tránh được (không dùng `as`, không cắt bớt giá trị)
    - Không cần migration (cột vẫn `BIGINT`)
    - _Requirements: 21.17, 21.18, 21.19_

- [x] 2. A.1 Requirement 17: vai trò Member, Manager, Admin (chạy trên Permission_Service cũ)
  - [x] 2.1 Chuẩn bị nền: chuỗi thông báo, activity log chủ thể là user, role `manager`, hàm đếm role
    - `src/services/messages.rs`: thêm `last_admin()` và `invalid_role()` (tiếng Việt)
    - `src/services/activity_log.rs`: thêm `SUBJECT_TYPE_USER = "App\\Models\\User"`, `ACTION_ROLE_CHANGED = "role_changed"` và `record_subject(causer_id: Option<u64>, action, subject_type, subject_id: u64, properties: Option<Value>)`; `try_record` gọi lại hàm này, hành vi cũ không đổi, lỗi ghi log chỉ `tracing::warn!`. Kiểm `activity::audit_log` hiển thị được subject không phải file/folder
    - `seed_common::seed_base`: thêm `permissions::ensure_role("manager")` cạnh `ensure_role("admin")`; chạy seed hai lần không tạo trùng
    - `src/services/permissions.rs` (backend cũ): thêm `count_users_with_role(name) -> u64` và `user_ids_with_role(name) -> HashSet<u64>` (hai truy vấn, tránh N+1 cho `list_users`)
    - _Requirements: 17.2, 17.4, 17.6, 17.7, 17.14_

  - [x] 2.2 Cài đặt `services::role_policy`
    - `src/services/role_policy.rs` (đăng ký trong `src/services/mod.rs`): `GlobalRole {Member, Manager, Admin}` với `parse`/`as_str` và `serde(rename_all = "snake_case")`; `RolePolicy::role_of(user_id: u64)` (một lần `role_names`), `from_role_names(&[String])` thuần (Admin trội hơn Manager), `managed_drive_ids(user_id)`, `managed_assignment_ids(user_id)` (chỉ đi qua `permissions::role_names`, không đọc bảng phân quyền trực tiếp, không cache)
    - Không thêm cột vào `users`, không migration chèn role
    - _Requirements: 17.1, 17.3, 17.12, 17.15_

  - [x] 2.3 Middleware `require_manager_or_admin`
    - `src/http/middleware/require_manager_or_admin.rs` theo mẫu `require_admin.rs`; đăng ký trong `mod.rs` bằng `#[path = ...] mod require_manager_or_admin_module; pub use ...;`
    - Không dùng `?` trong middleware; lỗi đọc vai trò coi là từ chối (`unwrap_or(false)`), trả `respond::forbidden(messages::permission_denied())`. `require_admin` không đổi
    - _Requirements: 17.9, 17.10_

  - [x] 2.4 Route và handler `set-role`
    - `src/http/handlers/user_roles.rs` (đăng ký trong `handlers/mod.rs`) action `update`; route `route.post("/users/set-role", user_roles::update)` trong khối `route.prefix("/admin")` của `src/routes/api.rs`
    - Body `{ "user_id", "role" }` đọc bằng `validate::as_u64`/`validate::as_str`. Luồng: kiểm lại `has_role("admin")` (403), `user_id` thiếu (400), `role` ngoài `member|manager|admin` (400 `invalid_role`), user không tồn tại (400), rồi trong một giao dịch: khóa tuần tự hóa admin (`pg_advisory_xact_lock` khi PostgreSQL; bỏ qua khi SQLite; phương án dự phòng là touch dòng role `admin` để lấy khóa dòng), đọc vai trò cũ, chặn last-admin khi `old == Admin && new != Admin && count_admin - 1 == 0` (400 `last_admin`), áp dụng vai trò
    - Áp dụng bằng `ensure_role` + `assign_role`/`remove_role` từng role, không dùng `sync_roles` (không đụng `Folder.{id}.*`): member gỡ `admin`,`manager`; manager gán `manager` và gỡ `admin`; admin gán `admin` và gỡ `manager`
    - Ghi activity log `role_changed` với `properties {old, new}`; trả `ok_msg(messages::updated("Vai trò"), {user, role})`
    - _Requirements: 17.4, 17.5, 17.6, 17.7, 17.8_

  - [x] 2.5 Trường `role` trong phản hồi `login`/`register`/`refresh`
    - `jwt::respond_with_token_pair` nhận thêm `role: GlobalRole` và thêm khóa cấp cao nhất `"role"` cạnh `token_type`, giữ nguyên `success`, `access_token`, `refresh_token`, `token_type`, `expires_in`, `data.user`; `login`, `register` (luôn `member`), `refresh` gọi `RolePolicy::role_of` một lần mỗi yêu cầu
    - Cập nhật ba danh sách `assert_keys` của login/register/refresh trong `tests/regression_routes.rs` để gồm khóa `role` (thay đổi cộng thêm có chủ đích theo 17.11, không phải hồi quy)
    - _Requirements: 17.11, 17.12_

  - [x] 2.6 Giao diện và danh sách người dùng
    - `list_users` thêm trường `role` cho mỗi user bằng `user_ids_with_role("admin")` và `("manager")` (hai truy vấn, không N+1); thêm khóa mới vào test hồi quy `list-user` nếu có
    - `HandleInertiaRequests` chia sẻ `auth.role`; kiểu TypeScript thêm `role: 'member' | 'manager' | 'admin'`; `TopMenu`/`MobileNav` ẩn mục điều hướng theo Permission_Matrix (máy chủ vẫn là cơ sở bảo mật); `UserManager.tsx` thêm cột Vai trò và `<select>` gọi `POST /api/v1/admin/users/set-role`
    - _Requirements: 17.13, 17.14_

  - [x] 2.7 Viết property test cho phân loại vai trò
    - **Property 41: Phân loại vai trò toàn cục là hàm thuần của tập tên role**
    - **Validates: Requirements 17.1, 17.3**

  - [x] 2.8 Viết property test cho đổi vai trò idempotent
    - **Property 42: Đổi vai trò là idempotent và không bao giờ để lại hơn một trong hai role toàn cục**
    - **Validates: Requirements 17.4, 17.8**

  - [x] 2.9 Viết property test cho quyền gọi `set-role`
    - **Property 43: `set-role` chỉ Admin được phép, không đổi vai trò khi bị từ chối**
    - **Validates: Requirements 17.5**

  - [x] 2.10 Viết property test cho last-admin guard
    - **Property 44: Last-admin guard chặn đúng lúc, không bao giờ sai cả hai chiều**
    - Gồm ca hai yêu cầu đồng thời hạ hai admin của tập đúng hai admin (chạy trên PostgreSQL)
    - **Validates: Requirements 17.6**

  - [x] 2.11 Viết property test cho `role` không hợp lệ
    - **Property 45: `role` ngoài tập hợp lệ luôn bị từ chối, không đổi dữ liệu**
    - **Validates: Requirements 17.7**

  - [x] 2.12 Viết property test cho trường `role` của phản hồi xác thực
    - **Property 46: Vai trò đọc được áp dụng ngay ở yêu cầu kế tiếp và không làm sai các trường khác của phản hồi xác thực**
    - **Validates: Requirements 17.11, 17.12**

  - [x] 2.13 Viết property test cho middleware `require_manager_or_admin`
    - **Property 47: `require_manager_or_admin` cho qua đúng Manager và Admin, chặn Member và lỗi**
    - **Validates: Requirements 17.10**

  - [x] 2.14 Viết unit test cho `set-role`
    - Không phải Admin (403), role không hợp lệ (400), last-admin (400), đổi `manager` sang `member` giữ nguyên `Folder.{id}.*`, gửi lại cùng giá trị không đổi trạng thái
    - _Requirements: 17.4, 17.5, 17.6, 17.7, 17.8_

- [x] 3. A.2 Requirement 21: chuyển `permissions.rs` sang `spatie-laravel-permission`
  - [x] 3.1 Ghim thư viện và cập nhật `Cargo.lock`
    - `Cargo.toml`: đổi `spatie-laravel-permission` thành `{ git = "https://github.com/TanNhatCMS/laravel-permission-rust", rev = "3cbab6d72094c718d68c1cb1629ce47de4148915" }` (thay `branch = ...`); đây là commit của thư viện, còn `69f40cc` trong văn bản Requirement 21.3 là commit của LaraNAS (điểm cần sửa văn bản yêu cầu, xem A.2.15)
    - Chạy `cargo update -p spatie-laravel-permission`; `git diff Cargo.lock` chỉ được đổi mục `spatie-laravel-permission` (nguồn thành `...?rev=3cbab6d...#3cbab6d...`), nếu gói khác đổi thì hoàn tác và xử lý riêng; chạy `cargo check --all-targets --locked`
    - _Requirements: 21.2, 21.3, 21.17_

  - [x] 3.2 Cấu hình `PERMISSIONS_BACKEND` và biến môi trường của thư viện
    - `src/config/permissions.rs` (`PermissionsConfig` với `#[env("PERMISSIONS_BACKEND", default = "legacy")]`) theo mẫu `config/jwt.rs`; `enum Backend {Legacy, Library}`; singleton `permissions_backend` theo mẫu `jwt_auth` trong `http/guards.rs` (giá trị lạ làm resolve lỗi, ứng dụng không khởi động)
    - `.env.example` và `src/testing.rs::configure` (`with_envs`): `PERMISSION_GUARD=api`, `PERMISSION_TEAMS=false`, `PERMISSION_WILDCARD=false`, `PERMISSION_EVENTS=false`, `PERMISSION_CACHE_KEY=laranas.permission.names`, `PERMISSION_CACHE_SECONDS=86400`, `PERMISSIONS_BACKEND=legacy`
    - Không đăng ký thêm danh sách migration nào của thư viện ngoài tệp migration này (lời gọi duy nhất tới thư viện là `spatie_permission::migrate(tx)` trong thân migration `2024_07_18_205049`); thân migration `2024_07_18_205049` là ngoại lệ duy nhất và do Task 3.19 đảm nhiệm. `PERMISSION_TEAMS=false` cũng được bổ sung vào `.env.testing` và kiểm ở Task 3.18
    - _Requirements: 21.4, 21.5, 21.12, 21.26, 21.27_

  - [x] 3.3 Chuyển `permissions.rs` thành module `permissions/` với lớp chọn backend
    - Chuyển (di chuyển, không xóa, nội dung nguyên văn, chỉ thêm `pub(super)`/`pub`) `src/services/permissions.rs` thành `src/services/permissions/legacy.rs`, kể cả hai hàm mới của Task 2.1
    - `src/services/permissions/mod.rs`: giữ `MODEL_TYPE`, `GUARD`, `FolderPermissions` (`from_csv`, `all_true`) và đúng chữ ký công khai cũ kiểu `u64`; mỗi hàm chọn `legacy::` hoặc `library::` theo `Backend` (cố định cho mỗi `Application`, nên mỗi thời điểm chỉ một backend ghi); `library.rs` tạm có khung rỗng để biên dịch
    - `CAUSER_TYPE_USER` vẫn bằng `MODEL_TYPE`; `User::*`, `Folder::*`, `seed_common.rs` và test cũ không phải sửa
    - Chạy `cargo check --all-targets` và toàn bộ test hiện có với `PERMISSIONS_BACKEND=legacy`
    - _Requirements: 21.1, 21.25, 21.26, 21.27_

  - [x] 3.4 Nền của `library.rs`: Subject, Registrar, nhận diện lỗi, `ensure_*` an toàn khi đồng thời
    - `src/services/permissions/library.rs`: `registrar()` (`laravel::resolve::<Registrar<Role>>()`), `subject(user_id)` bằng `Subject::new(MODEL_TYPE, user_id, GUARD)` (không cần session hay `Request`), `is_missing_role`/`is_missing_permission` qua `downcast_ref::<spatie_permission::Error>()`, `find_role_opt`/`find_permission_opt`
    - `ensure_role`/`ensure_permission`: tìm; thiếu thì tạo trong giao dịch lồng nhau (savepoint) bằng `registrar.create_role`/`create_permission`; lỗi tạo thì tìm lại và trả id dòng đã có, không thấy thì trả lỗi gốc (không phân loại mã lỗi trùng khóa)
    - _Requirements: 21.6, 21.8, 21.16, 21.21_

  - [x] 3.5 Cài đặt đủ 13 hàm công khai trên thư viện
    - `has_role` (`user.has_role`), `has_permission` (`check_permission_to`, không dùng `has_permission_to`), `role_names` (`get_role_names`), `role_id_by_name`, `permission_id_by_name` (bắt `*DoesNotExist` thành `None`), `ensure_role`, `ensure_permission`, `give_permission_to_role` (`Role::find` rồi `registrar.role(&role).give_permission_to(perm_id)`), `assign_role` (`ensure_role` rồi `user.assign_role(&role)`), `remove_role` (bắt `RoleDoesNotExist` thành `Ok(())`), `users_with_role` (`registrar.query_role(...)` theo `User::id`, role không tồn tại thành `Ok(vec![])`), `folder_permissions` (admin toàn cục thì `all_true()`, ngược lại bốn lần `check_permission_to("Folder.{id}.create|read|update|delete")`), `roles_with_created_at` (giữ truy vấn thô chỉ đọc trên `model_has_roles` + `roles`)
    - Thêm `count_users_with_role` và `user_ids_with_role` (cùng `query_role`, `.count()` / `select_column(User::id)`) cho Task 2
    - Không có phép ép `as` cho ID; `user_id > i64::MAX` trả `Err`, không ghi, không panic. Lệnh ghi vào năm bảng phân quyền chỉ đi qua thư viện
    - _Requirements: 21.1, 21.6, 21.7, 21.8, 21.9, 21.10, 21.11, 21.17, 21.18, 21.19_

  - [x] 3.6 Đăng ký provider và morph của `User`
    - Provider `spatie_permission::service_provider::<User, spatie_permission::Role>()` đã được đăng ký ở Task 3.18 (cần có trước khi chạy migration); ở đây chỉ kiểm lại đăng ký đó trong `src/app.rs` (đăng ký có điều kiện theo `Backend` chỉ nếu người dùng muốn nghiêm ngặt, xem A.2.15 mục 5)
    - `src/models/user.rs`: `#[model(morph = "App\\Models\\User")]`; test khẳng định `User::META.morph == permissions::MODEL_TYPE == activity_log::CAUSER_TYPE_USER`
    - Kiểm xác nhận dòng do thư viện tạo có `created_at`/`updated_at` không null để `crate::models::Role` (factory, đếm trong `seed_common`/`tests/seed.rs`) giải mã được
    - _Requirements: 21.2, 21.6, 21.14, 21.15, 21.16_

  - [x] 3.7 Test `permissions_library` trên PostgreSQL
    - `tests/permissions_library.rs` (`#[laravel::test]`, mở đầu khẳng định `DATABASE_URL` bắt đầu bằng `postgres`): từng hàm ở bảng ánh xạ, role/permission không tồn tại, gắn/gỡ lặp lại, tên có dấu chấm (`Folder.3.admin`) khi wildcard tắt, quyền trực tiếp (`model_has_permissions`) và qua role, `users_with_role` theo `User::id`, `roles_with_created_at` theo thời điểm gắn, giá trị biên `0` và `i64::MAX` cho `assign_role`/`has_role`
    - Truy vấn xác nhận pivot (`SELECT r.name, r.guard_name, m.model_type, m.created_at ...` ra `api`, `App\Models\User`, `created_at` không null); đọc chéo: ghi bằng `legacy::` rồi đọc bằng `library::` và ngược lại; xóa user qua ORM dọn pivot
    - _Requirements: 21.6, 21.7, 21.10, 21.14, 21.20, 21.21, 21.22, 21.25_

  - [x] 3.8 Test demo seed và cấu hình
    - `tests/permissions_demo.rs`: chạy `laranas:db-seed --demo`, `user1` có đủ bốn quyền trên folder 2 (`Folder.2.admin`), `user2` (`Folder.3.editor`) và `user3` (`Folder.4.viewer`) chỉ có quyền đúng role trên folder của mình, không có quyền trên folder khác
    - `tests/permissions_config.rs` (smoke): `PERMISSION_TEAMS` và `PERMISSION_WILDCARD` đều `false`; giá trị `PERMISSIONS_BACKEND` lạ làm resolve lỗi
    - _Requirements: 21.4, 21.23_

  - [x] 3.9 Test race cho `ensure_role`/`ensure_permission`
    - `tests/permissions_race.rs`: tạo `Application` bằng `crate::configure()` (không `refresh_database`, vì rollback không thấy tranh chấp) trỏ vào `laranas_test`, bắn N tác vụ đồng thời cùng một tên có hậu tố `uuid`, kiểm đúng một dòng và không lệnh nào lỗi, rồi dọn đúng các dòng đó bằng `registrar.delete_role`/`delete_permission` (qua thư viện)
    - _Requirements: 21.8, 21.21_

  - [x] 3.10 Viết property test tương đương hai backend
    - **Property 48: Tương đương hai backend cho mọi hàm ánh xạ ở bảng Requirement 21.8**
    - **Validates: Requirements 21.1, 21.8, 21.25, 21.26**

  - [x] 3.11 Viết property test cho `ensure_*` đồng thời
    - **Property 49: `ensure_role`/`ensure_permission` là tìm-hoặc-tạo an toàn khi đồng thời**
    - **Validates: Requirements 21.8, 21.21**

  - [x] 3.12 Viết property test cho tra cứu và gỡ role không tồn tại
    - **Property 50: `remove_role` và các hàm tra cứu không lỗi khi role/permission không tồn tại hoặc chưa gắn**
    - **Validates: Requirements 21.8**

  - [x] 3.13 Viết property test cho pivot
    - **Property 51: Pivot `model_has_roles`/`model_has_permissions` luôn ghi đúng `model_type`, `guard_name` và có `created_at`**
    - **Validates: Requirements 21.6, 21.7**

  - [x] 3.14 Viết property test cho mã người dùng ở biên
    - **Property 52: Mã người dùng ở biên không làm sai lệch hay panic**
    - **Validates: Requirements 21.17, 21.18, 21.19, 21.20**

  - [x] 3.15 Viết property test cho xóa người dùng
    - **Property 53: Xóa người dùng luôn dọn sạch pivot phân quyền của người đó, không ảnh hưởng người khác**
    - **Validates: Requirements 21.14**

  - [x] 3.16 Viết property test cho `folder_permissions`
    - **Property 54: `folder_permissions` cho kết quả giống nhau bất kể cách tính nội bộ**
    - Nếu sau này tối ưu bằng một lần `get_all_permissions()` (A.2.9, chỉ khi có số liệu chậm hơn đáng kể so với `legacy`), test này là điều kiện bắt buộc đi kèm
    - **Validates: Requirements 21.8**

  - [x] 3.17 Viết test cổng cho đường ghi duy nhất
    - **Property 55: Chỉ một backend ghi tại một thời điểm; không có lệnh SQL ghi trực tiếp vào bảng phân quyền ngoài lớp wrapper**
    - Quét `src/` và `tests/` tìm `db::table("model_has_roles|model_has_permissions|role_has_permissions|roles|permissions")`, loại trừ `permissions/legacy.rs`, `permissions/library.rs` và ngoại lệ fixture `tests/migration_preservation_prop.rs` (cần người dùng xác nhận ghi ngoại lệ vào Requirement 21.11)
    - **Validates: Requirements 21.11, 21.26, 21.27**

  - [x] 3.18 Đặt `PERMISSION_TEAMS=false` và đăng ký cấu hình provider, không dùng migration nhúng (A.2.17.4)
    - Thứ tự thực hiện: sau 3.1 (ghim `rev`), trước 3.19, 3.20, 3.4, 3.5 và 3.6
    - Đặt tường minh `PERMISSION_TEAMS=false` trong `.env.example`, `.env.testing` (nếu có) và `src/testing.rs::configure` (`with_envs`); không dựa vào mặc định của thư viện
    - `src/app.rs`: đăng ký `spatie_permission::service_provider::<User, spatie_permission::Role>()` trong `with_providers` để `PermissionConfig` (từ `.config(...)` của provider) có sẵn cho `spatie_permission::migrate(tx)`; tuyệt đối không đăng ký thêm danh sách migration nào của thư viện ngoài tệp migration `2024_07_18_205049` (lời gọi duy nhất tới thư viện nằm trong thân tệp đó)
    - Xác minh bằng test (Task 3.22) rằng `.config(...)` của provider chạy trước migration cả ở `cargo run -- migrate` lẫn `app::testing::create()` (`refresh_database`); mã framework chưa được đọc về điểm này
    - Tùy chọn: migration phân quyền trả lỗi nếu `PermissionConfig.teams` bật (kiểm sớm, A.2.17.4)
    - _Requirements: 21.4, 21.32, 21.37_

  - [x] 3.19 Sửa thân migration `2024_07_18_205049_create_permission_tables.rs` (ngoại lệ duy nhất của Requirement 16.1)
    - Giữ nguyên tên tệp; chỉ thay thân `migrate` bằng một lời gọi `spatie_permission::migrate(tx).await` (dùng `laravel::db::AnyTransaction`; đây là re-export công khai của `schema::migrate` ở rev `3cbab6d`, vì module `schema` là private), theo mã mẫu ở A.2.17.1; không đổi bất kỳ migration nào khác
    - Chỉ thực hiện sau khi người dùng xác nhận ngoại lệ (Requirement 21.31, A.2.15 mục 7); nếu chưa có xác nhận thì DỪNG và hỏi (reason `general-question`)
    - Cài mới nhận tên chỉ mục và khóa chính do thư viện sinh (21.33); CSDL hiện có không chạy lại (21.36)
    - Phụ thuộc: 3.1 (ghim `rev`) và 3.18 (`PermissionConfig`, `teams = false`)
    - _Requirements: 16.1, 21.32, 21.33, 21.37_

  - [x] 3.20 Thêm migration `database/migrations/2026_12_06_000200_add_created_at_to_model_has_roles_table.rs`
    - Forward-only, không có `down`, idempotent: `if tx.schema().has_column("model_has_roles", "created_at").await? { return Ok(()); }`, nếu chưa có thì `tx.schema().alter("model_has_roles", |table| { table.timestamp("created_at").use_current(); }).await`; mã mẫu ở A.2.17.2
    - Tên sắp sau `2024_07_18_205049` và sau mọi migration hiện có; khi triển khai nếu đã có migration mới hơn thì lấy số thứ tự kế tiếp sau migration mới nhất. Đăng ký trong `migrations()` của `src/app.rs` theo mẫu các migration hiện có (nếu danh sách là tường minh)
    - Không có migration nào khác chạm năm bảng phân quyền
    - Phụ thuộc: 3.19
    - _Requirements: 21.34, 21.35, 21.36_

  - [x] 3.21 Kiểm tra không migration trung gian nào chạm `model_has_roles`
    - Chạy `Select-String -Path database\migrations\*.rs -Pattern 'model_has_roles'`; chỉ được trả về hai tệp `2024_07_18_205049_create_permission_tables.rs` (gián tiếp qua thư viện, có thể không khớp chuỗi) và `2026_12_06_000200_add_created_at_to_model_has_roles_table.rs`; nếu có tệp khác nằm giữa hai tệp này theo thứ tự tên thì xử lý trước khi tiếp tục (A.2.17.5)
    - Chạy thêm `Select-String` trên `src/` tìm tên chỉ mục `model_has_roles_model_id_model_type_index` và khóa chính `model_has_roles_role_model_type_primary`; không được có chỗ tra cứu theo các tên đó (21.33)
    - Phụ thuộc: 3.19, 3.20
    - _Requirements: 21.33, 21.34_

  - [x] 3.22 Test cài mới trên PostgreSQL: `tests/permissions_schema.rs`
    - `#[laravel::test]`, mở đầu khẳng định `DATABASE_URL` bắt đầu bằng `postgres`; sau toàn bộ migration: đủ năm bảng `permissions`, `roles`, `role_has_permissions`, `model_has_roles`, `model_has_permissions`, `model_has_roles.created_at` tồn tại, không bảng nào có cột `team_id`, `PermissionConfig.teams == false`, `assign_role` ghi `created_at` khác null
    - Khẳng định khóa ngoại cascade và khóa duy nhất `(name, guard_name)` còn nguyên
    - Phụ thuộc: 3.5, 3.19, 3.20
    - _Requirements: 21.32, 21.33, 21.34, 21.37, 21.38_

  - [x] 3.23 Test cài mới trên SQLite: `tests/permissions_schema_sqlite_prop.rs`
    - DB tạm mỗi ca bằng `DATABASE_URL=sqlite://...` theo mẫu `tests/migration_preservation_prop.rs` (`Migrator`, `Migrations::__new`); không dùng `laranas_test` dùng chung
    - Cơ sở dữ liệu trống sau toàn bộ migration: đủ năm bảng, `model_has_roles.created_at` tồn tại, không `team_id`; sau đường dựng lại bảng của builder (SQLite không `ADD COLUMN` với mặc định `CURRENT_TIMESTAMP`, A.2.17.2), khóa ngoại cascade và khóa chính của `model_has_roles` được giữ nguyên (đối chiếu `PRAGMA foreign_key_list` và `PRAGMA table_info`)
    - Phụ thuộc: 3.19, 3.20
    - _Requirements: 21.34, 21.35, 21.38_

  - [x] 3.24 Test CSDL có lược đồ cũ vẫn chạy đúng với thư viện: `tests/permissions_old_schema.rs`
    - Chạy trên PostgreSQL và SQLite, dùng DB tạm riêng (không dùng `laranas_test` dùng chung). Dựng lược đồ cũ bằng hàm `legacy_permission_tables(tx)` nằm trong chính tệp test (DDL viết tay cũ, có `created_at` và tên chỉ mục cũ), ghi dữ liệu mẫu role/permission/pivot bằng fixture INSERT (ngoại lệ fixture cùng loại `tests/migration_preservation_prop.rs`, A.2.11), ghi tên mọi migration cũ vào bảng `migrations`, rồi chạy `migrate` bằng mã mới
    - Khẳng định: không bảng nào bị tạo lại (tên chỉ mục và khóa chính trước và sau bằng nhau), dữ liệu mẫu còn nguyên, bảng `migrations` không có thêm dòng cho `2024_07_18_205049` nhưng có một dòng cho migration `created_at` mà lược đồ không đổi; `has_role`, `check_permission_to`, `assign_role`, `roles_with_created_at` hoạt động đúng
    - Phụ thuộc: 3.5, 3.19, 3.20
    - _Requirements: 21.36, 21.39, 21.41_

  - [x] 3.25 Test khóa BIGINT trên PostgreSQL: `tests/permissions_bigint.rs`
    - Khẳng định `information_schema.columns.data_type = 'bigint'` cho `roles.id`, `permissions.id`, `role_has_permissions.role_id`/`permission_id`, `model_has_roles.role_id`/`model_id`, `model_has_permissions.permission_id`/`model_id`; `assign_role` rồi `has_role` với mã `0` và `i64::MAX` cho đúng kết quả
    - Phụ thuộc: 3.5, 3.19, 3.20
    - _Requirements: 21.19, 21.40_

  - [x] 3.26 Viết property test cho migration phân quyền đã sửa
    - **Property 56: Migration phân quyền đã sửa tạo đúng năm bảng với khóa BIGINT, không có `team_id` và không có `created_at` trên pivot**
    - Chạy cả PostgreSQL và SQLite; tệp riêng `tests/permissions_p56_schema_prop.rs`
    - **Validates: Requirements 21.32**

  - [x] 3.27 Viết property test cho lược đồ cài mới
    - **Property 57: Cài đặt mới nhận lược đồ phân quyền đầy đủ, tên chỉ mục và khóa chính không bị ràng buộc**
    - Tệp riêng `tests/permissions_p57_fresh_prop.rs`
    - **Validates: Requirements 21.33**

  - [x] 3.28 Viết property test cho thứ tự và cột của migration `created_at`
    - **Property 58: Migration `created_at` sắp sau migration phân quyền và thêm cột timestamp mặc định giờ hiện tại**
    - Tệp riêng `tests/permissions_p58_order_prop.rs`
    - **Validates: Requirements 21.34**

  - [x] 3.29 Viết property test cho tính idempotent của migration `created_at`
    - **Property 59: Migration `created_at` là idempotent và không đổi gì khi cột đã có**
    - Tệp riêng `tests/permissions_p59_idempotent_prop.rs`
    - **Validates: Requirements 21.35**

  - [x] 3.30 Viết property test cho CSDL hiện có không chạy lại migration đã sửa
    - **Property 60: Cơ sở dữ liệu hiện có không chạy lại migration phân quyền đã sửa**
    - Tệp riêng `tests/permissions_p60_existing_db_prop.rs`
    - **Validates: Requirements 21.36**

  - [x] 3.31 Viết property test cho nguồn tạo bảng duy nhất
    - **Property 61: Nguồn tạo bảng phân quyền duy nhất là migration của LaraNAS**
    - Tệp riêng `tests/permissions_p61_single_source_prop.rs`
    - **Validates: Requirements 21.37**

  - [x] 3.32 Viết property test cho `created_at` khi gán role trên cài mới
    - **Property 62: Cài mới ghi `created_at` khác null khi gán role**
    - Tệp riêng `tests/permissions_p62_created_at_prop.rs`
    - **Validates: Requirements 21.38**

  - [x] 3.33 Viết property test cho thư viện trên lược đồ cũ
    - **Property 63: Permission_Library đọc và ghi đúng trên lược đồ cũ**
    - Tệp riêng `tests/permissions_p63_old_schema_prop.rs`
    - **Validates: Requirements 21.39**

  - [x] 3.34 Viết property test cho khóa BIGINT
    - **Property 64: Khóa phân quyền trên PostgreSQL luôn là BIGINT và nhận mọi mã hợp lệ**
    - Tệp riêng `tests/permissions_p64_bigint_prop.rs`
    - **Validates: Requirements 21.40**

  - [x] 3.35 Viết property test cho bộ theo dõi migration chỉ so tên
    - **Property 65: Bộ theo dõi migration chỉ so tên, không so nội dung**
    - Là chốt chặn của ngoại lệ 16.1; tệp riêng `tests/permissions_p65_name_only_prop.rs`
    - **Validates: Requirements 21.36, 21.41**

- [x] 4. Checkpoint - Backend thư viện sẵn sàng
  - Các test lược đồ bắt buộc (Task 3.22 đến 3.25) phải xanh trên cả PostgreSQL và SQLite trước khi qua checkpoint này
  - Chạy `cargo test --locked` hai lần, với `PERMISSIONS_BACKEND=legacy` và `PERMISSIONS_BACKEND=library`, trên PostgreSQL `laranas_test`; các test cũ (`tests/auth.rs`, `admin.rs`, `audit_authorization_prop.rs`, `comments_prop.rs`, `regression_routes.rs`, ...) phải xanh ở cả hai chế độ. Chạy `cargo clippy --all-targets` (0 cảnh báo) và `bun run types:check`
  - Ensure all tests pass, ask the user if questions arise.

- [x] 5. A.2 Rollout của Requirement 21 (chỉ khi Task 4 đạt)
  - [x] 5.1 Đặt mặc định `PERMISSIONS_BACKEND=library`
    - Đổi giá trị mặc định trong `src/config/permissions.rs`, `.env.example`, `src/testing.rs`; `legacy` vẫn dùng được làm đường rollback chỉ bằng cấu hình (không có dữ liệu nào để chuyển đổi)
    - _Requirements: 21.24, 21.25, 21.26_

  - [x] 5.2 Cập nhật `laranas/docs/laranas-compatibility-report.md`
    - Kết luận "Adopted": giải thích từng điểm chặn cũ đã được gỡ thế nào, ghi commit `3cbab6d72094c718d68c1cb1629ce47de4148915` và kết quả kiểm thử PostgreSQL
    - Ghi lý do dùng ngoại lệ Requirement 16.1 (sửa thân `2024_07_18_205049`) và kết quả kiểm tra `Migrator::pending` chỉ so tên migration, nên CSDL hiện có không chạy lại (A.2.17.3)
    - _Requirements: 16.1, 21.28, 21.41_

  - [x] 5.3 Cập nhật `laranas/AGENTS.md`
    - Ghi `permissions` là wrapper trên `spatie-laravel-permission`, giữ quy tắc guard `api`, `model_type = "App\\Models\\User"`, tạo user test qua đường ứng dụng, công tắc `PERMISSIONS_BACKEND`
    - _Requirements: 21.29_

- [x] 6. Checkpoint - Phần A hoàn tất
  - Ensure all tests pass, ask the user if questions arise. Xác nhận các tiêu chí 21.21 đến 21.23 đã qua (điều kiện để bắt đầu Requirement 19 theo Requirement 16.7).

- [x] 7. Migration và model cho Storage_Disk
  - [x] 7.1 Tạo các migration mới (forward-only) trong `database/migrations/`
    - `2026_12_10_000100_create_storage_disks_table.rs`: bảng `storage_disks` gồm `name`, `driver`, `config` (JSON), `is_default`, `is_enabled`, `read_only`, `health_status`, `health_message`, `health_checked_at`, timestamps
    - `2026_12_10_000200_seed_default_storage_disk.rs`: tạo đúng một dòng Default_Disk từ `FILESYSTEM_DISK` và `AWS_*`, `is_default = true`, không đụng `files`/`folders`
    - `2026_12_10_000300_add_disk_id_to_files_table.rs`: cột `files.disk_id` nullable, `constrained_to("storage_disks")`, `null_on_delete`
    - `2026_12_10_000400_create_disk_migrations_table.rs`: bảng `disk_migrations` theo design
    - `2026_12_10_000500_create_placement_rules_table.rs`: bảng `placement_rules` (`folder_id`, `shared_drive_id`, `disk_id`)
    - Đăng ký các migration trong module migrations hiện có theo mẫu `2026_12_05_000900_create_user_quotas_table.rs`
    - Đảm bảo chạy được trên SQLite rỗng và PostgreSQL có dữ liệu
    - _Requirements: 1.1, 1.2, 4.1, 4.11, 5.2, 7.1, 7.6, 16.1_

  - [x] 7.2 Tạo model `StorageDisk`, `DiskMigration`, `PlacementRule` và cập nhật model `File`
    - `src/models/storage_disk.rs`, `src/models/disk_migration.rs`, `src/models/placement_rule.rs` theo mẫu `share_link.rs`
    - Thêm trường `disk_id: Option<u64>` vào `File` (`src/models/`), đăng ký trong `src/models/mod.rs`
    - _Requirements: 1.1, 4.1, 5.2_

  - [x] 7.3 Viết unit test schema và migration
    - Kiểm tra cột của `storage_disks`, `disk_migrations`, `placement_rules`, `files.disk_id`
    - Migration seed trên fixture có sẵn `files`/`folders`: đúng 1 dòng Default_Disk, dữ liệu cũ không đổi
    - _Requirements: 1.1, 1.2, 4.1, 5.2, 7.6_

- [x] 8. Disk_Registry (đăng ký và CRUD Storage_Disk)
  - [x] 8.1 Cài đặt cấu hình disk, mã hóa secret, validate mount_path và probe S3
    - `src/services/disk_registry.rs`: `DiskConfig` (Local/S3), `DiskError`, `validate_mount_path` (tồn tại, là thư mục, ghi được, không có `..`, không thoát `DISKS_MAX_LOCAL_MOUNT_ROOT` kể cả qua symlink), `probe_s3` (ghi rồi xóa object thử), `framework_disk`
    - Mã hóa `secret_key` bằng khóa dẫn xuất từ `APP_KEY`; che giá trị trong `Debug`, phản hồi API và log
    - _Requirements: 1.5, 1.6, 1.7, 1.9, 7.7, 7.8_

  - [x] 8.2 Cài đặt `DiskRegistry::list_with_usage`, `create`, `update`, `delete`, `set_default`
    - `create` loại `local` kiểm tra mount_path; loại `s3` gọi `probe_s3` trước khi ghi DB; không quét tệp có sẵn trong mount_path
    - `update` chỉ đổi `name`, `is_enabled`, `read_only` và ghi activity log; từ chối đổi `driver`/`mount_path` khi disk có file (`DriverOrMountPathLocked`); từ chối `is_enabled = false` khi disk còn file (409)
    - `delete` từ chối khi còn file hoặc phiên bản file (409 kèm số file) hoặc là default (409); khi xóa được chỉ xóa dòng DB, không xóa tệp vật lý
    - `set_default` đổi cờ trong một giao dịch
    - Phản hồi list không chứa `secret_key`
    - _Requirements: 1.3, 1.4, 1.5, 1.7, 1.9, 1.10, 1.11, 4.2, 6.1, 6.2, 6.3, 6.4, 6.5, 6.6_

  - [x] 8.3 Viết property test cho tạo disk local và validate mount_path
    - **Property 2: Tạo disk local hợp lệ luôn thành công, mount_path không hợp lệ luôn bị từ chối**
    - **Validates: Requirements 1.4, 1.6, 7.7, 7.8**

  - [x] 8.4 Viết property test cho danh sách Storage_Disk và che secret_key
    - **Property 1: Danh sách Storage_Disk đầy đủ và đúng hình dạng**
    - **Property 4: `secret_key` không bao giờ lộ nguyên văn**
    - **Validates: Requirements 1.3, 1.9**

  - [x] 8.5 Viết property test cho cập nhật và khóa driver/mount_path
    - **Property 5: Cập nhật trường cho phép luôn ghi activity log; đổi driver/mount_path khi có file luôn bị khoá**
    - **Validates: Requirements 1.10, 1.11**

  - [x] 8.6 Viết property test cho đặt default
    - **Property 12: Đặt default luôn đúng một disk có `is_default = true`**
    - **Validates: Requirements 4.2**

  - [x] 8.7 Viết property test cho xóa disk
    - **Property 19: Xoá disk bị chặn đúng lúc còn file hoặc là default; xoá disk rỗng không đụng tới file vật lý**
    - **Validates: Requirements 6.1, 6.2, 6.3**

  - [x] 8.8 Viết property test cho vô hiệu hóa disk
    - **Property 20: Vô hiệu hoá disk bị chặn khi còn file**
    - **Validates: Requirements 6.5**

- [x] 9. Dung lượng và giám sát sức khỏe đĩa
  - [x] 9.1 Cài đặt `services::disk_usage`
    - `src/services/disk_usage.rs`: Disk_Usage cho `local` (total/free từ phân vùng chứa Mount_Path) và `s3` (`used` = tổng `files.size`, `total`/`free` null), `files_count`, cache tối đa 60 giây mỗi disk
    - Hàm thuần phân loại cảnh báo: red khi `free < 5%`, yellow khi `5% <= free < 10%`
    - Gửi thông báo cho mọi Admin khi `free < 5%`, tối đa một lần mỗi 24 giờ mỗi disk
    - Đọc SMART qua `smartctl` khi có sẵn và disk khai báo thiết bị khối
    - _Requirements: 2.1, 2.2, 2.3, 2.4, 2.6, 2.7, 2.8, 3.9_

  - [x] 9.2 Cài đặt `DiskHealthService` và `DiskHealthCheckJob`
    - `src/services/disk_health.rs`: `classify(probe_ok, elapsed)` (Offline / Degraded > 2000 ms / Online), `check_one` (local ghi/đọc tệp trong `.laranas-health`, s3 ghi/đọc/xóa object tiền tố `.laranas-health/`), `check_all_enabled`
    - Lưu `health_status`, `health_message`, `health_checked_at`; thông báo Admin chỉ khi chuyển từ `online` sang `offline`/`degraded`
    - `src/jobs/disk_health_check.rs` và đăng ký lịch mỗi 5 phút trong `src/console/mod.rs`
    - _Requirements: 3.1, 3.2, 3.3, 3.4, 3.5, 3.6, 3.7_

  - [x] 9.3 Viết property test cho Disk_Usage
    - **Property 6: Disk_Usage của disk `s3` luôn bằng tổng `files.size` của disk đó; `local` không có `total`/`free` sai dấu**
    - **Validates: Requirements 2.1, 2.3**

  - [x] 9.4 Viết property test cho phân loại cảnh báo dung lượng
    - **Property 7: Phân loại mức cảnh báo dung lượng theo ngưỡng phần trăm**
    - **Validates: Requirements 2.6, 2.7**

  - [x] 9.5 Viết property test cho giới hạn thông báo đĩa sắp đầy
    - **Property 8: Thông báo đĩa sắp đầy không vượt quá một lần mỗi 24 giờ cho mỗi disk**
    - **Validates: Requirements 2.8**

  - [x] 9.6 Viết property test cho phân loại Disk_Health
    - **Property 9: Phân loại Disk_Health theo kết quả và thời gian probe**
    - **Validates: Requirements 3.4, 3.5, 3.6**

  - [x] 9.7 Viết property test cho thông báo chuyển trạng thái sức khỏe
    - **Property 10: Thông báo chỉ gửi đúng lúc chuyển cạnh trạng thái sức khoẻ**
    - **Validates: Requirements 3.7**

- [x] 10. Checkpoint - Ensure all tests pass
  - Ensure all tests pass, ask the user if questions arise.

- [x] 11. Chọn đĩa khi ghi file và đọc/xóa đúng đĩa
  - [x] 11.1 Cài đặt `services::placement`
    - `src/services/placement.rs`: `match_rule` (thuần; ưu tiên rule theo thư mục gốc, rồi theo Shared_Drive) và `choose_disk(folder_id)` (rơi về Default_Disk)
    - _Requirements: 4.3, 4.4, 4.5_

  - [x] 11.2 Mở rộng `services::storage` với biến thể theo disk
    - Thêm `store_upload_on_disk`, `read_object_for_file`, `delete_object_for_file` trong `src/services/storage.rs`; giữ nguyên các hàm cũ
    - Từ chối ghi với 503 khi disk `is_enabled = false`, `read_only = true` hoặc `offline`; 507 kèm số byte `free` khi disk `local` không đủ chỗ
    - `disk_id = NULL` đọc/xóa trên Default_Disk như trước
    - _Requirements: 4.3, 4.6, 4.7, 4.8, 4.9, 7.3, 7.4_

  - [x] 11.3 Nối dây vào các điểm gọi hiện có
    - Luồng ghi mới (`files.rs`, `upload_sessions.rs`, `file_versions.rs`, `share_links.rs` nếu có ghi file): gọi `placement::choose_disk` rồi `store_upload_on_disk`, lưu `disk_id`
    - Luồng đọc/xóa/xem/thumbnail (`files.rs`, `share_links.rs`, `file_versions.rs`, `thumbnails.rs`, route `/view/{base64}`): dùng `read_object_for_file` / `delete_object_for_file`; trả 503 tiếng Việt cho file thuộc disk `offline`
    - Giữ nguyên envelope `{success, message?, data?}` và mã trạng thái của `/api/v1/file/*`, `/api/v1/folder/*`
    - _Requirements: 3.8, 4.3, 4.8, 4.9, 4.10, 7.5_

  - [x] 11.4 Viết property test cho chọn disk theo Placement_Rule
    - **Property 13: Chọn disk đặt file theo đúng thứ tự ưu tiên của Placement_Rule**
    - **Validates: Requirements 4.3, 4.4, 4.5**

  - [x] 11.5 Viết property test cho từ chối upload
    - **Property 14: Upload bị từ chối đúng lúc disk không khả dụng hoặc không đủ chỗ**
    - **Validates: Requirements 4.6, 4.7**

  - [x] 11.6 Viết property test cho đọc/xóa đúng disk
    - **Property 15: Đọc/xoá/tạo phiên bản luôn tác động đúng disk của file (kể cả khi `disk_id` là null)**
    - **Validates: Requirements 4.8, 4.9**

  - [x] 11.7 Viết property test cho chặn disk offline
    - **Property 11: Disk offline chặn đúng file của nó, không ảnh hưởng disk khác**
    - **Validates: Requirements 3.8**

- [x] 12. Di chuyển dữ liệu và rescan
  - [x] 12.1 Cài đặt `DiskMigrationService` và `DiskMigrationJob`
    - `src/services/disk_migration.rs`, `src/jobs/disk_migration.rs`: `create` (từ chối target == source 400, đích thiếu chỗ 507, đã có job queued/running trên nguồn), `run`, `migrate_one` (copy, so Content_Hash SHA-256, rồi mới đổi `files.disk_id` và xóa nguồn; hash lệch thì xóa bản đích, giữ nguồn, `failed_files += 1`, ghi activity log), resume bỏ qua file đã ở đích, `cancel` dừng sau file đang xử lý
    - Cập nhật `total_files`, `moved_files`, `failed_files`, `bytes_moved`, `started_at`, `finished_at`
    - _Requirements: 5.1, 5.2, 5.3, 5.4, 5.5, 5.6, 5.7, 5.8, 5.9, 5.10, 5.11_

  - [x] 12.2 Cài đặt `DiskRegistry::rescan`
    - Trong `src/services/disk_registry.rs`: so khớp `files.path` của disk với nội dung thực tế, trả orphan DB và orphan disk, không thay đổi dữ liệu
    - _Requirements: 6.7_

  - [x] 12.3 Viết property test cho xác minh hash khi di chuyển
    - **Property 16: Di chuyển dữ liệu chỉ đổi `disk_id` sau khi xác minh hash khớp; hash lệch giữ nguyên nguồn**
    - **Validates: Requirements 5.3, 5.4**

  - [x] 12.4 Viết property test cho chạy lại migration job
    - **Property 17: Chạy lại Disk_Migration_Job sau khi dừng không xử lý lại file đã chuyển**
    - **Validates: Requirements 5.6**

  - [x] 12.5 Viết property test cho điều kiện tạo migration job
    - **Property 18: Tạo migration bị từ chối khi đích không đủ chỗ hoặc trùng nguồn, và không tạo quá một job đang hoạt động trên mỗi nguồn**
    - **Validates: Requirements 5.9, 5.10, 5.11**

  - [x] 12.6 Viết property test cho rescan
    - **Property 21: Rescan phân loại đúng orphan và không thay đổi dữ liệu**
    - **Validates: Requirements 6.7**

  - [x] 12.7 Viết unit test cho migration job với hai disk `local`
    - Nguồn và đích đều `local`: Content_Hash khớp và `files.disk_id` được cập nhật; `cancel` cho trạng thái `cancelled`; trạng thái migration trả đủ trường
    - _Requirements: 5.7, 5.8, 16.5_

- [x] 13. Nạp đĩa lúc khởi động
  - [x] 13.1 Nạp Storage_Disk thành disk framework khi khởi động
    - Khi DB chưa có Storage_Disk nào, tạo Default_Disk từ `FILESYSTEM_DISK` và `AWS_*`
    - Mỗi Storage_Disk đang bật được đăng ký thành `disk_<id>` bằng `Filesystems::add_disk` (qua `DiskRegistry::framework_disk`); không đăng ký disk đang tắt
    - Không sửa `src/config/filesystems.rs`
    - _Requirements: 7.1, 7.2, 7.3_

  - [x] 13.2 Viết property test cho nạp disk lúc khởi động
    - **Property 22: Khởi động chỉ nạp các Storage_Disk đang bật thành disk framework**
    - **Validates: Requirements 7.2**

  - [x] 13.3 Viết unit test khởi động và đăng ký disk có dữ liệu sẵn
    - Khởi động trên DB trống tạo Default_Disk đúng từ biến môi trường
    - Đăng ký disk `local` có sẵn tệp trong `mount_path` không tạo dòng `files` nào
    - _Requirements: 6.6, 7.1_

- [x] 14. Handler và route admin
  - [x] 14.1 Cài đặt `handlers::admin_disks` và đăng ký route
    - `src/http/handlers/admin_disks.rs` (đăng ký trong `src/http/handlers/mod.rs`): `index`, `store`, `update`, `destroy`, `set_default`, `rescan`, `usage`, `migrate`, `migrations_show`, `migrations_cancel`, `placement_rules_index`, `placement_rules_store`, `placement_rules_destroy`
    - Thêm route vào khối `route.prefix("/admin")` của `src/routes/api.rs` như trong design; dùng `respond::fail`/`bad_request` với thông báo tiếng Việt và đúng mã 400/403/409/503/507
    - Placement_Rule: đúng một trong `folder_id` hoặc `shared_drive_id`, kiểm tra ở service
    - _Requirements: 1.3, 1.4, 1.8, 1.10, 2.1, 4.2, 4.11, 5.1, 5.7, 5.8, 6.1, 6.7_

- [x] 15. Giao diện Browser_Shell cho Admin
  - [x] 15.1 Trang quản lý ổ đĩa
    - Trang Inertia/React liệt kê Storage_Disk với thanh dung lượng, phần trăm đã dùng, nhãn Disk_Health, cảnh báo vàng (< 10%) và đỏ (< 5%) cho disk `local`; form thêm/sửa/xóa disk, đặt default, rescan
    - Đăng ký route trang trong `src/routes/web.rs` và kiểu TypeScript cần thiết
    - _Requirements: 2.5, 2.6, 2.7_

  - [x] 15.2 Màn hình Placement_Rule
    - Tạo, sửa, xóa Placement_Rule theo thư mục gốc hoặc Shared_Drive
    - _Requirements: 4.11_

  - [x] 15.3 Hiển thị tiến trình Disk_Migration_Job
    - Thanh phần trăm, poll mỗi 3 giây khi trạng thái là `queued` hoặc `running`; nút hủy
    - _Requirements: 5.12_

  - [x] 15.4 Viết test tính năng cho route admin
    - **Property 3: Mọi route admin đĩa từ chối người dùng không phải Admin**
    - `#[laravel::test]` cho từng route mới: người dùng không phải Admin nhận 403 và không đổi `storage_disks`, `disk_migrations`, `placement_rules`
    - **Validates: Requirements 1.8, 16.4**

- [x] 16. Checkpoint - Nhóm quản lý ổ đĩa hoàn tất
  - Ensure all tests pass, ask the user if questions arise. Chạy `cargo test`, `cargo clippy --all-targets` và `bun run types:check`; test của spec `laranas-drive-parity` phải vẫn đạt.

- [x] 17. Gỡ module `legacy` của Permission_Service (BỊ CHẶN bởi xác nhận của người dùng)
  - [x] 17.1 Xin xác nhận tường minh của người dùng trước khi xóa
    - Chỉ thực hiện khi Task 4, 6 và 16 đã đạt và `PERMISSIONS_BACKEND=library` là mặc định đã chạy ổn trên PostgreSQL (Requirement 21.26, 21.31)
    - Liệt kê rõ đường dẫn sẽ xóa (`src/services/permissions/legacy.rs`, nhánh `Backend::Legacy` trong `permissions/mod.rs`, biến `PERMISSIONS_BACKEND` và các dòng liên quan trong `.env.example`/`src/testing.rs`) và hỏi người dùng bằng công cụ hỏi đáp (reason `general-question`)
    - Nếu người dùng chưa trả lời "đồng ý" rõ ràng thì DỪNG, không thực hiện 17.2 và không xóa bất kỳ tệp nào
    - _Requirements: 21.26, 21.31_

  - [x] 17.2 Xóa `legacy.rs` và công tắc backend (chỉ sau khi 17.1 được xác nhận)
    - Xóa `src/services/permissions/legacy.rs`, bỏ nhánh `Legacy` và singleton `permissions_backend`, giữ nguyên chữ ký công khai `permissions::*`; sửa test tương đương hai backend (Property 48 và test đọc chéo) thành so với kết quả kỳ vọng cố định
    - Chạy `cargo check --all-targets --locked`, `cargo test`, `cargo clippy --all-targets`
    - _Requirements: 21.26, 21.31_

- [x] 18. Final checkpoint - Ensure all tests pass
  - Ensure all tests pass, ask the user if questions arise. Nếu Task 17 chưa được xác nhận thì ghi rõ `legacy.rs` vẫn được giữ.

## Notes

- Tasks marked with `*` are optional and can be skipped for faster MVP
- Each task references specific requirements for traceability
- Checkpoints ensure incremental validation
- Property tests dùng `proptest`, tối thiểu 100 lần lặp, gắn tag `Feature: laranas-feature-proposals, Property N: ...`, theo mẫu `tests/upload_*_prop.rs` và `tests/thumbnail_deletion_prop.rs`; Property 41–55 viết trên PostgreSQL (theo mẫu `tests/audit_authorization_prop.rs` nhưng không dùng SQLite); Property 56–65 (lược đồ và migration, A.2.17) chạy trên cả PostgreSQL và SQLite; mỗi property một tệp riêng tiền tố `role_`/`permissions_` để các sub-task chạy song song được
- Unit tests validate specific examples and edge cases
- Task 3.18 đến 3.35 (A.2.17, phương án B) được thêm vào cuối Task 3 để giữ ổn định số thứ tự 3.1 đến 3.17; thứ tự thực hiện đúng nằm ở Task Dependency Graph: 3.1 (ghim `rev`), 3.18 (cấu hình và provider), 3.19 và 3.20 (migration), 3.21 (grep) đều chạy trước 3.4 (`library.rs`) và 3.5, 3.6. Test lược đồ 3.22 đến 3.25 là bắt buộc, không đánh dấu `*`; chỉ property test 3.26 đến 3.35 là tùy chọn
- Đánh số: Task 1–6 là Phần A (mới); Task 7–16 là các task ổ đĩa cũ (số cũ N thành N+6, nội dung và thứ tự phụ thuộc giữ nguyên, kiểu ID đọc là `u64`); Task 17–18 là gỡ `legacy.rs` và checkpoint cuối
- Việc đo hiệu năng `folder_permissions` (A.2.9) không là task; chỉ tối ưu khi có số liệu, kèm Property 54
- Điểm cần người dùng xác nhận (A.2.15): sửa Requirement 21.3 (đúng commit `3cbab6d`), ngoại lệ fixture của `tests/migration_preservation_prop.rs` cho 21.11, và đăng ký provider có điều kiện hay không
- Requirement 8–15 và 18–20 nằm ngoài phạm vi của kế hoạch này

## Task Dependency Graph

```json
{
  "waves": [
    { "id": 0, "tasks": ["1.1"] },
    { "id": 1, "tasks": ["2.1"] },
    { "id": 2, "tasks": ["2.2", "2.3"] },
    { "id": 3, "tasks": ["2.4", "2.5", "2.7", "2.13"] },
    { "id": 4, "tasks": ["2.6", "2.8", "2.9", "2.10", "2.11", "2.12", "2.14"] },
    { "id": 5, "tasks": ["3.1", "3.2"] },
    { "id": 6, "tasks": ["3.3", "3.18"] },
    { "id": 7, "tasks": ["3.19"] },
    { "id": 8, "tasks": ["3.20"] },
    { "id": 9, "tasks": ["3.4", "3.21"] },
    { "id": 10, "tasks": ["3.5", "3.6"] },
    { "id": 11, "tasks": ["3.7", "3.8", "3.9", "3.10", "3.11", "3.12", "3.13", "3.14", "3.15", "3.16", "3.17", "3.22", "3.23", "3.24", "3.25", "3.26", "3.27", "3.28", "3.29", "3.30", "3.31", "3.32", "3.33", "3.34", "3.35"] },
    { "id": 12, "tasks": ["4"] },
    { "id": 13, "tasks": ["5.1", "5.2", "5.3"] },
    { "id": 14, "tasks": ["6"] },
    { "id": 15, "tasks": ["7.1"] },
    { "id": 16, "tasks": ["7.2"] },
    { "id": 17, "tasks": ["7.3", "8.1"] },
    { "id": 18, "tasks": ["8.2", "9.1", "9.2"] },
    { "id": 19, "tasks": ["8.3", "8.4", "8.5", "8.6", "8.7", "8.8", "9.3", "9.4", "9.5", "9.6", "9.7"] },
    { "id": 20, "tasks": ["10"] },
    { "id": 21, "tasks": ["11.1", "11.2"] },
    { "id": 22, "tasks": ["11.3", "11.4", "11.5", "11.6", "12.1", "12.2", "13.1"] },
    { "id": 23, "tasks": ["11.7", "12.3", "12.4", "12.5", "12.6", "12.7", "13.2", "13.3", "14.1"] },
    { "id": 24, "tasks": ["15.1", "15.2", "15.3", "15.4"] },
    { "id": 25, "tasks": ["16"] },
    { "id": 26, "tasks": ["17.1"] },
    { "id": 27, "tasks": ["17.2"] },
    { "id": 28, "tasks": ["18"] }
  ]
}
```
