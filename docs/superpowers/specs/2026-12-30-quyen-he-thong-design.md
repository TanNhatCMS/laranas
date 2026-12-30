# Vai trò và quyền hệ thống — thiết kế

**Mục đích.** Admin giao được một phần khu quản trị cho người khác (vd "Kiểm toán" chỉ xem nhật ký)
mà không phải cấp vai trò admin; vai trò hệ thống không còn lẫn với vai trò tự sinh của thư mục.

## Quyết định

- Tham chiếu cơ chế của Laravel-Backpack/PermissionManager (vai trò kèm số người dùng, checklist quyền,
  người dùng = nhiều vai trò + quyền gán thêm, ô quyền phụ thuộc vai trò). Repo đó dùng giấy phép YUMMY
  (cấm phát hành bản phái sinh) nên chỉ học cơ chế, **không chép mã**.
- Giữ nguyên `spatie-laravel-permission`: không đổi 5 bảng, không migration, không fork. Mọi lần ghi
  đi qua API công khai của thư viện trong `services/permissions`.
- Danh mục quyền cố định trong mã (`services/system_permissions.rs`), tương đương
  `allow_permission_create/update = false` của Backpack: quyền không gắn với mã kiểm tra thì vô nghĩa.
  Dòng trong bảng `permissions` được tạo khi admin mở danh sách.
- `*.manage` / `maintenance.run` bao gồm quyền xem tương ứng. Admin luôn có đủ quyền.
- Mặc định đóng: API `/api/v1/admin/*` nào không có trong bảng ánh xạ của `require_admin` thì chỉ admin gọi được.

## Chống tự nâng quyền

- Chỉ admin sửa vai trò, gán vai trò/quyền, đổi vai trò toàn cục.
- Người có `users.manage` không động được vào tài khoản có vai trò/quyền hệ thống hoặc quản trị drive
  (đặt lại mật khẩu đồng nghĩa với chiếm quyền của tài khoản đó).
- Quản lý ổ đĩa chỉ dành cho admin: gắn được đường dẫn bất kỳ trên máy chủ nên đọc được bí mật. Chỉ có `disks.view`.
- Gán vai trò/quyền chỉ thêm bớt vai trò tùy chỉnh và quyền trong danh mục; không dùng `sync_roles`
  vì hàm đó xóa cả vai trò `Folder.*`.

## Phương án đã cân nhắc

1. Quyền hệ thống thật (chọn). 2. Chỉ ẩn quyền thư mục khỏi giao diện: nhanh nhưng quyền vẫn vô tác dụng.
3. Tách trước, quyền thật sau: hai lần sửa cùng các tệp.
