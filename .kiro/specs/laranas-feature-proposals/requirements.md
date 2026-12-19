# Requirements Document

## Introduction

Tài liệu này đề xuất các tính năng cần bổ sung cho LaraNAS (`e:\workspace\projects\laranas`, Rust + Inertia/React) sau khi 19 requirement của spec `.kiro/specs/laranas-drive-parity` đã hoàn tất. Spec đó đã bao gồm: share link, phiên bản file, quota, Starred/Recent/Trash, thumbnail/preview, upload chunked, comment và activity log, tìm kiếm nâng cao và dashboard admin, shared drive và file request. Tài liệu này KHÔNG lặp lại các nội dung đó.

**Nhóm ưu tiên chính: Quản lý ổ đĩa (Requirement 1 đến 7 và Requirement 19).** Theo phản hồi "quản lý disk, thêm disk, gán thư mục trong disk cho user gán quyền và dung lượng", nhóm này bao gồm: (1) quản lý disk (danh sách, chi tiết, bật, tắt, sửa) ở Requirement 1 và 6; (2) thêm disk `local` hoặc `s3` kèm kiểm tra hợp lệ ở Requirement 1 và 7; (3) gán thư mục trên disk cho người dùng (Disk_Assignment), (4) cấp quyền trên thư mục đã gán bằng cơ chế Folder_Role hiện có và ba vai trò Member, Manager, Admin, và (5) đặt hạn mức dung lượng theo từng Disk_Assignment, đều ở Requirement 19. Phân tích dự án tham chiếu `E:\workspace\projects\reference\cloudify` (Laravel + Botble CMS) cho thấy:

- Cloudify chọn đúng một nơi lưu file cho toàn hệ thống qua cài đặt `media_driver` (hàm `RvMedia::getMediaDriver()`, mặc định `public`). Danh sách driver (`RvMedia::getAvailableDrivers()`): `public` (đĩa cục bộ), `s3`, `r2`, `do_spaces`, `wasabi`, `bunnycdn`, `backblaze`, cộng thêm Google Drive (`GoogleDriveStorageAdapter`) và Google Cloud Storage (`GoogleCloudStorageAdapter`) trong package `cloudify`.
- Thông tin kết nối (key, secret, bucket, region, root, folder id) lưu trong bảng cài đặt (`setting('media_*')`), được nạp thành disk động lúc khởi động (`MediaServiceProvider`, `RvMedia::setS3Disk()` và các hàm tương tự).
- Cloudify KHÔNG có: danh sách nhiều đĩa dùng đồng thời, điểm mount, dung lượng trống hay đã dùng theo đĩa, kiểm tra sức khỏe đĩa, chọn đĩa theo thư mục hoặc người dùng, và di chuyển dữ liệu giữa các đĩa. Các phần này là bổ sung mới cho LaraNAS, lấy mô hình "disk đăng ký trong cài đặt, nạp động" của Cloudify làm nền.

Hiện trạng LaraNAS: `src/config/filesystems.rs` đăng ký disk `local`, `public` và `s3` từ biến môi trường; `src/services/storage.rs` ghi mọi file vào disk mặc định `FILESYSTEM_DISK` với đường dẫn `files/<tên>`; cột `files.path` lưu đường dẫn tương đối. Vì vậy mọi file hiện có thuộc về disk mặc định, và thiết kế mới phải coi "không có `disk_id`" là disk mặc định.

Các nhóm còn lại: truy cập NAS và self-host (WebDAV, S3, đồng bộ, sao lưu, ZIP phía server, dedup, giám sát SMART), cộng tác (thông báo, tag, album, khóa file, hardening share link, PWA, dark mode, i18n), bảo mật và vận hành (2FA, SSO, rate limiting, phát hiện đăng nhập bất thường, metrics, health check).

**Phân nhóm theo vai trò (Requirement 17 và 18).** Theo phản hồi "cần phân nhóm gồm cho thành viên, quản lý, admin", mọi tính năng được phân quyền theo ba vai trò: Thành viên (Member), Quản lý (Manager) và Admin. Hiện trạng LaraNAS, đã kiểm tra trong mã nguồn:

- Vai trò lưu bằng bảng role/permission kiểu Spatie (`src/services/permissions.rs`, hàm `ensure_role`, `has_role`, `users_with_role`, `assign_role`). Không có cột `role` hoặc `is_admin` trên bảng `users`.
- Role toàn cục duy nhất hiện có là `admin`, được seed bởi `seed_base` trong `src/console/seed_common.rs`. Admin vượt mọi kiểm tra quyền thư mục (`folder_permissions`, `file_permissions`).
- Quyền theo thư mục dùng Folder_Role `Folder.{id}.admin|editor|viewer` cùng quyền `Folder.{id}.create|read|update|delete`.
- Middleware `require_admin` (`src/http/middleware/require_admin.rs`) bọc nhóm route `/api/v1/admin`. Một số handler còn tự kiểm tra lại `has_role("admin")`.
- Mọi route API là `POST`, định danh nằm trong body (`src/routes/api.rs`).

Vì vậy mô hình mới mở rộng chứ không thay thế: thêm role toàn cục `manager`, Member là người dùng không có role toàn cục nào, người dùng và Admin hiện có giữ nguyên hành vi.

Tài liệu này chỉ đặc tả yêu cầu. Chưa có thay đổi mã nguồn nào ở giai đoạn này. Tài liệu thiết kế (`design.md`) và danh sách nhiệm vụ (`tasks.md`) chỉ được viết sau khi người dùng duyệt tài liệu này. Mọi route mới theo quy ước LaraNAS: phương thức `POST`, định danh nằm trong body JSON. Ngoại lệ duy nhất là `/health`, `/metrics`, `/dav` và `/s3` vì phải tương thích giao thức bên ngoài.

## Glossary

- **LaraNAS**: Ứng dụng Rust trong `e:\workspace\projects\laranas`.
- **Storage_Disk**: Một nơi lưu nội dung file được đăng ký trong LaraNAS, gồm loại (`local`, `s3`), tên hiển thị, thông số kết nối và trạng thái.
- **Default_Disk**: Disk được chọn bởi `FILESYSTEM_DISK` trong môi trường chạy. Mọi file hiện có chưa gán `disk_id` thuộc về Default_Disk.
- **Disk_Registry**: Thành phần của LaraNAS quản lý danh sách Storage_Disk (bảng `storage_disks`).
- **Mount_Path**: Đường dẫn gốc trên máy chủ của một Storage_Disk loại `local` (ví dụ `/mnt/data2`).
- **Disk_Usage**: Bộ ba số byte `total`, `used`, `free` của một Storage_Disk. Với disk `local` lấy từ hệ điều hành. Với disk `s3` chỉ có `used` (tổng dung lượng đối tượng LaraNAS đã ghi).
- **Disk_Health**: Trạng thái của một Storage_Disk, một trong `online`, `degraded`, `offline`.
- **Placement_Rule**: Quy tắc chọn Storage_Disk cho file mới, theo thư mục gốc, Shared_Drive hoặc người dùng.
- **Disk_Migration_Job**: Tác vụ nền chuyển nội dung file từ Storage_Disk nguồn sang Storage_Disk đích.
- **Disk_Assignment**: Bản ghi trong bảng `disk_assignments` gán một thư mục gốc nằm trên một Storage_Disk (kèm `subpath` tùy chọn) cho một Assigned_User, gồm `disk_id`, `user_id`, `folder_id`, `subpath`, `quota_bytes` (null nghĩa là không giới hạn theo assignment), `used_bytes`, `status` (`active` hoặc `revoked`), `created_by`, `created_at` và `updated_at`.
- **Assigned_User**: Người dùng được gán trong một Disk_Assignment (`disk_assignments.user_id`).
- **Assigned_Folder**: Thư mục (`folders.id`) là gốc của một Disk_Assignment. Mọi file và thư mục con của nó thuộc cây của Disk_Assignment.
- **Assignment_Quota**: Giới hạn byte `quota_bytes` của một Disk_Assignment.
- **User_Quota**: Hạn mức theo người dùng đã có trong spec `laranas-drive-parity` (Quota_Service, bảng quota theo người dùng, mặc định 15 GiB).
- **Effective_Quota**: Giới hạn thực tế áp dụng cho một lần ghi vào cây của Disk_Assignment, là giới hạn chặt hơn trong hai giới hạn: phần còn lại của User_Quota và phần còn lại của Assignment_Quota.
- **Admin**: Người dùng có role toàn cục `admin` (kiểm tra bằng `has_role("admin")` và middleware `require_admin` hiện có).
- **Manager**: Người dùng có role toàn cục `manager` (role mới, thêm bằng `permissions::ensure_role("manager")`), không có role `admin`.
- **Member**: Người dùng đã xác thực không có role toàn cục `admin` hoặc `manager`. Mọi người dùng hiện có chưa có role toàn cục đều là Member.
- **Vai_Trò_Toàn_Cục**: Một trong `admin`, `manager`, `member`. Role `member` KHÔNG lưu thành dòng role; Member được suy ra từ việc không có role `admin` và `manager`.
- **Folder_Role**: Role theo thư mục hiện có dạng `Folder.{id}.admin`, `Folder.{id}.editor`, `Folder.{id}.viewer`. Folder_Role độc lập với Vai_Trò_Toàn_Cục.
- **Manager_Scope**: Tập các Shared_Drive mà Manager giữ Folder_Role `admin` trên thư mục gốc của Shared_Drive đó. Với Disk_Assignment, Manager_Scope còn gồm mọi thư mục nằm trong cây của một Shared_Drive thuộc tập này và mọi Assigned_Folder mà Manager giữ Folder_Role `admin`.
- **Role_Policy**: Thành phần dịch vụ trung tâm trả lời câu hỏi "người dùng này có Vai_Trò_Toàn_Cục nào và được làm hành động nào", dùng chung cho middleware và handler.
- **Permission_Matrix**: Bảng quyền theo Vai_Trò_Toàn_Cục cho từng tính năng, định nghĩa trong Requirement 18.
- **Shared_Drive**: Ổ chung theo nhóm, định nghĩa trong spec `laranas-drive-parity`.
- **Share_Link**: Liên kết chia sẻ, định nghĩa trong spec `laranas-drive-parity`.
- **Browser_Shell**: Giao diện duyệt file Inertia/React của LaraNAS.
- **JWT_Auth**: Cơ chế xác thực JWT hai token (access và refresh) hiện có của LaraNAS.
- **WebDAV_Server**: Endpoint WebDAV của LaraNAS dưới đường dẫn `/dav`.
- **S3_Gateway**: Endpoint tương thích S3 của LaraNAS dưới đường dẫn `/s3`.
- **Sync_Client**: Ứng dụng bên ngoài đồng bộ thư mục cục bộ với LaraNAS qua API.
- **Backup_Archive**: Tệp sao lưu gồm bản dump cơ sở dữ liệu và nội dung file.
- **Content_Hash**: Giá trị SHA-256 (hex) của nội dung một file.
- **Notification_Center**: Thành phần gửi và lưu thông báo trong ứng dụng và email.
- **Tag**: Nhãn do người dùng tạo và gán cho file hoặc thư mục.
- **Album**: Tập hợp file ảnh hoặc video do người dùng chọn, không phụ thuộc cấu trúc thư mục.
- **File_Lock**: Khóa độc quyền sửa một file do một người dùng giữ.
- **TOTP**: Mật khẩu một lần theo thời gian (RFC 6238) dùng cho xác thực hai yếu tố.
- **Metrics_Endpoint**: Endpoint `/metrics` xuất số liệu định dạng Prometheus.
- **Health_Endpoint**: Endpoint `/health` báo tình trạng các thành phần.
- **Medialibrary**: Crate `spatie-laravel-medialibrary` 0.2.0 từ fork `https://github.com/TanNhatCMS/laravel-medialibrary-rust`, nhánh `laravel-0.2-compat` (bản sao cục bộ `e:\workspace\projects\forks\laravel-medialibrary-rust`), yêu cầu `laravel-rust >=0.2.0`, đã khai báo trong `laranas/Cargo.toml` dưới dạng git dependency với feature `s3`.
- **Media_Storage**: Lớp lưu trữ nội dung file của LaraNAS (module `src/services/media_storage.rs`), là điểm duy nhất ghi, đọc, xóa, sao chép nội dung file và sinh bản phái sinh, được cài đặt bằng Medialibrary. Thay thế đường dẫn ghi tay trong `src/services/storage.rs` cho nội dung file người dùng.
- **Media_Row**: Một dòng trong bảng `media` do Medialibrary quản lý, đại diện cho nội dung của đúng một `files` hoặc một `file_versions`.
- **Media_Collection**: Tên collection của Medialibrary. LaraNAS dùng `content` cho nội dung chính của file, `versions` cho File_Version và `thumbnails` cho bản phái sinh.
- **Media_Conversion**: Bản phái sinh do Medialibrary sinh (thumbnail 320x320 là conversion `thumb`).
- **Media_Queue**: Hàng đợi tên `media` chạy bởi `queue:work --queue=media`, dùng cho conversion và dọn file của Medialibrary.
- **Media_Backfill_Job**: Tác vụ nền tạo Media_Row cho các file đã có trước tính năng này mà không di chuyển hay xóa tệp vật lý.
- **Legacy_Path**: Giá trị `files.path` dạng `files/<tên>` và `file_versions.storage_path` dạng `versions/{file_id}/{version}` đã có.
- **Media_Flag**: Cấu hình `MEDIA_STORAGE_ENABLED` quyết định ghi file mới qua Media_Storage (true) hay qua đường cũ (false).
- **Permission_Service**: Mô-đun role và permission viết tay `src/services/permissions.rs` hiện có; sau Requirement 21 là lớp wrapper mỏng của LaraNAS trên Permission_Library.
- **Permission_Library**: Crate `spatie-laravel-permission` 0.2.0 từ fork `https://github.com/TanNhatCMS/laravel-permission-rust`, nhánh `laravel-0.2-compat` (bản sao cục bộ `e:\workspace\projects\forks\laravel-permission-rust`), yêu cầu `laravel-rust >=0.2.0`, khóa mặc định `u64`, đã khai báo trong `laranas/Cargo.toml` dưới dạng git dependency.
- **Permission_Backend_Switch**: Cấu hình `PERMISSIONS_BACKEND` (`legacy` hoặc `library`) chọn Permission_Service cũ hay Permission_Library trong giai đoạn chuyển đổi.

## Requirements

### Requirement 1: Đăng ký và liệt kê Storage_Disk

**User Story:** Là Admin, tôi muốn đăng ký nhiều ổ đĩa lưu trữ và xem danh sách của chúng, để LaraNAS dùng được nhiều ổ thay vì chỉ một disk mặc định.

#### Acceptance Criteria

1. THE LaraNAS SHALL lưu mỗi Storage_Disk trong bảng `storage_disks` do migration mới tạo, gồm `id`, `name`, `driver`, `config` (JSON), `is_default`, `is_enabled`, `read_only`, `created_at` và `updated_at`.
2. WHEN migration mới chạy trên cơ sở dữ liệu đã có dữ liệu, THE LaraNAS SHALL tạo đúng một dòng Storage_Disk đại diện cho Default_Disk với `is_default` bằng true và giữ nguyên mọi dòng của bảng `files` và `folders`.
3. WHEN Admin hoặc Manager gửi `POST /api/v1/admin/disks/list`, THE LaraNAS SHALL trả về danh sách Storage_Disk theo envelope `{success, data}` gồm `id`, `name`, `driver`, `is_default`, `is_enabled`, `read_only`, Disk_Health và Disk_Usage, và SHALL ẩn `config` đối với Manager.
4. WHEN Admin gửi `POST /api/v1/admin/disks/create` với `driver` bằng `local` và `mount_path` là một thư mục tồn tại và ghi được trên máy chủ, THE Disk_Registry SHALL tạo Storage_Disk mới và trả về HTTP 200.
5. WHEN Admin gửi `POST /api/v1/admin/disks/create` với `driver` bằng `s3` kèm `bucket`, `region`, `endpoint`, `access_key` và `secret_key`, THE Disk_Registry SHALL kiểm tra kết nối bằng một thao tác ghi và xóa đối tượng thử trước khi tạo Storage_Disk.
6. IF `mount_path` không tồn tại, không phải thư mục hoặc không ghi được, THEN THE Disk_Registry SHALL từ chối yêu cầu với HTTP 400 và thông báo tiếng Việt nêu lý do.
7. IF kiểm tra kết nối S3 thất bại, THEN THE Disk_Registry SHALL từ chối yêu cầu với HTTP 400 và không tạo dòng nào trong `storage_disks`.
8. IF một người dùng không phải Admin gọi route ghi (`create`, `update`, `enable`, `disable`, `default`, `migrate`, `delete`, `rescan`) dưới `/api/v1/admin/disks`, THEN THE LaraNAS SHALL trả về HTTP 403, và IF một Member gọi bất kỳ route nào dưới `/api/v1/admin/disks`, THEN THE LaraNAS SHALL trả về HTTP 403.
9. THE Disk_Registry SHALL lưu `secret_key` của disk `s3` ở dạng mã hóa bằng khóa dẫn xuất từ `APP_KEY` và SHALL che giá trị này trong mọi phản hồi API và mọi dòng log.
10. WHEN Admin gửi `POST /api/v1/admin/disks/update` với `id` trong body và đổi `name`, `is_enabled` hoặc `read_only`, THE Disk_Registry SHALL cập nhật các trường đó và ghi một dòng activity log.
11. IF Admin gửi `POST /api/v1/admin/disks/update` đổi `driver` hoặc `mount_path` của Storage_Disk đang có ít nhất một file, THEN THE Disk_Registry SHALL từ chối với HTTP 400.
12. WHEN Admin hoặc Manager gửi `POST /api/v1/admin/disks/show` với `id` trong body, THE Disk_Registry SHALL trả về chi tiết một Storage_Disk gồm các trường của tiêu chí 3, Disk_Usage, số Disk_Assignment đang `active`, tổng `quota_bytes` đã cấp cho các Disk_Assignment của disk đó và 20 hoạt động gần nhất, và SHALL ẩn `config` đối với Manager.
13. WHEN Admin gửi `POST /api/v1/admin/disks/enable` hoặc `POST /api/v1/admin/disks/disable` với `id` trong body, THE Disk_Registry SHALL đặt `is_enabled` tương ứng, áp dụng ràng buộc của tiêu chí 5 và 8 của Requirement 6 và ghi một dòng activity log.
14. IF Admin gửi `POST /api/v1/admin/disks/create` với `name` trùng `name` của Storage_Disk khác (không phân biệt hoa thường) hoặc với `mount_path` trùng, chứa hoặc nằm trong `mount_path` của Storage_Disk loại `local` khác, THEN THE Disk_Registry SHALL từ chối với HTTP 422 và thông báo tiếng Việt nêu disk bị trùng.
15. IF `driver` của `POST /api/v1/admin/disks/create` ngoài `local` và `s3`, hoặc thiếu trường bắt buộc của driver đã chọn, THEN THE Disk_Registry SHALL từ chối với HTTP 422 và nêu danh sách trường lỗi trong `data.errors`.
16. WHEN Admin tạo, sửa, bật, tắt hoặc xóa một Storage_Disk, THE Disk_Registry SHALL ghi activity log gồm người thực hiện, `disk_id` và các trường thay đổi, và SHALL che mọi giá trị bí mật trong dòng log.

### Requirement 2: Dung lượng và mức sử dụng theo đĩa

**User Story:** Là Admin hoặc Manager, tôi muốn xem dung lượng tổng, đã dùng và còn trống của từng ổ đĩa, để biết khi nào cần thêm ổ hoặc dọn dẹp.

#### Acceptance Criteria

1. WHEN Admin hoặc Manager gửi `POST /api/v1/admin/disks/usage` với `id` trong body, THE Disk_Registry SHALL trả về `total`, `used`, `free` (byte) và `files_count` của Storage_Disk đó.
2. WHERE Storage_Disk có `driver` bằng `local`, THE Disk_Registry SHALL lấy `total` và `free` từ phân vùng chứa Mount_Path.
3. WHERE Storage_Disk có `driver` bằng `s3`, THE Disk_Registry SHALL trả `total` và `free` bằng null và SHALL tính `used` bằng tổng cột `files.size` của các file thuộc disk đó.
4. THE Disk_Registry SHALL lưu đệm kết quả Disk_Usage tối đa 60 giây cho mỗi Storage_Disk.
5. WHEN Admin mở trang quản lý ổ đĩa, THE Browser_Shell SHALL hiển thị mỗi Storage_Disk với thanh dung lượng, phần trăm đã dùng và nhãn Disk_Health.
6. WHILE `free` của một Storage_Disk loại `local` nhỏ hơn 10% của `total`, THE Browser_Shell SHALL hiển thị cảnh báo màu vàng trên thẻ ổ đĩa đó.
7. WHILE `free` của một Storage_Disk loại `local` nhỏ hơn 5% của `total`, THE Browser_Shell SHALL hiển thị cảnh báo màu đỏ trên thẻ ổ đĩa đó.
8. WHEN `free` của một Storage_Disk loại `local` giảm xuống dưới 5% của `total`, THE Notification_Center SHALL gửi thông báo tới mọi Admin và mọi Manager, tối đa một thông báo mỗi 24 giờ cho mỗi Storage_Disk.
9. THE Disk_Registry SHALL trả kèm Disk_Usage trường `allocated_bytes` bằng tổng `quota_bytes` của các Disk_Assignment `active` có quota trên Storage_Disk đó, và SHALL cho phép `allocated_bytes` vượt `total` (cấp phát vượt mức) mà vẫn đánh dấu `over_provisioned` bằng true trong phản hồi.

### Requirement 3: Giám sát sức khỏe đĩa

**User Story:** Là Admin, tôi muốn LaraNAS tự kiểm tra tình trạng từng ổ đĩa, để phát hiện sớm ổ bị ngắt, đầy hoặc lỗi.

#### Acceptance Criteria

1. THE LaraNAS SHALL chạy một tác vụ định kỳ mỗi 5 phút kiểm tra từng Storage_Disk đang bật.
2. WHEN tác vụ kiểm tra chạy trên Storage_Disk loại `local`, THE Disk_Registry SHALL ghi và đọc lại một tệp thử trong thư mục `.laranas-health` của Mount_Path và SHALL đo thời gian của thao tác.
3. WHEN tác vụ kiểm tra chạy trên Storage_Disk loại `s3`, THE Disk_Registry SHALL ghi, đọc và xóa một đối tượng thử có tiền tố `.laranas-health/`.
4. IF thao tác thử của một Storage_Disk thất bại, THEN THE Disk_Registry SHALL đặt Disk_Health của disk đó thành `offline` và lưu thông điệp lỗi cùng thời điểm kiểm tra.
5. IF thao tác thử thành công nhưng mất hơn 2000 ms, THEN THE Disk_Registry SHALL đặt Disk_Health thành `degraded`.
6. WHEN thao tác thử thành công trong 2000 ms, THE Disk_Registry SHALL đặt Disk_Health thành `online`.
7. WHEN Disk_Health của một Storage_Disk chuyển từ `online` sang `offline` hoặc `degraded`, THE Notification_Center SHALL gửi thông báo tới mọi Admin và mọi Manager.
8. WHILE Disk_Health của một Storage_Disk là `offline`, THE LaraNAS SHALL trả HTTP 503 với thông báo tiếng Việt cho yêu cầu tải xuống hoặc xem file thuộc disk đó và SHALL giữ nguyên các yêu cầu đối với file thuộc disk khác.
9. WHERE công cụ `smartctl` có sẵn trên máy chủ và Storage_Disk loại `local` khai báo thiết bị khối, THE Disk_Registry SHALL đọc trạng thái SMART (đạt hoặc không đạt, nhiệt độ, số sector hỏng) và đưa vào phản hồi của `POST /api/v1/admin/disks/usage`.

### Requirement 4: Chọn đĩa lưu file mới

**User Story:** Là Admin, tôi muốn chỉ định ổ đĩa nào chứa file mới, để phân bổ dữ liệu theo dung lượng và mục đích.

#### Acceptance Criteria

1. THE LaraNAS SHALL thêm cột `files.disk_id` cho phép null, tham chiếu `storage_disks.id`, bằng migration mới và SHALL coi giá trị null là Default_Disk.
2. WHEN Admin gửi `POST /api/v1/admin/disks/default` với `id` trong body, THE Disk_Registry SHALL đặt `is_default` bằng true cho disk đó và false cho các disk còn lại trong cùng một giao dịch.
3. WHEN một file mới được tải lên, THE LaraNAS SHALL ghi nội dung vào Storage_Disk do Placement_Rule chọn và lưu `disk_id` tương ứng trong dòng `files`.
4. WHERE một Placement_Rule gắn thư mục gốc hoặc Shared_Drive với một Storage_Disk, THE LaraNAS SHALL dùng disk đó cho mọi file mới nằm trong thư mục gốc hoặc Shared_Drive đó.
5. WHERE không có Placement_Rule khớp, THE LaraNAS SHALL dùng Storage_Disk có `is_default` bằng true.
6. IF Storage_Disk được chọn có `is_enabled` bằng false, `read_only` bằng true hoặc Disk_Health bằng `offline`, THEN THE LaraNAS SHALL từ chối tải lên với HTTP 503 và thông báo tiếng Việt.
7. IF Storage_Disk loại `local` được chọn có `free` nhỏ hơn kích thước file tải lên, THEN THE LaraNAS SHALL từ chối tải lên với HTTP 507 và thông báo tiếng Việt nêu số byte còn trống.
8. WHEN LaraNAS đọc, xóa hoặc tạo phiên bản của một file có `disk_id`, THE LaraNAS SHALL thực hiện thao tác trên đúng Storage_Disk đó.
9. WHEN LaraNAS đọc hoặc xóa một file có `disk_id` bằng null, THE LaraNAS SHALL thực hiện thao tác trên Default_Disk giống hành vi trước khi có tính năng này.
10. THE LaraNAS SHALL giữ nguyên hợp đồng `{success, message?, data?}` và mã trạng thái của các route `/api/v1/file/*` và `/api/v1/folder/*` hiện có.
11. THE Browser_Shell SHALL cung cấp cho Admin màn hình tạo, sửa và xóa Placement_Rule cho mọi phạm vi.
12. WHEN Manager gửi `POST /api/v1/admin/disks/placement-rules/create`, `update` hoặc `delete` cho một Shared_Drive thuộc Manager_Scope và Storage_Disk đích có `is_enabled` bằng true và `read_only` bằng false, THE Disk_Registry SHALL thực hiện thao tác đó.
13. IF Manager gửi thao tác Placement_Rule cho Shared_Drive ngoài Manager_Scope, cho phạm vi thư mục gốc hoặc người dùng, hoặc cho Storage_Disk không bật hoặc chỉ đọc, THEN THE Disk_Registry SHALL từ chối với HTTP 403.
14. WHILE một thư mục nằm trong cây của một Disk_Assignment đang `active`, THE LaraNAS SHALL ghi file mới vào Storage_Disk của Disk_Assignment đó và SHALL ưu tiên quy tắc này hơn mọi Placement_Rule khớp.

### Requirement 5: Di chuyển dữ liệu giữa các đĩa

**User Story:** Là Admin, tôi muốn chuyển dữ liệu từ ổ này sang ổ khác, để thay ổ cũ, giải phóng ổ đầy hoặc chuyển lên S3 mà không mất file.

#### Acceptance Criteria

1. WHEN Admin gửi `POST /api/v1/admin/disks/migrate` với `id` và `target_disk_id` trong body, THE LaraNAS SHALL tạo một Disk_Migration_Job ở trạng thái `queued` và chạy qua hàng đợi hiện có.
2. THE LaraNAS SHALL lưu mỗi Disk_Migration_Job trong bảng `disk_migrations` gồm `source_disk_id`, `target_disk_id`, `status`, `total_files`, `moved_files`, `failed_files`, `bytes_moved`, `started_at` và `finished_at`.
3. WHEN Disk_Migration_Job xử lý một file, THE LaraNAS SHALL sao chép nội dung sang Storage_Disk đích, so sánh Content_Hash của nguồn và đích, và chỉ sau đó cập nhật `files.disk_id` và xóa nội dung ở nguồn.
4. IF Content_Hash của nguồn và đích khác nhau, THEN THE LaraNAS SHALL xóa bản sao ở đích, giữ nguyên file ở nguồn, tăng `failed_files` và ghi lỗi vào activity log.
5. WHILE Disk_Migration_Job đang chạy, THE LaraNAS SHALL phục vụ yêu cầu đọc file đang di chuyển từ Storage_Disk nguồn cho tới khi `files.disk_id` được cập nhật.
6. WHEN Disk_Migration_Job được chạy lại sau khi bị dừng, THE LaraNAS SHALL bỏ qua các file đã có `disk_id` bằng `target_disk_id` và tiếp tục từ các file còn lại.
7. WHEN Admin gửi `POST /api/v1/admin/disks/migrations/cancel` với `id` trong body, THE LaraNAS SHALL dừng Disk_Migration_Job sau khi hoàn tất file đang xử lý và đặt `status` thành `cancelled`.
8. WHEN Admin hoặc Manager gửi `POST /api/v1/admin/disks/migrations/show` với `id` trong body, THE LaraNAS SHALL trả về `status`, `total_files`, `moved_files`, `failed_files` và `bytes_moved`.
9. IF Storage_Disk đích có `free` nhỏ hơn tổng kích thước các file cần chuyển, THEN THE LaraNAS SHALL từ chối tạo Disk_Migration_Job với HTTP 507.
10. IF `target_disk_id` bằng `source_disk_id`, THEN THE LaraNAS SHALL từ chối yêu cầu với HTTP 400.
11. THE LaraNAS SHALL chỉ cho phép một Disk_Migration_Job ở trạng thái `queued` hoặc `running` trên mỗi Storage_Disk nguồn.
12. THE Browser_Shell SHALL hiển thị tiến trình Disk_Migration_Job bằng thanh phần trăm và cập nhật mỗi 3 giây trong khi trạng thái là `queued` hoặc `running`.

### Requirement 6: Gỡ, vô hiệu hóa và thêm đĩa an toàn

**User Story:** Là Admin, tôi muốn gỡ một ổ đĩa mà không làm mồ côi file, để hệ thống luôn nhất quán.

#### Acceptance Criteria

1. IF Admin gửi `POST /api/v1/admin/disks/delete` với `id` trong body cho Storage_Disk đang có ít nhất một file hoặc phiên bản file, THEN THE Disk_Registry SHALL từ chối với HTTP 409 và nêu số file còn lại.
2. IF Admin gửi `POST /api/v1/admin/disks/delete` cho Storage_Disk có `is_default` bằng true, THEN THE Disk_Registry SHALL từ chối với HTTP 409.
3. WHEN Admin gửi `POST /api/v1/admin/disks/delete` cho Storage_Disk không còn file, THE Disk_Registry SHALL xóa dòng `storage_disks` tương ứng và KHÔNG xóa bất kỳ tệp nào trên Mount_Path hoặc bucket.
4. WHEN Admin đặt `read_only` bằng true cho một Storage_Disk, THE LaraNAS SHALL tiếp tục phục vụ đọc từ disk đó và từ chối ghi mới theo tiêu chí 6 của Requirement 4.
5. WHEN Admin đặt `is_enabled` bằng false cho một Storage_Disk đang có file, THE LaraNAS SHALL từ chối thao tác này với HTTP 409 cho tới khi Disk_Migration_Job chuyển hết file khỏi disk đó.
6. WHEN Admin thêm một Storage_Disk loại `local` có Mount_Path chứa dữ liệu sẵn có, THE Disk_Registry SHALL chỉ đăng ký disk mà không quét hoặc nhập các tệp có sẵn.
7. WHEN Admin gửi `POST /api/v1/admin/disks/rescan` với `id` trong body, THE Disk_Registry SHALL so khớp các đường dẫn trong bảng `files` của disk đó với nội dung thực tế và trả về danh sách file mất nội dung (orphan DB) và tệp không có dòng DB (orphan disk), không thay đổi dữ liệu nào.
8. IF Admin gửi `POST /api/v1/admin/disks/delete` hoặc `disable` cho Storage_Disk đang có ít nhất một Disk_Assignment ở trạng thái `active`, THEN THE Disk_Registry SHALL từ chối với HTTP 409 và nêu số Disk_Assignment còn lại, cho tới khi các Disk_Assignment đó được chuyển sang disk khác bằng Disk_Migration_Job hoặc bị thu hồi theo Requirement 19.

### Requirement 7: Cấu hình đĩa từ môi trường và tương thích ngược

**User Story:** Là người vận hành, tôi muốn cấu hình hiện tại bằng `FILESYSTEM_DISK` và `AWS_*` vẫn chạy nguyên, để nâng cấp không phải cấu hình lại.

#### Acceptance Criteria

1. WHEN LaraNAS khởi động trên cơ sở dữ liệu chưa có Storage_Disk nào, THE LaraNAS SHALL tạo Storage_Disk mặc định từ `FILESYSTEM_DISK` và các biến `AWS_*` hiện có.
2. WHEN LaraNAS khởi động, THE LaraNAS SHALL nạp mọi Storage_Disk đang bật từ bảng `storage_disks` thành disk của framework có tên `disk_<id>`.
3. THE LaraNAS SHALL giữ nguyên `src/config/filesystems.rs` với các disk `local`, `public` và `s3` để các hàm `storage::put`, `storage::get` và `storage::delete` hiện có tiếp tục chạy trên Default_Disk.
4. THE LaraNAS SHALL giữ nguyên định dạng `files.path` dạng `files/<tên>` cho mọi file hiện có.
5. THE LaraNAS SHALL giữ nguyên các route, JWT_Auth, signed URL `/view/{base64}` và dữ liệu hiện có.
6. WHEN migration của nhóm Storage_Disk chạy trên cơ sở dữ liệu SQLite rỗng và trên PostgreSQL có dữ liệu, THE LaraNAS SHALL hoàn tất không lỗi.
7. WHERE biến môi trường `DISKS_MAX_LOCAL_MOUNT_ROOT` được đặt, THE Disk_Registry SHALL chỉ chấp nhận `mount_path` nằm dưới thư mục đó.
8. IF `mount_path` chứa thành phần `..` hoặc trỏ qua liên kết tượng trưng ra ngoài `DISKS_MAX_LOCAL_MOUNT_ROOT`, THEN THE Disk_Registry SHALL từ chối yêu cầu với HTTP 400.

### Requirement 8: Truy cập WebDAV và S3 Gateway

**User Story:** Là người dùng NAS, tôi muốn mount LaraNAS như ổ mạng và dùng công cụ S3, để truy cập file mà không cần trình duyệt.

#### Acceptance Criteria

1. THE WebDAV_Server SHALL hỗ trợ các phương thức `OPTIONS`, `PROPFIND`, `GET`, `PUT`, `MKCOL`, `DELETE`, `MOVE` và `COPY` dưới `/dav`.
2. WHEN một client WebDAV gửi thông tin Basic Auth hợp lệ, THE WebDAV_Server SHALL xác thực bằng tên đăng nhập và mật khẩu ứng dụng (app password) của người dùng.
3. THE LaraNAS SHALL cho người dùng tạo, liệt kê và thu hồi app password riêng cho WebDAV và S3_Gateway, lưu dưới dạng băm.
4. WHEN WebDAV_Server nhận một thao tác, THE WebDAV_Server SHALL kiểm tra quyền thư mục bằng Permission_Service hiện có và trả HTTP 403 khi người dùng thiếu quyền.
5. WHEN WebDAV_Server nhận `PUT`, THE WebDAV_Server SHALL áp dụng quota và Placement_Rule giống tải lên qua API.
6. WHEN S3_Gateway nhận yêu cầu ký AWS Signature V4 hợp lệ, THE S3_Gateway SHALL phục vụ `ListBuckets`, `ListObjectsV2`, `GetObject`, `PutObject`, `DeleteObject` và multipart upload.
7. IF chữ ký của yêu cầu S3_Gateway không hợp lệ hoặc quá hạn quá 15 phút, THEN THE S3_Gateway SHALL trả HTTP 403 với mã lỗi `SignatureDoesNotMatch`.
8. WHERE tính năng WebDAV hoặc S3_Gateway chưa được bật bằng biến môi trường `WEBDAV_ENABLED` hoặc `S3_GATEWAY_ENABLED`, THE LaraNAS SHALL không đăng ký các route `/dav` hoặc `/s3`.

### Requirement 9: Đồng bộ, sao lưu và khôi phục

**User Story:** Là quản trị viên NAS, tôi muốn đồng bộ thư mục máy tính và sao lưu định kỳ, để dữ liệu an toàn khi mất máy hoặc mất ổ.

#### Acceptance Criteria

1. WHEN một Sync_Client gửi `POST /api/v1/sync/changes` với `cursor` trong body, THE LaraNAS SHALL trả về danh sách file và thư mục đã tạo, sửa, đổi tên, di chuyển hoặc xóa sau cursor, kèm cursor mới.
2. IF `cursor` không hợp lệ hoặc đã bị dọn khỏi nhật ký thay đổi, THEN THE LaraNAS SHALL trả HTTP 410 để Sync_Client thực hiện đồng bộ đầy đủ.
3. WHEN Sync_Client tải lên file có cùng đường dẫn và Content_Hash khác với bản trên máy chủ sau lần đồng bộ trước, THE LaraNAS SHALL lưu bản của Sync_Client thành file riêng có hậu tố `(conflict <tên thiết bị> <ngày>)` và giữ nguyên bản trên máy chủ.
4. WHEN Admin gửi `POST /api/v1/admin/backups/create`, THE LaraNAS SHALL tạo Backup_Archive gồm bản dump cơ sở dữ liệu và nội dung file của mọi Storage_Disk, chạy qua hàng đợi.
5. WHERE biến môi trường `BACKUP_SCHEDULE` có biểu thức cron hợp lệ, THE LaraNAS SHALL tạo Backup_Archive theo lịch đó và giữ tối đa `BACKUP_KEEP` bản gần nhất.
6. WHERE `BACKUP_TARGET_DISK_ID` chỉ tới một Storage_Disk, THE LaraNAS SHALL ghi Backup_Archive lên disk đó.
7. WHEN Admin gửi `POST /api/v1/admin/backups/restore` với `id` trong body, THE LaraNAS SHALL yêu cầu trường `confirm` bằng chuỗi `RESTORE` và SHALL tạo Backup_Archive an toàn của trạng thái hiện tại trước khi ghi đè.
8. IF Backup_Archive không vượt qua kiểm tra checksum, THEN THE LaraNAS SHALL từ chối khôi phục với HTTP 400.

### Requirement 10: ZIP phía server và loại bỏ trùng lặp

**User Story:** Là người dùng, tôi muốn tải nhiều file thành một ZIP và không tốn dung lượng cho file trùng nội dung, để tiết kiệm băng thông và đĩa.

#### Acceptance Criteria

1. WHEN người dùng có vai trò Member, Manager hoặc Admin gửi `POST /api/v1/files/zip` với danh sách file và thư mục có quyền đọc, THE LaraNAS SHALL trả về luồng ZIP được tạo phía server mà không ghi toàn bộ ZIP ra đĩa.
2. IF danh sách của `POST /api/v1/files/zip` chứa mục người dùng không có quyền đọc, THEN THE LaraNAS SHALL trả HTTP 403 và không trả byte ZIP nào.
3. IF tổng kích thước yêu cầu vượt `ZIP_MAX_SIZE_MB`, THEN THE LaraNAS SHALL trả HTTP 413.
4. THE LaraNAS SHALL thêm cột `files.content_hash` cho phép null bằng migration mới và SHALL tính Content_Hash cho mọi file mới tải lên.
5. WHEN Admin gửi `POST /api/v1/admin/dedup/scan`, THE LaraNAS SHALL tính Content_Hash cho các file chưa có giá trị, chạy qua hàng đợi.
6. WHEN Admin hoặc Manager gửi `POST /api/v1/admin/dedup/report`, THE LaraNAS SHALL trả về các nhóm file có cùng Content_Hash và cùng Storage_Disk, kèm số byte có thể tiết kiệm.
7. WHERE tính năng dedup được bật bằng `DEDUP_ENABLED`, THE LaraNAS SHALL dùng chung một đối tượng lưu trữ cho các file có cùng Content_Hash trên cùng Storage_Disk và SHALL chỉ xóa đối tượng khi file cuối cùng tham chiếu tới nó bị xóa vĩnh viễn.

### Requirement 11: Thông báo

**User Story:** Là người dùng, tôi muốn nhận thông báo realtime và qua email, để biết khi có chia sẻ, bình luận hay sự cố.

#### Acceptance Criteria

1. THE LaraNAS SHALL lưu thông báo trong bảng `notifications` gồm `user_id`, `type`, `data` (JSON), `read_at` và `created_at`.
2. WHEN một file hoặc thư mục được chia sẻ cho người dùng, hoặc người dùng được nhắc tên (`@username`) trong bình luận, THE Notification_Center SHALL tạo thông báo cho người dùng đó.
3. WHEN Notification_Center tạo một thông báo, THE Notification_Center SHALL đẩy thông báo tới trình duyệt đang mở của người dùng qua kênh realtime trong 2 giây.
4. WHERE người dùng bật email cho một loại thông báo, THE Notification_Center SHALL gửi email tương ứng qua hàng đợi thư hiện có.
5. WHEN người dùng gửi `POST /api/v1/notifications/list`, THE LaraNAS SHALL trả về thông báo của chính người dùng, mới nhất trước, có phân trang.
6. WHEN người dùng gửi `POST /api/v1/notifications/read` với `id` trong body, THE LaraNAS SHALL đặt `read_at` cho thông báo thuộc về người dùng đó.
7. IF người dùng gửi `POST /api/v1/notifications/read` cho thông báo của người khác, THEN THE LaraNAS SHALL trả HTTP 404.

### Requirement 12: Tag, Album và khóa file

**User Story:** Là người dùng, tôi muốn gắn tag, gom ảnh vào album và khóa file đang sửa, để tổ chức file và tránh ghi đè lẫn nhau.

#### Acceptance Criteria

1. WHEN người dùng gán một Tag cho file hoặc thư mục có quyền sửa, THE LaraNAS SHALL lưu liên kết trong bảng `taggables` và trả về Tag đã gán.
2. WHEN người dùng lọc theo Tag, THE LaraNAS SHALL trả về các file và thư mục người dùng có quyền đọc và đã được gán Tag đó.
3. THE LaraNAS SHALL giới hạn tên Tag tối đa 50 ký tự và giữ tên Tag duy nhất theo từng người dùng, không phân biệt hoa thường.
4. WHEN người dùng tạo Album và thêm file ảnh hoặc video có quyền đọc, THE LaraNAS SHALL lưu liên kết mà không sao chép nội dung file.
5. IF file trong Album bị xóa vĩnh viễn, THEN THE LaraNAS SHALL gỡ file đó khỏi mọi Album.
6. WHEN người dùng có quyền sửa gửi `POST /api/v1/file/lock` với `id` trong body, THE LaraNAS SHALL tạo File_Lock với thời hạn mặc định 30 phút.
7. WHILE một File_Lock còn hiệu lực, THE LaraNAS SHALL từ chối ghi đè, đổi tên, di chuyển và xóa file đó của người dùng khác bằng HTTP 423.
8. WHEN thời hạn của File_Lock kết thúc hoặc người giữ khóa gửi `POST /api/v1/file/unlock` với `id` trong body, THE LaraNAS SHALL giải phóng khóa.
9. WHEN Admin hoặc Manager có quyền sửa file gửi `POST /api/v1/file/unlock` cho khóa của người khác, THE LaraNAS SHALL giải phóng khóa và ghi activity log.

### Requirement 13: Củng cố Share_Link và trải nghiệm giao diện

**User Story:** Là người dùng, tôi muốn liên kết chia sẻ có mật khẩu an toàn và giao diện dùng được như ứng dụng, để chia sẻ yên tâm trên mọi thiết bị.

#### Acceptance Criteria

1. THE LaraNAS SHALL lưu mật khẩu của Share_Link ở dạng băm bcrypt hoặc argon2.
2. IF có 5 lần nhập sai mật khẩu Share_Link từ cùng một địa chỉ IP trong 10 phút, THEN THE LaraNAS SHALL trả HTTP 429 với tiêu đề `Retry-After` cho các lần thử tiếp theo trong 10 phút.
3. WHERE Share_Link có giới hạn lượt tải `max_downloads`, THE LaraNAS SHALL từ chối lượt tải thứ `max_downloads + 1` với HTTP 410.
4. THE Browser_Shell SHALL cung cấp tệp `manifest.webmanifest` và service worker để cài đặt như PWA và hiển thị trang ngoại tuyến khi mất mạng.
5. WHEN người dùng chọn chế độ giao diện sáng, tối hoặc theo hệ thống, THE Browser_Shell SHALL áp dụng chế độ đó cho mọi trang và lưu lựa chọn trong trình duyệt.
6. THE Browser_Shell SHALL lấy mọi chuỗi giao diện từ tệp ngôn ngữ và SHALL hỗ trợ tiếng Việt và tiếng Anh.
7. WHEN người dùng đổi ngôn ngữ, THE Browser_Shell SHALL hiển thị lại giao diện bằng ngôn ngữ đã chọn mà không cần tải lại trang đầy đủ.
8. WHERE người dùng chưa chọn ngôn ngữ, THE Browser_Shell SHALL dùng tiếng Việt.

### Requirement 14: Xác thực hai yếu tố, SSO và chống lạm dụng

**User Story:** Là Admin, tôi muốn bật 2FA, đăng nhập một lần và giới hạn tốc độ, để tài khoản và hệ thống an toàn hơn.

#### Acceptance Criteria

1. WHEN người dùng hoàn tất thiết lập TOTP bằng một mã hợp lệ, THE LaraNAS SHALL bật 2FA cho tài khoản và hiển thị 10 mã khôi phục dùng một lần một lần duy nhất.
2. WHILE 2FA của tài khoản đang bật, THE LaraNAS SHALL yêu cầu mã TOTP hoặc mã khôi phục sau bước nhập mật khẩu và chỉ phát JWT_Auth token pair sau khi mã hợp lệ.
3. IF mã TOTP hoặc mã khôi phục không hợp lệ, THEN THE LaraNAS SHALL trả HTTP 401 và không phát token.
4. THE LaraNAS SHALL lưu bí mật TOTP ở dạng mã hóa bằng khóa dẫn xuất từ `APP_KEY` và lưu mã khôi phục ở dạng băm.
5. WHERE SSO OIDC được cấu hình bằng `OIDC_ISSUER`, `OIDC_CLIENT_ID` và `OIDC_CLIENT_SECRET`, THE LaraNAS SHALL cho phép đăng nhập qua nhà cung cấp OIDC và phát JWT_Auth token pair hiện có.
6. WHEN người dùng đăng nhập lần đầu qua OIDC với email chưa tồn tại, THE LaraNAS SHALL tạo tài khoản mới với vai trò Member.
7. THE LaraNAS SHALL áp dụng rate limiting cho `login`, `register`, `refresh` và các route tải lên, với ngưỡng cấu hình bằng biến môi trường.
8. IF số yêu cầu vượt ngưỡng rate limiting, THEN THE LaraNAS SHALL trả HTTP 429 kèm tiêu đề `Retry-After` theo định dạng envelope `{success:false, message}`.
9. WHEN một lần đăng nhập thành công xuất phát từ địa chỉ IP hoặc User-Agent chưa từng xuất hiện trong lịch sử đăng nhập của người dùng, THE Notification_Center SHALL gửi thông báo cho chính người dùng đó.
10. WHEN có 10 lần đăng nhập thất bại liên tiếp vào cùng một tài khoản trong 15 phút, THE LaraNAS SHALL khóa đăng nhập tài khoản đó 15 phút và ghi activity log.
11. WHEN người dùng bật 2FA, THE LaraNAS SHALL giữ nguyên hiệu lực của JWT_Auth access token đã phát trước đó cho tới khi hết hạn.

### Requirement 15: Metrics và health check

**User Story:** Là người vận hành, tôi muốn có metrics và health check, để giám sát LaraNAS bằng Prometheus hoặc Docker.

#### Acceptance Criteria

1. WHEN một client gửi `GET /health`, THE Health_Endpoint SHALL trả HTTP 200 với JSON gồm trạng thái của cơ sở dữ liệu, hàng đợi và từng Storage_Disk khi mọi thành phần bắt buộc đều hoạt động.
2. IF cơ sở dữ liệu không truy vấn được hoặc Default_Disk có Disk_Health bằng `offline`, THEN THE Health_Endpoint SHALL trả HTTP 503.
3. THE Health_Endpoint SHALL không yêu cầu xác thực và SHALL không trả thông tin bí mật hoặc đường dẫn máy chủ.
4. WHEN một client gửi `GET /metrics` với token đúng trong tiêu đề `Authorization`, THE Metrics_Endpoint SHALL trả số liệu Prometheus gồm số yêu cầu theo mã trạng thái, độ trễ yêu cầu, độ dài hàng đợi, `used` và `free` của từng Storage_Disk và số Disk_Migration_Job đang chạy.
5. IF yêu cầu tới `/metrics` thiếu token hoặc token sai, THEN THE Metrics_Endpoint SHALL trả HTTP 401.
6. WHERE biến môi trường `METRICS_TOKEN` chưa được đặt, THE LaraNAS SHALL không đăng ký route `/metrics`.

### Requirement 16: Tương thích ngược, kiểm thử và phạm vi giai đoạn đặc tả

**User Story:** Là chủ dự án, tôi muốn các đề xuất không phá vỡ hệ thống hiện có và chỉ ở mức tài liệu trước khi duyệt, để triển khai theo giai đoạn an toàn.

#### Acceptance Criteria

1. THE LaraNAS SHALL chỉ thêm bảng, cột và migration mới theo kiểu chỉ tiến (forward-only) và SHALL không sửa hoặc xóa migration đã có, với một ngoại lệ duy nhất được ghi rõ: tệp `laranas/database/migrations/2024_07_18_205049_create_permission_tables.rs` được phép sửa phần thân để gọi `spatie_permission::schema::migrate(tx)` theo Requirement 21 (tiêu chí 32 đến 41). Ngoại lệ này không áp dụng cho bất kỳ migration nào khác; WHEN ngoại lệ được dùng, THE LaraNAS SHALL ghi lý do và các hệ quả vào `laranas/docs/laranas-compatibility-report.md` và `design.md`, và tên tệp migration SHALL giữ nguyên để cơ sở dữ liệu hiện có không chạy lại migration này.
2. THE LaraNAS SHALL giữ nguyên hợp đồng và mã trạng thái của mọi route `/api/v1/*` hiện có, cơ chế JWT_Auth hai token, CSRF và dữ liệu `files`, `folders`, `users`, roles và permissions.
3. WHEN `cargo test` chạy sau mỗi nhóm tính năng được triển khai, THE LaraNAS SHALL vượt qua mọi test hiện có của spec `laranas-drive-parity`.
4. THE LaraNAS SHALL có test tính năng (`#[laravel::test]`) cho mỗi route mới, gồm các trường hợp kiểm tra Permission_Matrix: với mỗi route dưới `/api/v1/admin/*`, vai trò không đủ quyền nhận HTTP 403.
5. THE LaraNAS SHALL có test cho Disk_Migration_Job với disk `local` làm nguồn và đích, kiểm tra Content_Hash khớp và `files.disk_id` được cập nhật.
6. WHEN `cargo clippy --all-targets` và `bun run types:check` chạy, THE LaraNAS SHALL không có cảnh báo hoặc lỗi.
7. THE LaraNAS SHALL triển khai các nhóm theo thứ tự ưu tiên: Requirement 17 (mô hình vai trò, là nền cho các nhóm sau), sau đó Requirement 21 (thay Permission_Service bằng Permission_Library, đặt ngay sau Requirement 17 vì Requirement 17, 18 và 19 dựa trên role và permission), sau đó Requirement 1 đến 7 (quản lý ổ đĩa), sau đó Requirement 19 (gán thư mục trên ổ đĩa cho người dùng, kèm quyền và hạn mức, phụ thuộc Requirement 1, 4, 17, 18 và 21), sau đó Requirement 20 (lưu file upload qua Medialibrary, phụ thuộc Requirement 1, 4, 7 và 19 vì dùng Disk_Registry và `disk_id`, và phải hoàn tất trước Requirement 8, 9 và 10 vì các nhóm này ghi và đọc nội dung file), sau đó Requirement 14 và 15 (bảo mật và vận hành), sau đó Requirement 8 đến 13. Requirement 21 chặn Requirement 19 và mọi mã phân quyền mới viết sau Requirement 17.
8. WHEN giai đoạn đặc tả này kết thúc, THE spec folder `.kiro/specs/laranas-feature-proposals` SHALL chứa `requirements.md` và `.config.kiro`, và các tài liệu thiết kế và nhiệm vụ SHALL chỉ được viết sau khi người dùng duyệt.

### Requirement 17: Mô hình vai trò Member, Manager và Admin

**User Story:** Là Admin, tôi muốn phân người dùng thành Thành viên, Quản lý và Admin, để mỗi nhóm chỉ thấy và làm những việc phù hợp với trách nhiệm của mình.

#### Acceptance Criteria

1. THE LaraNAS SHALL biểu diễn ba Vai_Trò_Toàn_Cục bằng role `admin` hiện có, role `manager` mới và trạng thái không có cả hai role đó cho Member, dùng bảng role/permission hiện có và KHÔNG thêm cột `role` hoặc `is_admin` vào bảng `users`.
2. WHEN migration hoặc lệnh seed của tính năng này chạy, THE LaraNAS SHALL tạo role `manager` bằng `permissions::ensure_role("manager")` nếu chưa có và giữ nguyên mọi dòng của bảng `users`, role và gán role hiện có.
3. THE LaraNAS SHALL coi mọi người dùng hiện có không có role `admin` là Member và coi mọi người dùng hiện có có role `admin` là Admin, không cần thao tác dữ liệu thủ công.
4. WHEN Admin gửi `POST /api/v1/admin/users/set-role` với `user_id` và `role` thuộc `member`, `manager` hoặc `admin`, THE LaraNAS SHALL đặt Vai_Trò_Toàn_Cục của người dùng đó thành giá trị yêu cầu và ghi một dòng activity log gồm người thực hiện, người bị đổi, vai trò cũ và vai trò mới.
5. IF một người dùng không phải Admin gửi `POST /api/v1/admin/users/set-role`, THEN THE LaraNAS SHALL trả HTTP 403 và không đổi vai trò nào.
6. IF yêu cầu `set-role` làm số Admin còn lại bằng 0, THEN THE LaraNAS SHALL từ chối với HTTP 400 và thông báo tiếng Việt.
7. IF Admin gửi `set-role` với `role` ngoài `member`, `manager`, `admin`, THEN THE LaraNAS SHALL từ chối với HTTP 400.
8. WHEN Admin đổi một người dùng từ `manager` về `member`, THE LaraNAS SHALL gỡ role `manager` và giữ nguyên mọi Folder_Role của người dùng đó.
9. THE LaraNAS SHALL giữ nguyên hành vi hiện có của `require_admin`, `has_role("admin")` và các handler đã có (`list_users`, `edit_user`, `delete_user`, `audit_log`, dashboard).
10. THE LaraNAS SHALL cung cấp middleware `require_manager_or_admin` thỏa khi người dùng là Manager hoặc Admin, dùng cho các route đọc dành cho Manager, và SHALL cung cấp Role_Policy làm điểm kiểm tra duy nhất cho các handler của tính năng mới.
11. WHEN người dùng đăng nhập hoặc làm mới token, THE LaraNAS SHALL trả Vai_Trò_Toàn_Cục hiện tại trong phản hồi `/api/v1/auth/*` hiện có dưới trường mới `role`, và SHALL giữ nguyên mọi trường hiện có của phản hồi.
12. WHEN Admin đổi vai trò của một người dùng, THE LaraNAS SHALL áp dụng vai trò mới ở yêu cầu kế tiếp của người dùng đó mà không cần đăng nhập lại, vì vai trò được đọc từ cơ sở dữ liệu ở mỗi yêu cầu.
13. THE Browser_Shell SHALL ẩn các mục điều hướng và nút hành động mà Vai_Trò_Toàn_Cục hiện tại không được phép dùng theo Permission_Matrix, và SHALL tiếp tục dựa vào kiểm tra phía máy chủ làm cơ sở bảo mật.
14. WHEN Admin mở trang quản lý người dùng, THE Browser_Shell SHALL hiển thị cột Vai_Trò_Toàn_Cục và điều khiển đổi vai trò cho từng người dùng.
15. THE Manager SHALL chỉ có quyền ngoài Permission_Matrix thông qua Folder_Role mà Admin hoặc Folder_Role `admin` của thư mục cấp cho Manager; role `manager` KHÔNG tự cấp quyền đọc hoặc sửa file của người khác.

### Requirement 18: Ma trận quyền theo vai trò cho mọi tính năng

**User Story:** Là Admin, tôi muốn có một ma trận quyền rõ ràng cho từng tính năng mới, để biết Thành viên, Quản lý và Admin được làm gì và máy chủ áp dụng đúng như vậy.

#### Permission_Matrix

Ký hiệu: **Đầy đủ** = mọi thao tác; **Đọc** = chỉ xem; **Phạm vi** = chỉ trong phạm vi nêu ở cột; **Không** = HTTP 403. Mọi quyền của Member và Manager trên file, thư mục vẫn bị giới hạn thêm bởi Folder_Role và Permission_Service hiện có.

| Tính năng | Member | Manager | Admin |
|---|---|---|---|
| Danh sách và cấu hình Storage_Disk (Req 1) | Không | Đọc, không thấy `config` | Đầy đủ |
| Chi tiết, bật, tắt Storage_Disk (Req 1.12, 1.13) | Không | Chi tiết: Đọc, không thấy `config`. Bật, tắt: Không | Đầy đủ |
| Tạo, thu hồi Disk_Assignment, đổi `subpath` hoặc disk (Req 19) | Không | Phạm vi: chỉ trên thư mục thuộc Manager_Scope; Không cho disk, `subpath` ngoài phạm vi đó | Đầy đủ |
| Cấp, đổi, gỡ Folder_Role trên Assigned_Folder (Req 19) | Không (trừ khi giữ Folder_Role `admin` trên thư mục đó) | Phạm vi: chỉ trên Disk_Assignment thuộc Manager_Scope | Đầy đủ |
| Đặt Assignment_Quota (Req 19) | Không | Phạm vi: chỉ trên Disk_Assignment thuộc Manager_Scope, không vượt trần `DISK_ASSIGNMENT_MANAGER_MAX_QUOTA_GB` | Đầy đủ |
| Xem Disk_Assignment và mức dùng (Req 19) | Đọc, chỉ Disk_Assignment của mình hoặc được cấp Folder_Role | Đọc mọi Disk_Assignment, không thấy `config`, `mount_path` | Đầy đủ |
| Dung lượng, Disk_Health, SMART (Req 2, 3) | Chỉ dung lượng của chính mình (quota hiện có) | Đọc mọi disk | Đầy đủ |
| Đặt disk mặc định, sửa, xóa, rescan (Req 1, 4, 6) | Không | Không | Đầy đủ |
| Placement_Rule (Req 4) | Không | Đầy đủ cho Shared_Drive trong Manager_Scope; Không cho phạm vi khác | Đầy đủ |
| Disk_Migration_Job (Req 5) | Không | Đọc tiến trình | Đầy đủ |
| Thông báo cá nhân (Req 11) | Đầy đủ cho thông báo của mình | Như Member, cộng cảnh báo disk | Như Manager |
| Tag cá nhân (Req 12) | Đầy đủ trên mục có quyền sửa | Như Member | Như Member |
| Album cá nhân (Req 12) | Đầy đủ trên mục có quyền đọc | Như Member | Như Member |
| File_Lock (Req 12) | Khóa và mở khóa khóa của mình | Thêm: mở khóa của người khác trên mục có quyền sửa | Mở mọi khóa |
| Share_Link hardening (Req 13) | Cấu hình mật khẩu, `max_downloads` cho link của mình | Như Member, cộng quản lý link trên Shared_Drive trong Manager_Scope | Mọi link |
| WebDAV, S3 app password (Req 8) | Tạo và thu hồi của mình | Như Member | Như Member, cộng thu hồi của người khác, bật tắt tính năng bằng môi trường |
| Đồng bộ (Req 9.1 đến 9.3) | Đầy đủ cho dữ liệu của mình | Như Member | Như Member |
| Backup và restore (Req 9.4 đến 9.8) | Không | Đọc danh sách và trạng thái | Đầy đủ |
| ZIP phía server (Req 10.1 đến 10.3) | Đầy đủ trên mục có quyền đọc | Như Member | Như Member |
| Dedup scan (Req 10.5) và báo cáo (Req 10.6) | Không | Chỉ báo cáo | Đầy đủ |
| 2FA cá nhân (Req 14) | Đầy đủ cho tài khoản mình | Như Member | Như Member |
| Chính sách bắt buộc 2FA, cấu hình SSO, ngưỡng rate limit (Req 14) | Không | Không | Đầy đủ |
| Cảnh báo đăng nhập bất thường, khóa tài khoản (Req 14.9, 14.10) | Nhận thông báo của mình | Nhận thông báo của mình | Nhận của mình, cộng mở khóa tài khoản người khác |
| `/health` (Req 15) | Công khai, không đường dẫn máy chủ | Như Member | Như Member |
| `/metrics` (Req 15) | Không | Không | Chỉ qua `METRICS_TOKEN` |
| Đổi vai trò người dùng (Req 17) | Không | Không | Đầy đủ |
| Tải lên, tải xuống, xem file qua Media_Storage (Req 20) | Như quyền file hiện có theo Folder_Role, không đổi | Như Member | Như Member, cộng vượt kiểm tra quyền thư mục như hiện có |
| Chạy, xem tiến trình Media_Backfill_Job, bật Media_Flag, tạo lại conversion (Req 20) | Không | Xem tiến trình: Đọc, không thấy đường dẫn máy chủ | Đầy đủ |
| Thay Permission_Service bằng `spatie-laravel-permission` (Req 21) | Không áp dụng | Không áp dụng | Không áp dụng (thay đổi nội bộ, không thêm hoặc đổi route; quyền của mọi dòng khác trong bảng giữ nguyên) |

#### Acceptance Criteria

1. THE LaraNAS SHALL áp dụng Permission_Matrix ở phía máy chủ cho mọi route mới của các Requirement 1 đến 15, độc lập với việc Browser_Shell ẩn hoặc hiện điều khiển.
2. IF vai trò của người gọi không được phép thực hiện hành động theo Permission_Matrix, THEN THE LaraNAS SHALL trả HTTP 403 theo envelope `{success:false, message}` với thông báo tiếng Việt `Bạn không có quyền thực hiện hành động này.`.
3. WHILE người gọi là Manager, THE LaraNAS SHALL che `config` của Storage_Disk, gồm `mount_path`, `bucket`, `endpoint`, `access_key` và `secret_key`, trong mọi phản hồi.
4. WHEN Manager gửi `POST /api/v1/admin/disks/list`, `usage` hoặc `migrations/show`, THE LaraNAS SHALL trả dữ liệu đọc của mọi Storage_Disk.
5. WHEN Manager gửi bất kỳ route ghi nào của quản lý ổ đĩa ngoài Placement_Rule theo tiêu chí 12 và 13 của Requirement 4 và ngoài Disk_Assignment thuộc Manager_Scope theo Requirement 19, THE LaraNAS SHALL trả HTTP 403.
6. WHEN Member gửi bất kỳ route nào dưới `/api/v1/admin/disks`, `/api/v1/admin/backups` hoặc `/api/v1/admin/dedup`, THE LaraNAS SHALL trả HTTP 403.
7. WHEN Manager gửi `POST /api/v1/admin/backups/list` hoặc `POST /api/v1/admin/backups/show`, THE LaraNAS SHALL trả danh sách và trạng thái bản sao lưu mà không kèm đường dẫn máy chủ hoặc khóa mã hóa.
8. WHEN Manager gửi `POST /api/v1/admin/backups/create` hoặc `restore`, THE LaraNAS SHALL trả HTTP 403.
9. WHEN Manager mở khóa của người khác bằng `POST /api/v1/file/unlock`, THE LaraNAS SHALL kiểm tra Manager có quyền `update` trên file theo Permission_Service và ghi activity log.
10. WHEN Manager quản lý Share_Link của Shared_Drive, THE LaraNAS SHALL kiểm tra Shared_Drive đó thuộc Manager_Scope.
11. WHERE vai trò của người gọi là Admin, THE LaraNAS SHALL cho phép mọi hành động trong Permission_Matrix và giữ nguyên hành vi vượt kiểm tra quyền thư mục hiện có.
12. THE LaraNAS SHALL ghi activity log cho mọi hành động quản trị do Manager thực hiện, gồm Placement_Rule và mở khóa file, với người thực hiện và vai trò của họ.
13. THE LaraNAS SHALL có test cho từng ô "Không" và từng ô giới hạn "Phạm vi" của Permission_Matrix, kiểm tra HTTP 403 cho vai trò bị cấm và HTTP 200 cho vai trò được phép.
14. THE LaraNAS SHALL có test kiểm tra tương thích ngược: người dùng và Admin tồn tại trước migration giữ nguyên quyền khi chạy lại bộ test của spec `laranas-drive-parity`.
15. IF một Manager mất Folder_Role `admin` trên một Shared_Drive, THEN THE LaraNAS SHALL loại Shared_Drive đó khỏi Manager_Scope ở yêu cầu kế tiếp và giữ nguyên các Placement_Rule và Disk_Assignment đã tạo.
16. WHEN Manager gửi `POST /api/v1/admin/disks/show`, THE LaraNAS SHALL trả dữ liệu đọc đã che `config` theo tiêu chí 3, và WHEN Manager gửi `enable` hoặc `disable`, THE LaraNAS SHALL trả HTTP 403.
17. WHEN Manager gửi route ghi của Disk_Assignment cho thư mục ngoài Manager_Scope theo định nghĩa ở Requirement 19, THE LaraNAS SHALL trả HTTP 403, và WHEN Member gửi bất kỳ route ghi nào của Disk_Assignment, THE LaraNAS SHALL trả HTTP 403.

### Requirement 19: Gán thư mục trên ổ đĩa cho người dùng, cấp quyền và đặt hạn mức

**User Story:** Là Admin, tôi muốn gán một thư mục nằm trên một ổ đĩa cho từng người dùng, cấp quyền trên thư mục đó và đặt hạn mức dung lượng riêng, để mỗi người có vùng lưu trữ rõ ràng trên đúng ổ đĩa và không dùng quá phần được cấp.

#### Acceptance Criteria

**Mô hình dữ liệu và route**

1. THE LaraNAS SHALL lưu Disk_Assignment trong bảng `disk_assignments` do migration mới tạo, với các cột nêu ở Glossary, ràng buộc khóa ngoại tới `storage_disks.id`, `users.id` và `folders.id`, và KHÔNG sửa bảng `users`, `folders`, `files` hoặc bảng quota hiện có ngoài các cột đã nêu ở Requirement 4.
2. THE LaraNAS SHALL cung cấp các route sau, đều dùng phương thức `POST` với định danh trong body JSON và envelope `{success, message?, data?}`: `/api/v1/admin/disks/assignments/list`, `show`, `create`, `update`, `reassign`, `revoke`, `quota`, `permissions/list`, `permissions/set`, `permissions/remove`, và `/api/v1/disk-assignments/mine` cho Member.
3. WHEN migration của Requirement 19 chạy trên cơ sở dữ liệu đã có dữ liệu, THE LaraNAS SHALL không tạo Disk_Assignment nào, giữ nguyên mọi dòng của `files`, `folders`, `users` và quota, và SHALL hoàn tất không lỗi trên SQLite rỗng và PostgreSQL có dữ liệu.

**Gán thư mục (Disk_Assignment)**

4. WHEN Admin gửi `POST /api/v1/admin/disks/assignments/create` với `disk_id`, `user_id`, `name`, `subpath` tùy chọn, `quota_bytes` tùy chọn và `role` (`admin`, `editor` hoặc `viewer`, mặc định `editor`), THE LaraNAS SHALL tạo một Assigned_Folder mới làm thư mục gốc trên Storage_Disk đó, tạo Disk_Assignment `active`, cấp cho Assigned_User Folder_Role tương ứng và trả về HTTP 200.
5. WHERE yêu cầu tạo có `folder_id` của một thư mục đã tồn tại thay cho `name`, THE LaraNAS SHALL gán thư mục đó làm Assigned_Folder mà không sao chép hay di chuyển nội dung, và SHALL từ chối với HTTP 409 nếu thư mục đó hoặc một thư mục tổ tiên hay con cháu của nó đã thuộc một Disk_Assignment `active`.
6. IF `disk_id` chỉ tới Storage_Disk có `is_enabled` bằng false, `read_only` bằng true hoặc Disk_Health bằng `offline`, THEN THE LaraNAS SHALL từ chối tạo Disk_Assignment với HTTP 503 và thông báo tiếng Việt.
7. IF `user_id` không tồn tại hoặc tài khoản bị khóa, THEN THE LaraNAS SHALL từ chối với HTTP 422 và nêu lý do trong `data.errors`.
8. IF `subpath` là đường dẫn tuyệt đối, chứa thành phần `..`, ký tự điều khiển hoặc dài hơn 255 ký tự, hoặc (với disk `local`) sau khi chuẩn hóa trỏ qua liên kết tượng trưng ra ngoài Mount_Path, THEN THE LaraNAS SHALL từ chối với HTTP 400 và thông báo tiếng Việt nêu lý do.
9. IF một Disk_Assignment `active` khác trên cùng Storage_Disk có `subpath` chuẩn hóa trùng, là tổ tiên hoặc là con cháu của `subpath` mới, THEN THE LaraNAS SHALL từ chối với HTTP 409 và nêu `id` của Disk_Assignment xung đột.
10. WHEN `subpath` hợp lệ và thư mục tương ứng chưa tồn tại trên Storage_Disk loại `local`, THE LaraNAS SHALL tạo thư mục đó trong Mount_Path, và WHEN Storage_Disk loại `s3`, THE LaraNAS SHALL dùng `subpath` làm tiền tố đối tượng mà không tạo đối tượng nào.
11. THE LaraNAS SHALL giữ nguyên định dạng `files.path` hiện có cho file cũ và SHALL lưu file mới của cây Disk_Assignment cùng `files.disk_id` bằng `disk_id` của Disk_Assignment, theo tiêu chí 14 của Requirement 4.
12. WHEN Admin gửi `update` với `id` trong body để đổi `name`, THE LaraNAS SHALL cập nhật tên Assigned_Folder, và IF yêu cầu đổi `disk_id` hoặc `subpath` của Disk_Assignment đang có ít nhất một file, THEN THE LaraNAS SHALL từ chối với HTTP 400 và hướng dẫn dùng Disk_Migration_Job.
13. WHEN Admin hoặc Manager gửi `list` hoặc `show`, THE LaraNAS SHALL trả về `id`, `disk` (`id`, `name`), `user`, `folder`, `subpath`, `role`, `quota_bytes`, `used_bytes`, `status`, và SHALL che `mount_path` và `config` đối với Manager.
14. WHEN Member gửi `POST /api/v1/disk-assignments/mine`, THE LaraNAS SHALL trả về chỉ các Disk_Assignment `active` của chính người đó hoặc có Folder_Role của người đó trên Assigned_Folder, gồm tên disk, tên thư mục, Folder_Role, `quota_bytes` và `used_bytes`, và SHALL không trả `mount_path`, `config` hoặc dữ liệu của người khác.

**Phân quyền trên thư mục đã gán**

15. THE LaraNAS SHALL dùng cơ chế Folder_Role `Folder.{id}.admin|editor|viewer` cùng các quyền `Folder.{id}.create|read|update|delete` hiện có làm cơ chế duy nhất cấp quyền trên Assigned_Folder, và KHÔNG tạo hệ thống quyền thứ hai.
16. WHEN Admin hoặc Manager trong Manager_Scope gửi `permissions/set` với `assignment_id`, `user_id` và `role`, THE LaraNAS SHALL cấp hoặc đổi Folder_Role của người dùng đó trên Assigned_Folder qua Permission_Service và ghi activity log.
17. WHEN Admin hoặc Manager trong Manager_Scope gửi `permissions/remove` với `assignment_id` và `user_id`, THE LaraNAS SHALL gỡ Folder_Role của người dùng đó khỏi Assigned_Folder và giữ nguyên mọi file.
18. IF `permissions/remove` hoặc `permissions/set` làm Assigned_Folder không còn người giữ Folder_Role `admin` nào và Assigned_User không còn Folder_Role `admin`, THEN THE LaraNAS SHALL vẫn chấp nhận yêu cầu vì Admin luôn vượt kiểm tra quyền thư mục, và SHALL ghi chú trong activity log rằng thư mục chỉ còn Admin truy cập được.
19. WHILE vai trò Vai_Trò_Toàn_Cục của người gọi là Member, THE LaraNAS SHALL chỉ cho phép Member xem Disk_Assignment của mình và SHALL áp dụng Folder_Role của Member để quyết định thao tác file và thư mục trong Assigned_Folder, không cho Member đổi quota, `subpath`, disk hoặc Folder_Role của người khác trừ khi Member giữ Folder_Role `admin` trên Assigned_Folder và chỉ cho thao tác `permissions/*` của chính thư mục đó.
20. WHILE vai trò của người gọi là Manager, THE LaraNAS SHALL chỉ cho phép ghi Disk_Assignment nằm trong Manager_Scope và SHALL trả HTTP 403 cho thao tác ngoài Manager_Scope; role `manager` không tự cấp quyền đọc hoặc sửa file trong Assigned_Folder, theo tiêu chí 15 của Requirement 17.

**Hạn mức theo Disk_Assignment**

21. THE LaraNAS SHALL giữ nguyên bảng quota theo người dùng và hành vi của Requirement 8 trong spec `laranas-drive-parity`, và SHALL mở rộng Quota_Service để tính thêm Assignment_Quota.
22. WHEN Admin hoặc Manager trong Manager_Scope gửi `POST /api/v1/admin/disks/assignments/quota` với `id` và `quota_bytes` là số nguyên không âm hoặc null, THE LaraNAS SHALL lưu Assignment_Quota, và null nghĩa là không giới hạn theo Disk_Assignment.
23. IF `quota_bytes` là số âm, không phải số nguyên hoặc lớn hơn 2^53, THEN THE LaraNAS SHALL từ chối với HTTP 422.
24. WHERE vai trò người gọi là Manager, THE LaraNAS SHALL từ chối với HTTP 403 giá trị `quota_bytes` lớn hơn `DISK_ASSIGNMENT_MANAGER_MAX_QUOTA_GB` (đổi sang byte) hoặc bằng null.
25. WHEN một file, File_Version hoặc mục thùng rác được tạo hoặc xóa vĩnh viễn trong cây Disk_Assignment, THE Quota_Service SHALL cập nhật `used_bytes` của Disk_Assignment và used bytes của chủ file trong cùng một giao dịch cơ sở dữ liệu, theo cùng quy tắc tính File_Version và file đã xóa vĩnh viễn của Requirement 8 trong spec `laranas-drive-parity`.
26. FOR ALL Disk_Assignment, `used_bytes` sau khi tính lại SHALL bằng tổng kích thước các file và File_Version trong cây của Assigned_Folder (bất biến), và WHEN Admin chạy tính lại quota, THE Quota_Service SHALL tính lại cả `used_bytes` của Disk_Assignment.
27. WHEN một lần ghi (tải lên, upload chunked, thay thế file, tạo File_Version, WebDAV `PUT`, S3 gateway `PutObject`, di chuyển hoặc sao chép vào cây) làm tăng dung lượng trong cây Disk_Assignment, THE LaraNAS SHALL kiểm tra Effective_Quota, tức là giới hạn chặt hơn giữa phần còn lại của User_Quota của người ghi và phần còn lại của Assignment_Quota, trước khi ghi nội dung.
28. IF lần ghi vượt Effective_Quota, THEN THE LaraNAS SHALL từ chối với HTTP 413 trước khi ghi nội dung và SHALL trả `used`, `quota` và `limit_source` có giá trị `user` hoặc `assignment` cho giới hạn đang bị vượt, và nếu cả hai bị vượt SHALL trả `assignment`.
29. WHERE Assignment_Quota bằng null, THE LaraNAS SHALL chỉ áp dụng User_Quota, và WHERE file nằm ngoài mọi Disk_Assignment, THE LaraNAS SHALL chỉ áp dụng User_Quota như trước.
30. WHEN Admin hoặc Manager đặt Assignment_Quota nhỏ hơn `used_bytes` hiện tại, THE LaraNAS SHALL lưu giá trị mới, KHÔNG xóa, cắt hay chuyển file nào, SHALL trả `warning` trong phản hồi nêu `used_bytes` và `quota_bytes`, và SHALL từ chối mọi lần ghi làm tăng dung lượng cho tới khi `used_bytes` không còn lớn hơn Assignment_Quota.
31. WHILE `used_bytes` lớn hơn Assignment_Quota, THE LaraNAS SHALL vẫn cho phép đọc, tải xuống, xóa, di chuyển ra ngoài cây và thay thế bằng nội dung không lớn hơn.
32. WHEN `used_bytes` đạt từ 90% Assignment_Quota trở lên, THE Notification_Center SHALL gửi thông báo cho Assigned_User và mọi Manager trong Manager_Scope, tối đa một thông báo mỗi 24 giờ cho mỗi Disk_Assignment.
33. WHEN Storage_Disk loại `local` có `free` nhỏ hơn kích thước lần ghi, THE LaraNAS SHALL từ chối lần ghi theo tiêu chí 7 của Requirement 4 dù Effective_Quota còn đủ.
34. THE Browser_Shell SHALL hiển thị cho từng Disk_Assignment một thanh dung lượng gồm `used_bytes`, Assignment_Quota và tên disk, và WHEN lần tải lên bị từ chối với `limit_source` bằng `assignment`, THE Browser_Shell SHALL nêu tên Disk_Assignment trong thông báo.

**Gán lại và thu hồi (không xóa dữ liệu)**

35. WHEN Admin hoặc Manager trong Manager_Scope gửi `POST /api/v1/admin/disks/assignments/reassign` với `id` và `new_user_id`, THE LaraNAS SHALL đổi `user_id` của Disk_Assignment, gỡ Folder_Role của Assigned_User cũ, cấp Folder_Role cho người mới theo `role` yêu cầu và giữ nguyên `folder_id`, `subpath`, `disk_id`, Assignment_Quota, mọi file và `files.user_id` của từng file.
36. WHEN Disk_Assignment được gán lại, THE Quota_Service SHALL giữ `used_bytes` của Disk_Assignment không đổi và SHALL giữ used bytes theo User_Quota của từng người theo chủ file như hiện tại.
37. WHEN Admin hoặc Manager trong Manager_Scope gửi `POST /api/v1/admin/disks/assignments/revoke` với `id` trong body, THE LaraNAS SHALL đặt `status` bằng `revoked`, gỡ mọi Folder_Role của Assigned_User trên Assigned_Folder và GIỮ NGUYÊN Assigned_Folder, mọi file, File_Version, nội dung trên Storage_Disk và Assignment_Quota.
38. WHILE Disk_Assignment có `status` bằng `revoked`, THE LaraNAS SHALL chỉ cho Admin truy cập Assigned_Folder và SHALL từ chối tạo thêm Folder_Role mới trên đó bằng HTTP 409 cho tới khi Admin gán lại bằng `reassign`.
39. THE LaraNAS SHALL không cung cấp route nào xóa Disk_Assignment hoặc xóa nội dung của Assigned_Folder như một phần của `reassign` hoặc `revoke`.
40. IF Assigned_User bị xóa tài khoản, THEN THE LaraNAS SHALL đặt mọi Disk_Assignment của người đó thành `revoked` và giữ nguyên mọi file và thư mục, theo cùng nguyên tắc giữ file khi thành viên Shared_Drive bị gỡ.
41. WHEN Admin gửi `reassign` cho Disk_Assignment đang `revoked`, THE LaraNAS SHALL đặt `status` về `active` và cấp Folder_Role cho người dùng mới.

**Nhật ký, tương thích ngược và kiểm thử**

42. WHEN `create`, `update`, `reassign`, `revoke`, `quota`, `permissions/set` hoặc `permissions/remove` thành công hoặc bị từ chối do thiếu quyền hoặc vi phạm ràng buộc, THE LaraNAS SHALL ghi activity log gồm người thực hiện, Vai_Trò_Toàn_Cục, `assignment_id`, `disk_id`, người dùng bị ảnh hưởng, giá trị cũ và mới của Folder_Role, `subpath` hoặc `quota_bytes`.
43. THE LaraNAS SHALL giữ nguyên hợp đồng và mã trạng thái của các route `/api/v1/file/*`, `/api/v1/folder/*` và quota hiện có; file và thư mục không thuộc Disk_Assignment SHALL có hành vi như trước khi có tính năng này.
44. THE LaraNAS SHALL có test (`#[laravel::test]`) cho: tạo Disk_Assignment hợp lệ và mọi trường hợp lỗi của tiêu chí 5 đến 9; Permission_Matrix cho Member, Manager trong và ngoài Manager_Scope, và Admin; Effective_Quota khi User_Quota chặt hơn, khi Assignment_Quota chặt hơn và khi Assignment_Quota bằng null; hạ quota xuống dưới `used_bytes`; bất biến `used_bytes` của tiêu chí 26; `reassign` và `revoke` giữ nguyên số file và Content_Hash.

### Requirement 20: Lưu file upload qua laravel-medialibrary-rust (Media_Storage)

**User Story:** Là Admin, tôi muốn mọi nội dung file người dùng tải lên được lưu qua Medialibrary thay cho đường ghi tay, để LaraNAS dùng chung một lớp lưu trữ có conversion, hàng đợi và dọn file chuẩn, mà vẫn giữ nguyên dữ liệu và hành vi hiện có.

**Căn cứ (đã kiểm tra):** Quyết định của người dùng là "dùng medialibrary thay thế", phạm vi gồm cả lưu trữ file upload. Kết luận "build in LaraNAS" trong `laranas/docs/laranas-compatibility-report.md` được thay thế, vì rào cản phiên bản không còn: fork đã tương thích `laravel-rust 0.2` và `cargo check` của LaraNAS đã qua. Các điểm của Medialibrary ảnh hưởng thiết kế: (a) route upload tạm của gói (`POST /media-library/uploads`) nằm trong nhóm `web` với session và CSRF, trong khi route upload của LaraNAS dùng `JwtAuth` (Bearer hoặc session); (b) bố cục mặc định đặt file gốc tại `{prefix}/{id}/{file_name}`, khác `files/<tên>`; (c) bố cục "existing media tables" chỉ dành cho bảng `media` kiểu PHP, LaraNAS chưa có bảng `media`; (d) bộ test của fork chỉ chạy SQLite, trong khi LaraNAS chạy PostgreSQL; (e) Medialibrary chưa hỗ trợ soft delete native, nên soft delete của LaraNAS vẫn là cột `deleted_at` thủ công; (f) conversion cần ImageMagick, Poppler hoặc FFmpeg cho một số định dạng.

#### Acceptance Criteria

**Phạm vi và lớp Media_Storage**

1. THE LaraNAS SHALL định nghĩa Media_Storage làm điểm duy nhất cho các thao tác `put`, `put_stream`, `read`, `read_stream`, `exists`, `size`, `mime_type`, `copy`, `delete` và `url` đối với nội dung file người dùng, và SHALL cài đặt Media_Storage bằng API của Medialibrary (`MediaLibrary`) thay cho lời gọi trực tiếp `laravel::storage::put/get/delete` trong `src/services/storage.rs`.
2. THE LaraNAS SHALL chuyển các nơi ghi nội dung sau sang Media_Storage: `files::store` (tải lên một file), upload chunked (`upload_sessions::assemble_to`), `file_requests` (tải lên qua file request), thay thế file, tạo, khôi phục và cắt File_Version (`file_versions.rs`), xóa vĩnh viễn (`trash_purge.rs`, `models/folder.rs`), và sao chép hoặc di chuyển file giữa thư mục.
3. THE LaraNAS SHALL giữ nguyên `src/services/storage.rs` cho các đối tượng không phải nội dung file người dùng, gồm các mảnh tạm của upload chunked trước khi ghép và tệp health check của Requirement 3.
4. THE LaraNAS SHALL khai báo Medialibrary bằng `service_provider()` trong `src/app.rs` và dùng một instance `MediaLibrary` duy nhất đăng ký qua `with_services`, dùng chung cho handler HTTP, worker và lệnh bảo trì.
5. WHERE Media_Flag (`MEDIA_STORAGE_ENABLED`) bằng false, THE LaraNAS SHALL ghi file mới qua đường cũ của `src/services/storage.rs` như trước tính năng này, và WHERE bằng true SHALL ghi qua Media_Storage; giá trị mặc định ở môi trường chạy thật SHALL là false cho tới khi Media_Backfill_Job hoàn tất và test Postgres của tiêu chí 33 qua.

**Ánh xạ file sang Media_Row**

6. THE Media_Storage SHALL ánh xạ mỗi dòng `files` có `path` không rỗng và không phải `link` sang đúng một Media_Row với `model_type` là tên định danh cố định của model `File` do LaraNAS đặt, `model_id` là `files.id`, `collection_name` là `content`, và `file_name` là phần tên cuối của Legacy_Path.
7. THE Media_Storage SHALL ánh xạ mỗi dòng `file_versions` sang một Media_Row với `model_type` là tên định danh cố định của model `FileVersion`, `model_id` là `file_versions.id` và `collection_name` là `versions`.
8. THE Media_Storage SHALL lấy `disk` của Media_Row từ Storage_Disk của file, tức disk có tên `disk_<id>` theo tiêu chí 2 của Requirement 7 khi `files.disk_id` khác null, và disk mặc định theo `FILESYSTEM_DISK` khi `files.disk_id` bằng null, để cùng một quy tắc Placement_Rule của Requirement 4 và Disk_Assignment của Requirement 19 quyết định nơi ghi.
9. WHEN Disk_Migration_Job của Requirement 5 chuyển một file sang disk khác, THE LaraNAS SHALL dùng thao tác `copy` rồi `delete` của Media_Storage, cập nhật `media.disk` và `files.disk_id` trong cùng một giao dịch, và SHALL giữ nguyên quy tắc so sánh Content_Hash của tiêu chí 3 và 4 của Requirement 5.
10. THE LaraNAS SHALL lưu `size`, `mime_type` và Content_Hash của Media_Row nhất quán với `files.size`, `files.mime` (hoặc cột tương ứng hiện có) và `files.content_hash`, và SHALL coi các cột của `files` là nguồn sự thật cho quota và hiển thị.
11. THE LaraNAS SHALL dùng bố cục bảng `media` gốc (snapshot) của Medialibrary vì LaraNAS chưa có bảng `media` kiểu PHP, và SHALL ghi lý do chọn này trong tài liệu thiết kế.
12. THE LaraNAS SHALL đảm bảo mỗi Media_Row lưu đường dẫn đối tượng thực tế (persisted path) bằng đúng Legacy_Path đối với file có sẵn, và IF Medialibrary không cho phép đăng ký Media_Row trỏ tới một đường dẫn có sẵn mà không ghi lại nội dung, THEN THE LaraNAS SHALL dùng một `PathGenerator` hoặc `MediaModel` tùy biến tái tạo đúng Legacy_Path, và SHALL không chấp nhận phương án sao chép hoặc di chuyển tệp vật lý.
13. WHEN một file mới được tạo qua Media_Storage, THE Media_Storage SHALL đặt tên và đường dẫn theo bố cục của Medialibrary, giữ nguyên tên hiển thị `files.name` và SHALL ghi giá trị `files.path` bằng đường dẫn đối tượng thực tế của Media_Row để mọi mã đọc `files.path` hiện có tiếp tục tìm thấy nội dung.

**Tương thích ngược**

14. THE LaraNAS SHALL giữ nguyên `files.path` dạng `files/<tên>` cho mọi file hiện có và SHALL giữ nguyên `file_versions.storage_path` hiện có.
15. THE LaraNAS SHALL giữ nguyên hợp đồng và mã trạng thái của `POST /api/v1/getfile`, signed URL `/view/{base64}` (route `file.view`, tiền tố `files/` thêm ở phía máy chủ), route thumbnail, route tải xuống và mọi route `/api/v1/file/*`, `/api/v1/folder/*`, `/api/v1/upload-sessions/*`.
16. WHEN route `/view/{base64}` nhận một đường dẫn hợp lệ, THE LaraNAS SHALL đọc nội dung qua Media_Storage nếu có Media_Row khớp đường dẫn và SHALL đọc qua đường cũ nếu chưa có Media_Row, và SHALL trả cùng nội dung, `Content-Type` và `Content-Disposition` như trước.
17. THE LaraNAS SHALL giữ JWT_Auth làm cách xác thực cho mọi route upload và tải xuống; route upload tạm của gói Medialibrary SHALL không được đăng ký ở đường dẫn công khai hoặc ở nhóm route ngoài `JwtAuth`.
18. WHEN LaraNAS xử lý tải lên, THE LaraNAS SHALL dùng `uploads::routes` và `uploads::upload` của gói chỉ khi các handler này chạy được dưới `JwtAuth` mà không cần session hoặc CSRF của gói, và IF không chạy được, THEN THE LaraNAS SHALL gọi API thư viện (`add_media_from_*` hoặc tương đương) từ handler hiện có của LaraNAS sau khi kiểm tra `check_folder_permission`, quota và Placement_Rule; quyết định được ghi trong thiết kế dựa trên một spike có kết quả đã kiểm chứng.
19. THE LaraNAS SHALL giữ nguyên kiểm tra quyền thư mục, kiểm tra Effective_Quota của Requirement 19, trả HTTP 413 khi vượt quota, và SHALL thực hiện các kiểm tra này trước khi gọi Media_Storage ghi nội dung.
20. THE LaraNAS SHALL giữ nguyên soft delete thủ công bằng cột `deleted_at`: WHEN một file vào thùng rác hoặc được khôi phục, THE LaraNAS SHALL không xóa hay ghi lại Media_Row, và WHEN một file bị xóa vĩnh viễn, THE LaraNAS SHALL gọi xóa Media_Row bằng Medialibrary và chấp nhận việc Medialibrary xóa tệp qua Media_Queue sau commit.
21. THE LaraNAS SHALL giữ nguyên cách tính quota của Requirement 8 trong spec `laranas-drive-parity` và Requirement 19: `used_bytes` tiếp tục lấy từ `files.size` và `file_versions.size`, không lấy từ `media.size`, và dung lượng của Media_Conversion không tính vào quota của người dùng.
22. THE LaraNAS SHALL giữ nguyên hành vi File_Version: nội dung phiên bản được ghi bằng Media_Storage trước khi giao dịch cơ sở dữ liệu cập nhật `files`, và đối tượng của phiên bản bị cắt chỉ bị xóa sau commit.
23. THE LaraNAS SHALL giữ nguyên upload chunked: các mảnh tạm dùng `src/services/storage.rs`, và WHEN phiên hoàn tất, THE LaraNAS SHALL ghép nội dung theo luồng rồi đăng ký vào Media_Storage bằng `put_stream` mà không đọc toàn bộ file vào bộ nhớ.
24. THE LaraNAS SHALL giữ nguyên Share_Link: token, kiểm tra hết hạn, mật khẩu và `max_downloads` không đổi, và nội dung được đọc qua Media_Storage hoặc đường cũ theo tiêu chí 16.

**Backfill dữ liệu có sẵn**

25. THE LaraNAS SHALL cung cấp Media_Backfill_Job chạy qua hàng đợi và lệnh `cargo run -- laranas:media-backfill`, tạo Media_Row cho mọi dòng `files` và `file_versions` chưa có Media_Row.
26. THE Media_Backfill_Job SHALL idempotent: WHEN chạy lại, THE Media_Backfill_Job SHALL bỏ qua dòng đã có Media_Row và không tạo bản trùng, bảo đảm bằng ràng buộc duy nhất `(model_type, model_id, collection_name)` hoặc kiểm tra tương đương.
27. THE Media_Backfill_Job SHALL resumable: THE Media_Backfill_Job SHALL xử lý theo lô khóa `id` tăng dần, lưu con trỏ `last_id` sau mỗi lô, và WHEN bị dừng hoặc lỗi giữa chừng, SHALL tiếp tục từ con trỏ khi chạy lại.
28. THE Media_Backfill_Job SHALL không di chuyển, sao chép, đổi tên hoặc xóa bất kỳ tệp vật lý nào, SHALL không sửa `files.path`, `files.size` hay `files.disk_id`, và SHALL chỉ đọc `size` bằng thao tác metadata của disk.
29. IF tệp vật lý của một file không còn trên disk, THEN THE Media_Backfill_Job SHALL ghi file đó vào danh sách bỏ qua kèm lý do, tiếp tục các file còn lại và SHALL không tạo Media_Row cho file đó.
30. WHEN Admin gửi `POST /api/v1/admin/media/backfill/show`, THE LaraNAS SHALL trả `status`, `total`, `processed`, `skipped`, `failed` và `last_id`, và SHALL không trả đường dẫn máy chủ cho Manager.
31. WHILE Media_Backfill_Job đang chạy, THE LaraNAS SHALL tiếp tục phục vụ đọc, tải xuống và tải lên bình thường theo tiêu chí 16.

**Thumbnail và conversion**

32. THE LaraNAS SHALL định nghĩa Media_Conversion `thumb` cho collection `content` với kích thước tối đa 320x320, giữ tỉ lệ, không phóng to ảnh nhỏ, đầu ra PNG, tương đương hành vi của `THUMBNAIL_MAX_DIM` trong `thumbnails.rs`, và SHALL chạy conversion này trên Media_Queue.
33. THE LaraNAS SHALL giữ `src/services/thumbnails.rs` và `ThumbnailJob` làm đường dự phòng cho tới khi Media_Conversion `thumb` được kiểm chứng trên PostgreSQL; WHILE đường dự phòng còn bật, WHEN route thumbnail không tìm thấy Media_Conversion `thumb`, THE LaraNAS SHALL dùng `thumbnails/{file_id}.png` cũ, và WHEN cả hai không có, SHALL trả icon thay thế `placeholder_svg` như trước.
34. IF Media_Conversion của một file thất bại, THEN THE LaraNAS SHALL ghi log, giữ nguyên upload đã thành công, hiển thị icon thay thế và để job nằm trong `failed_jobs`, và SHALL không trả lỗi cho yêu cầu tải lên.
35. WHERE FFmpeg, Poppler hoặc ImageMagick chưa được cài trên máy chủ, THE LaraNAS SHALL bỏ qua conversion cần công cụ đó, hiển thị icon thay thế, ghi một dòng log mức cảnh báo cho mỗi loại công cụ thiếu mỗi lần khởi động và SHALL không từ chối tải lên hay làm lỗi khởi động.
36. THE LaraNAS SHALL không đưa FFmpeg, Poppler hoặc ImageMagick vào danh sách phụ thuộc bắt buộc của `.env.example` hay tài liệu cài đặt; các công cụ này SHALL được ghi là tùy chọn kèm tác dụng của từng công cụ.
37. WHEN Admin gửi `POST /api/v1/admin/media/conversions/regenerate` với `id` của file hoặc `scope`, THE LaraNAS SHALL xếp job tạo lại conversion vào Media_Queue và trả HTTP 200.
38. WHEN tính năng đã được kiểm chứng và Admin đặt `MEDIA_THUMBNAILS_LEGACY_FALLBACK` bằng false, THE LaraNAS SHALL ngừng dispatch `ThumbnailJob` cho file mới và SHALL không xóa module `thumbnails.rs` hay các tệp `thumbnails/{file_id}.png` có sẵn.

**Hàng đợi**

39. THE LaraNAS SHALL chạy worker `queue:work --queue=media` cho Media_Queue, đặt `MEDIA_QUEUE` bằng `media` và `MEDIA_QUEUE_CONNECTION` theo kết nối `database` hiện có, và SHALL ghi lệnh chạy worker trong `.env.example` và `AGENTS.md`.
40. WHEN Media_Queue có job tồn đọng quá 5 phút, THE Health_Endpoint của Requirement 15 SHALL báo thành phần `media_queue` ở trạng thái `degraded`.
41. WHERE worker `media` không chạy, THE LaraNAS SHALL vẫn hoàn tất tải lên và đọc file, và SHALL chấp nhận conversion và dọn tệp bị hoãn tới khi worker chạy lại.

**Kiểm chứng trên PostgreSQL và kiểm thử**

42. THE LaraNAS SHALL có ít nhất một test chạy trên PostgreSQL (`laranas_test`) cho các việc: migration của Medialibrary (`media`, `temporary_uploads`), tạo Media_Row khi tải lên, đọc lại, xóa vĩnh viễn, Media_Backfill_Job chạy hai lần liên tiếp không tạo bản trùng, và Media_Conversion `thumb`, vì bộ test của fork chỉ chạy SQLite và không chứng minh được hành vi trên PostgreSQL.
43. IF test PostgreSQL của tiêu chí 42 thất bại ở một bước, THEN THE LaraNAS SHALL giữ Media_Flag bằng false và SHALL ghi lỗi vào tài liệu thiết kế như một rào cản chưa giải quyết.
44. THE LaraNAS SHALL có test `#[laravel::test]` cho: tải lên qua `JwtAuth` Bearer và qua session, `getfile` cùng `/view/{base64}` với file cũ (chưa có Media_Row) và file mới, upload chunked, File_Version, thùng rác và xóa vĩnh viễn, Share_Link, chọn disk theo Placement_Rule và Disk_Assignment, và quota không đổi sau backfill.
45. WHEN `cargo test`, `cargo clippy --all-targets` và `bun run types:check` chạy sau khi bật Media_Flag, THE LaraNAS SHALL vượt qua mọi test hiện có của spec `laranas-drive-parity` và của các nhóm trước trong thứ tự ưu tiên.
46. THE LaraNAS SHALL thêm bảng của Medialibrary và mọi cột hoặc ràng buộc bổ sung bằng migration theo kiểu chỉ tiến, không sửa hay xóa migration đã có, theo Requirement 16.

**Phương án quay lui**

47. WHEN Admin đặt Media_Flag bằng false, THE LaraNAS SHALL ghi file mới qua đường cũ và SHALL đọc mọi file, kể cả file đã có Media_Row, bằng `files.path`, vì Legacy_Path và nội dung vật lý không bị đổi.
48. WHERE file mới đã ghi qua Media_Storage có đường dẫn khác `files/<tên>`, THE LaraNAS SHALL vẫn đọc được bằng `files.path` theo tiêu chí 13 khi Media_Flag bằng false.
49. THE LaraNAS SHALL không xóa bảng `media`, `temporary_uploads` hay các Media_Row khi quay lui, và SHALL cho phép chạy lại Media_Backfill_Job khi bật lại Media_Flag.
50. THE LaraNAS SHALL ghi các bước quay lui và bước chuyển đổi trong `laranas/docs`, gồm: sao lưu cơ sở dữ liệu trước khi migrate, chạy Media_Backfill_Job, kiểm tra số Media_Row bằng số file hợp lệ, bật Media_Flag, theo dõi, và quay lui nếu cần.

**Ghim phiên bản phụ thuộc**

51. WHILE phụ thuộc Medialibrary là git dependency theo nhánh `laravel-0.2-compat`, THE LaraNAS SHALL ghi nhận commit hiện dùng trong `Cargo.lock` và trong tài liệu thiết kế.
52. WHEN fork phát hành một tag hoặc commit ổn định, THE LaraNAS SHALL ghim git dependency vào tag hoặc `rev` đó thay cho tên nhánh, và WHERE bản `spatie-laravel-medialibrary` tương thích có trên crates.io, THE LaraNAS SHALL xem xét chuyển sang phụ thuộc crates.io.
53. THE LaraNAS SHALL không bật Media_Flag ở môi trường chạy thật khi phụ thuộc vẫn theo tên nhánh thay vì tag hoặc `rev`.

**Phân quyền và nhật ký**

54. WHEN Member, Manager hoặc Admin tải lên, tải xuống hoặc xem file, THE LaraNAS SHALL áp dụng quyền theo Folder_Role hiện có như Permission_Matrix của Requirement 18 quy định cho Requirement 20.
55. WHEN Admin chạy Media_Backfill_Job, bật hoặc tắt Media_Flag hoặc tạo lại conversion, THE LaraNAS SHALL ghi activity log gồm người thực hiện, Vai_Trò_Toàn_Cục và các thông số của thao tác, và SHALL trả HTTP 403 cho Member và cho Manager ở các route ghi.

### Requirement 21: Thay Permission_Service bằng thư viện spatie-laravel-permission (Permission_Library)

**User Story:** Là chủ dự án, tôi muốn thay phần role và permission viết tay của LaraNAS bằng thư viện `spatie-laravel-permission`, để LaraNAS dùng một lớp phân quyền chuẩn, có kiểm thử riêng, mà không đổi dữ liệu hay hành vi phân quyền hiện có và không đổi lược đồ của các cơ sở dữ liệu đang chạy (chỉ cài đặt mới nhận lược đồ do thư viện tạo).

**Quyết định bổ sung (phương án B).** Người dùng chọn phương án B: sửa thân migration `2024_07_18_205049_create_permission_tables.rs` để gọi `spatie_permission::schema::migrate(tx)` (fork `e:\workspace\projects\forks\laravel-permission-rust`, `src/schema.rs`), và thêm một migration mới, chỉ tiến, bổ sung `model_has_roles.created_at`. Các tiêu chí 4, 5, 19, 25, 26 và 31 đã được sửa theo quyết định này; tiêu chí 32 đến 41 là phần thêm mới (số thứ tự các tiêu chí cũ giữ nguyên).

**Bối cảnh quyết định.** Người dùng đã quyết định "về permissions đổi qua dùng lib đi". Requirement này thay thế nội dung cũ "đánh giá, không chặn". Các chặn trong `laranas/docs/laranas-compatibility-report.md` (phần `laravel-permission-rust`) được xử lý như sau: (1) phiên bản framework: fork nhánh `laravel-0.2-compat` là `spatie-laravel-permission` 0.2.0, yêu cầu `laravel-rust >=0.2.0`, đã nằm trong `Cargo.toml` của LaraNAS; (2) khóa mặc định của gói là `u64`, `i64` vẫn được hỗ trợ qua `PermissionKey`; (3) morph alias: tài liệu fork (`docs/models-and-ids.md`) cho phép đặt `#[model(table = "users", morph = "App\\Models\\User")]` hoặc dựng `Subject::new("App\\Models\\User", id, "api")`, chuỗi lưu là so khớp chính xác; (4) `team_id`: LaraNAS không dùng team, gói với `teams = false` dùng lược đồ PHP không có cột `team_id`, nên không cần cột `team_id`; (5) Postgres: fork chỉ test SQLite, nên cần test chạy thật trên Postgres (tiêu chí 21); (6) bảy trong 13 hàm không có thay thế: được ánh xạ ở tiêu chí 8 đến 10, riêng thứ tự theo `model_has_roles.created_at` giữ bằng truy vấn thô.

#### Acceptance Criteria

1. THE LaraNAS SHALL thay mọi lời gọi tới `src/services/permissions.rs` (Permission_Service) bằng lời gọi tới Permission_Library hoặc tới các wrapper mỏng của LaraNAS đã liệt kê ở tiêu chí 8 đến 10, và SHALL giữ nguyên chữ ký của các phương thức `User::has_role`, `User::has_permission_to`, `User::assign_role`, `User::remove_role`, `User::role_names`, `User::folder_permissions` cùng các hàm `Folder::members`, `Folder::init_authored_folder` để các handler gọi chúng không phải đổi.
2. THE LaraNAS SHALL dùng Permission_Library từ fork `https://github.com/TanNhatCMS/laravel-permission-rust`, nhánh `laravel-0.2-compat` (bản sao cục bộ `e:\workspace\projects\forks\laravel-permission-rust`, phiên bản 0.2.0), và SHALL ghim git dependency trong `laranas/Cargo.toml` bằng `rev` (commit) hoặc `tag` thay cho `branch` đang dùng, để bản dựng lặp lại được.
3. WHEN việc thay thế được bắt đầu, THE LaraNAS SHALL chạy `cargo update -p spatie-laravel-permission` để `laranas/Cargo.lock` trỏ tới đúng commit đã ghim (commit `3cbab6d72094c718d68c1cb1629ce47de4148915` của nhánh `laravel-0.2-compat` trong fork `https://github.com/TanNhatCMS/laravel-permission-rust`) thay cho commit cũ của nhánh `laravel-0.2-compat`, và SHALL chỉ cập nhật gói này, không nâng các gói khác.
4. THE LaraNAS SHALL giữ nguyên lược đồ và dữ liệu của năm bảng `permissions`, `roles`, `model_has_permissions`, `model_has_roles` và `role_has_permissions` trên mọi cơ sở dữ liệu đã được migrate bằng migration cũ, gồm cả cột `model_has_roles.created_at`, và SHALL không chạy lại migration `2024_07_18_205049_create_permission_tables.rs` trên các cơ sở dữ liệu đó. Việc sửa thân migration này và thêm migration mới `created_at` được quy định ở tiêu chí 32 đến 41.
5. THE LaraNAS SHALL đăng ký Permission_Library bằng `service_provider::<User, Role>()` không kèm migration nhúng của thư viện (không gọi `spatie_permission::migrate` hoặc `migrate_for`, không bật tùy chọn migration của `service_provider`), vì lược đồ do migration của ứng dụng sở hữu và gọi `spatie_permission::schema::migrate(tx)` đúng một lần (tiêu chí 32), và SHALL đặt `PERMISSION_TEAMS=false` để lược đồ không cần cột `team_id`. THE LaraNAS SHALL luôn đăng ký `service_provider` của Permission_Library bất kể giá trị của `PERMISSIONS_BACKEND`, nên listener `Deleted<User>` của thư viện cũng chạy khi `PERMISSIONS_BACKEND=legacy`; hành vi này được chấp nhận vì listener chỉ dọn các dòng `model_has_roles` và `model_has_permissions` của User bị xóa.
6. THE LaraNAS SHALL dùng morph type đúng chuỗi `App\Models\User` (một dấu gạch chéo ngược trong DB, viết `"App\\Models\\User"` trong mã Rust) và guard đúng chuỗi `api` cho mọi lời gọi tới Permission_Library, bằng cách khai báo `morph = "App\\Models\\User"` trên model `User` hoặc dựng `Subject::new("App\\Models\\User", user_id, "api")`, và SHALL đặt `PERMISSION_GUARD=api` làm mặc định, để mọi dòng `model_has_roles` và `model_has_permissions` hiện có vẫn được tìm thấy mà không ghi lại `model_type`.
7. WHEN thư viện hoặc wrapper ghi một dòng `model_has_roles` hoặc `model_has_permissions`, THE LaraNAS SHALL ghi `model_type` bằng `App\Models\User` và để `model_has_roles.created_at` nhận giá trị mặc định `CURRENT_TIMESTAMP` của cột, và test phải xác nhận bằng truy vấn `SELECT r.name, r.guard_name, m.model_type, m.created_at FROM model_has_roles m JOIN roles r ON r.id = m.role_id WHERE m.model_id = <id>` cho ra `guard_name = 'api'`, `model_type = 'App\Models\User'` và `created_at` khác null.
8. THE LaraNAS SHALL ánh xạ mỗi hàm công khai của Permission_Service sang một lời gọi thư viện theo bảng sau, và SHALL ghi bảng này vào `design.md`:

   | Hàm hiện có | Thay bằng |
   |---|---|
   | `has_role(user_id, role)` | `registrar.user(Subject).has_role(role)`; role không tồn tại trả false |
   | `has_permission(user_id, perm)` | `user.check_permission_to(perm)` (trả false khi permission không tồn tại, giống hàm cũ; KHÔNG dùng `has_permission_to` vì hàm này báo lỗi khi permission không tồn tại) |
   | `role_names(user_id)` | `user.get_role_names()` |
   | `ensure_role(name)` | tra cứu role theo `(name, "api")`, nếu chưa có thì `registrar.create_role(name, "api", None)`; thao tác tìm-hoặc-tạo phải an toàn khi hai yêu cầu chạy đồng thời (xử lý lỗi trùng bằng tra cứu lại) vì `create_role` báo lỗi khi trùng |
   | `ensure_permission(name)` | tương tự `ensure_role`, dùng `registrar.create_permission(name, "api")` |
   | `give_permission_to_role(role_id, permission_id)` | `registrar.role(&role).give_permission_to(&permission)` (gắn lặp lại không lỗi) |
   | `assign_role(user_id, role_name)` | `ensure_role` rồi `user.assign_role(&role)` (gắn lặp lại không lỗi) |
   | `remove_role(user_id, role_name)` | `user.remove_role(&role)`; role không tồn tại hoặc chưa gắn thì không đổi và không lỗi |
   | `users_with_role(role_name)` | `registrar.query_role(&scope, &[role_name], false, User::query())` với `Scope { guard: "api", team: None }`, sắp xếp theo `User::id`; role không tồn tại trả danh sách rỗng (hàm thư viện báo lỗi cho tên không tồn tại, wrapper phải chuyển lỗi đó thành danh sách rỗng) |
   | `role_id_by_name`, `permission_id_by_name` | truy vấn bằng ORM trên model `Role` và `Permission` với `name` và `guard_name = 'api'` (hoặc `registrar.find_role` cho role); nếu không còn caller nào ngoài `permissions.rs` thì xóa hàm công khai |
   | `folder_permissions(user_id, folder_id)` | wrapper mỏng của LaraNAS: admin toàn cục qua `has_role("admin")` trả `FolderPermissions::all_true()`, nếu không thì bốn lần `check_permission_to("Folder.{id}.create|read|update|delete")` |
   | `roles_with_created_at(user_id)` | giữ truy vấn thô trên `model_has_roles` và `roles` (thư viện không trả `created_at` của bảng trung gian); chỉ `listFoldersOfUser` trong `src/http/handlers/authorize.rs` gọi hàm này |
   | `FolderPermissions` (`all_true`, `from_csv`) | giữ nguyên là kiểu giá trị của LaraNAS, di chuyển được nhưng không đổi hành vi |
   | `MODEL_TYPE`, `GUARD` | giữ nguyên là hằng của LaraNAS; `CAUSER_TYPE_USER` của `activity_log` vẫn bằng `MODEL_TYPE` |

9. THE LaraNAS SHALL giữ `permissions.rs` làm lớp wrapper mỏng chứa các hàm ở tiêu chí 8 mang nhãn "wrapper của LaraNAS" (`folder_permissions`, `roles_with_created_at`, `ensure_role`, `ensure_permission`, `users_with_role`, `FolderPermissions`), và SHALL không để handler hoặc service khác truy vấn trực tiếp năm bảng phân quyền ngoài wrapper này và Permission_Library.
10. THE LaraNAS SHALL giữ truy vấn thô `model_has_roles` cho thứ tự `created_at` của `listFoldersOfUser` và SHALL không thay thứ tự đó bằng thứ tự khóa chính của `get_role_names()`.
11. WHILE LaraNAS chạy sau khi thay thế, THE LaraNAS SHALL có đúng một đường ghi cho mỗi thao tác phân quyền: mọi lệnh ghi vào năm bảng phân quyền đi qua Permission_Library (kể cả khi gọi qua wrapper), và SHALL không còn lệnh `db::table("model_has_roles" | "model_has_permissions" | "role_has_permissions" | "roles" | "permissions").insert|delete|update` nào trong mã ứng dụng, kể cả trong `src/console/seed_common.rs`, seeder demo và test, với hai ngoại lệ duy nhất, đều là fixture mô phỏng cơ sở dữ liệu cũ: tệp `tests/migration_preservation_prop.rs` và tệp `tests/permissions_old_schema.rs` được phép dùng SQL thô để INSERT vào năm bảng phân quyền nhằm gieo dữ liệu cũ (legacy) cho test bảo toàn dữ liệu và test lược đồ cũ, và các ngoại lệ này không áp dụng cho bất kỳ tệp test hay mã ứng dụng nào khác.
12. WHERE Permission_Library được bật `PERMISSION_CACHE_SECONDS` và `PERMISSION_CACHE_STORE`, THE LaraNAS SHALL giữ hành vi sau: mọi quyết định `has_role` và `check_permission_to` đọc cơ sở dữ liệu ở mỗi lần kiểm tra (không có bộ nhớ đệm quyết định theo người dùng, theo `docs/cache-and-events.md`), nên thu hồi role có hiệu lực ở lần kiểm tra kế tiếp, và chỉ danh mục tên permission mới được đệm theo `PERMISSION_CACHE_KEY` với TTL `PERMISSION_CACHE_SECONDS`.
13. WHEN LaraNAS (không phải thư viện) tạo hoặc xóa role hoặc permission, THE LaraNAS SHALL gọi thư viện để danh mục tên permission được làm mới sau khi giao dịch hoàn tất, và SHALL gọi `forget_cached_permissions()` sau mọi thay đổi trực tiếp bằng SQL còn sót lại (nếu có) để danh mục không cũ.
14. WHEN một User bị xóa, THE LaraNAS SHALL dọn các dòng `model_has_roles` và `model_has_permissions` của User đó (thư viện dọn qua sự kiện `Deleted<User>` trong giao dịch xóa; đường xóa bằng truy vấn hoặc sự kiện bị tắt phải gọi `registrar.delete_model_assignments("App\\Models\\User", key)` trong cùng giao dịch).
15. THE LaraNAS SHALL không đăng ký middleware của Permission_Library (`PermissionMiddleware`) cho các route `/api/v1/*`, SHALL giữ các lời gọi kiểm tra quyền tường minh trong handler (`check_folder_permission`) và SHALL không dùng `#[policy]` (chính sách của framework là hàm đồng bộ và không truy vấn được cơ sở dữ liệu).
16. THE LaraNAS SHALL tạo `Subject` từ `request.user()` do guard `JwtAuth` (`src/http/guards.rs`) trả về, SHALL không phụ thuộc vào phiên (session) để xác định người dùng cho kiểm tra phân quyền, và SHALL không thêm middleware chỉ chạy với phiên; request có Bearer vẫn chỉ dùng JWT và request không có Bearer vẫn dùng phiên như hiện nay.
17. THE LaraNAS SHALL dùng `u64` cho mọi mã người dùng truyền vào lớp phân quyền, vì `User.id` đã là `u64` từ commit `ef450fd`, và SHALL cấu hình khóa model của Permission_Library là `u64` (mặc định của gói) cho `Role`, `Permission` và khóa tài khoản (`RoleModel::ModelKey`).
18. THE LaraNAS SHALL không dùng phép ép kiểu `as` giữa `i64` và `u64` cho mã người dùng, mã role, mã permission và mã folder trong lớp phân quyền và nơi gọi nó, và SHALL chuyển đổi bằng `u64::try_from` hoặc `i64::try_from`; IF một giá trị âm hoặc vượt giới hạn được chuyển đổi, THEN THE LaraNAS SHALL trả lỗi thay vì cắt bớt hoặc lặp vòng giá trị.
19. THE LaraNAS SHALL không đổi lược đồ cơ sở dữ liệu vì thay đổi `i64` sang `u64`: cột `id` và `model_id` vẫn là `BIGINT` (cột `big_integer().unsigned()` của thư viện trên PostgreSQL vẫn là `BIGINT` vì `unsigned` bị bỏ qua), và framework `laravel-rust` 0.2 giải mã `u64` từ `BIGINT` của PostgreSQL bằng `i64::try_from`, nên mọi giá trị hợp lệ hiện có (không âm, không vượt `i64::MAX`) vẫn đọc được; thiết kế phải ghi rõ lập luận này.
20. WHEN một test chạy với mã người dùng bằng 0 hoặc `i64::MAX`, THE LaraNAS SHALL xử lý nhất quán (đọc và ghi cùng giá trị, không panic), và test phải bao phủ giá trị biên `i64::MAX` cho `assign_role` và `has_role`.
21. THE LaraNAS SHALL có test chạy thật trên PostgreSQL (cơ sở dữ liệu `laranas_test`, lược đồ tạo bằng migration hiện có, không phải SQLite) cho toàn bộ bộ test phân quyền ở tiêu chí 22 và 23, vì fork chỉ kiểm thử trên SQLite, và SHALL chạy bộ test này trong CI trước khi xóa mã cũ.
22. THE LaraNAS SHALL có test tính năng (`#[laravel::test]`) cho từng hàm ở bảng tiêu chí 8, gồm: role hoặc permission không tồn tại, gắn và gỡ lặp lại, tên role có dấu chấm (`Folder.3.admin`) khi `PERMISSION_WILDCARD=false`, quyền trực tiếp và quyền qua role, `users_with_role` sắp xếp theo `User::id`, và `roles_with_created_at` sắp xếp theo thời điểm gắn role.
23. THE LaraNAS SHALL có test tính năng cho ba người dùng demo của `laranas:db-seed --demo`: `user1` có `Folder.2.admin` (đủ `create`, `read`, `update`, `delete` trên folder 2), `user2` có `Folder.3.editor` và `user3` có `Folder.4.viewer`, và mỗi người chỉ có đúng các quyền của role đó trên folder của mình và không có quyền trên folder khác.
24. THE LaraNAS SHALL giữ nguyên hợp đồng và mã trạng thái của mọi route `/api/v1/*`, kết quả của toàn bộ test hiện có (kể cả `tests/auth.rs`, `tests/admin.rs`, `tests/audit_authorization_prop.rs`, `tests/comments_prop.rs`) và Permission_Matrix của Requirement 18; vì không có route nào đổi, bảng Permission_Matrix SHALL không được sửa, ngoại lệ duy nhất là dòng của Requirement 21 ghi rằng đây là thay đổi nội bộ không có route.
25. WHEN một cơ sở dữ liệu hiện có được nâng cấp lên bản sau khi thay thế, THE LaraNAS SHALL không cần bước chuyển dữ liệu nào: migration `created_at` mới (tiêu chí 34) không làm gì trên cơ sở dữ liệu đã có cột, và quay lại bản cũ không cần chạy migration nào vì cột chỉ thêm khi chưa có.
26. THE LaraNAS SHALL có kế hoạch quay lui: trong lúc chuyển, Permission_Service cũ SHALL được giữ trong git (hoặc sau một công tắc cấu hình `PERMISSIONS_BACKEND=legacy|library`, mặc định `library` chỉ sau khi tiêu chí 21 đến 24 đều qua) và chỉ được xóa trong một thay đổi riêng sau khi toàn bộ test (kể cả PostgreSQL) qua; WHEN một test hồi quy phân quyền thất bại sau khi chuyển, THE LaraNAS SHALL quay về mã cũ chỉ bằng cách đặt công tắc hoặc hoàn tác thay đổi, không cần sửa dữ liệu.
27. WHERE công tắc `PERMISSIONS_BACKEND` được dùng, THE LaraNAS SHALL chỉ cho phép một backend ghi tại mỗi thời điểm và SHALL không chạy hai backend song song trên cùng một yêu cầu.
28. WHEN việc thay thế hoàn tất, THE LaraNAS SHALL cập nhật `laranas/docs/laranas-compatibility-report.md` (phần `laravel-permission-rust`): kết luận đổi từ "Keep the Permission_Service" sang "Adopted", ghi từng chặn cũ (phiên bản, Postgres, morph alias, `team_id`, bảy hàm không có thay thế, thứ tự `created_at`) là đã giải quyết bằng cách nào hoặc còn lại gì, ghi commit đã ghim và kết quả test PostgreSQL.
29. WHEN việc thay thế hoàn tất, THE LaraNAS SHALL cập nhật `laranas/AGENTS.md`: mô tả `src/services/permissions.rs` là wrapper trên `spatie-laravel-permission`, và giữ các quy tắc guard `api`, `model_type` `App\Models\User` và quy tắc tạo user test qua đường của ứng dụng.
30. THE LaraNAS SHALL triển khai Requirement 21 ngay sau Requirement 17 theo tiêu chí 7 của Requirement 16; phần role `manager` của Requirement 17 SHALL chỉ gọi các hàm công khai của lớp phân quyền (`ensure_role`, `assign_role`, `has_role`) với chữ ký không đổi, để phần này chạy nguyên vẹn trên cả Permission_Service cũ và Permission_Library, và SHALL không bắt đầu Requirement 19 trước khi tiêu chí 21 đến 23 qua.
31. THE LaraNAS SHALL không xóa tệp nào và không sửa mã trong giai đoạn đặc tả này (kể cả migration ở tiêu chí 32); việc xóa `permissions.rs` cũ (nếu có) và việc sửa migration chỉ xảy ra ở giai đoạn thực thi và sau khi người dùng xác nhận.

**Lược đồ qua thư viện (phương án B)**

32. THE LaraNAS SHALL sửa thân migration `laranas/database/migrations/2024_07_18_205049_create_permission_tables.rs` để gọi `spatie_permission::schema::migrate(tx)` thay cho khai báo bảng viết tay, và SHALL giữ nguyên tên tệp. Với `PERMISSION_TEAMS=false`, lời gọi này tạo năm bảng `permissions`, `roles`, `role_has_permissions`, `model_has_roles`, `model_has_permissions`, với cột khóa `big_integer().unsigned()`, tên chỉ mục và khóa chính do thư viện sinh, và không có cột `model_has_roles.created_at`.
33. WHEN migration ở tiêu chí 32 chạy trên cơ sở dữ liệu mới (cài đặt mới), THE LaraNAS SHALL tạo đủ năm bảng và SHALL chấp nhận rằng tên chỉ mục và khóa chính do thư viện sinh khác tên ở các môi trường hiện có.
34. THE LaraNAS SHALL thêm một migration mới theo kiểu chỉ tiến, có tên sắp sau `2024_07_18_205049_create_permission_tables` theo thứ tự tên, để thêm cột `model_has_roles.created_at` kiểu timestamp với giá trị mặc định `use_current` (`CURRENT_TIMESTAMP`).
35. WHEN migration ở tiêu chí 34 chạy, THE LaraNAS SHALL chỉ thêm cột `created_at` khi cột chưa tồn tại (kiểm tra bằng Schema `has_column` hoặc tương đương trên PostgreSQL và SQLite), và SHALL không đổi cấu trúc hoặc dữ liệu khi cột đã có, để migration chạy lặp lại không lỗi và không tạo cột trùng.
36. WHEN một cơ sở dữ liệu hiện có (đã chạy `2024_07_18_205049_create_permission_tables` bằng thân cũ) được nâng cấp, THE LaraNAS SHALL không chạy lại migration đã sửa, vì bảng `migrations` đã ghi tên đó, nên lược đồ và dữ liệu của năm bảng không đổi; migration ở tiêu chí 34 chạy một lần và không làm gì vì cột `created_at` đã có.
37. THE LaraNAS SHALL giữ migration nhúng của chính thư viện ở trạng thái tắt (`service_provider` không kèm migration, theo tiêu chí 5) để năm bảng không bị tạo hai lần, và SHALL ghi vào `design.md` rằng nguồn tạo bảng duy nhất là migration của LaraNAS.
38. THE LaraNAS SHALL có test chạy trên PostgreSQL (`laranas_test`) và trên SQLite, mỗi loại với cơ sở dữ liệu trống, xác nhận rằng chạy toàn bộ migration tạo đủ năm bảng cùng cột `model_has_roles.created_at`, và `assign_role` ghi `created_at` khác null.
39. THE LaraNAS SHALL có test dựng cơ sở dữ liệu bằng lược đồ cũ (thân migration cũ, có sẵn `created_at` và dữ liệu role, permission mẫu), sau đó chạy `migrate` với mã mới và xác nhận: không có bảng nào bị tạo lại, dữ liệu mẫu còn nguyên, migration ở tiêu chí 34 không đổi lược đồ, và Permission_Library đọc và ghi đúng trên cơ sở dữ liệu đó (`has_role`, `check_permission_to`, `assign_role`, `roles_with_created_at`).
40. THE LaraNAS SHALL xác nhận trong test PostgreSQL rằng cột khóa do thư viện tạo có kiểu `BIGINT` (bằng truy vấn `information_schema.columns`), vì `unsigned` bị bỏ qua và kiểu không đổi so với lược đồ hiện có.
41. THE LaraNAS SHALL ghi kết quả kiểm tra cơ chế theo dõi migration của `laravel-rust-database` 0.2.0 (`src/db/migrations.rs` và `src/db/migrations/refresh.rs`): `Migrator::pending` chỉ so tên migration với cột `migration` của bảng `migrations` (`SELECT migration, batch FROM migrations`), không có checksum hay hash của nội dung migration trong đường `migrate`, nên việc sửa thân migration đã chạy không bị phát hiện và không báo lỗi trên cơ sở dữ liệu hiện có. Hàm `fnv1a` trong `refresh.rs` chỉ tính dấu vân tay (fingerprint) của bản dựng và schema dump cho khe cơ sở dữ liệu test của `refresh_database`; WHEN thân migration hoặc mã crate đổi, THE LaraNAS SHALL chấp nhận rằng các khe test được dựng lại một lần (đây là hành vi dự kiến và không ảnh hưởng cơ sở dữ liệu thật).
