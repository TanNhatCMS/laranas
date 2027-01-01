# Phân quyền: RBAC cho hệ thống, ReBAC cho thư mục và tệp

Ngày: 2026-12-30. Nối tiếp `2026-12-30-quyen-he-thong-design.md`.

## Mục tiêu

- Vai trò và quyền **hệ thống** (ai mở được phần nào của khu quản trị) vẫn là RBAC, dùng năm bảng của
  `spatie-laravel-permission` và không đổi bảng nào trong đó.
- Quyền trên **thư mục và tệp** là quan hệ giữa một người và một đối tượng (ReBAC), lưu một lần tại nơi
  chia sẻ và tính theo cây lúc kiểm tra. Không còn chép vai trò `Folder.{id}.*` xuống từng thư mục con.

Không làm: quyền từ chối (deny) cho từng người, nhóm người dùng, Row-Level Security.

## Các cách đã cân nhắc

| Cách | Được | Mất |
|---|---|---|
| Giữ `Folder.{id}.*` trong spatie, chép xuống con | Không đổi gì | Mỗi thư mục sinh 3 vai trò và 4 quyền; không phân biệt được cấp riêng với kế thừa; di chuyển phải đoán |
| Bảng quan hệ, kế thừa tính lúc kiểm tra (**chọn**) | Một nguồn sự thật; di chuyển tự đúng; có nút ngắt kế thừa | Mỗi lần kiểm tra là một truy vấn đệ quy theo cây |
| Dịch vụ ReBAC ngoài (OpenFGA, SpiceDB) | Mạnh, có sẵn | Thêm một máy chủ phải vận hành cho mô hình chỉ có hai loại đối tượng |

## Mô hình

Bảng `access_grants`: đúng một trong `folder_id` / `file_id`, `user_id`, `relation`
(`admin` > `editor` > `viewer`), `granted_by`, `expires_at`, dấu thời gian. Duy nhất theo
(đối tượng, người). Khóa ngoại xóa lan, nên xóa hẳn đối tượng hay người dùng không để lại quan hệ mồ côi.

Cột `folders.is_restricted`: "Giới hạn truy cập".

Quan hệ hiệu lực của một người trên một thư mục là quan hệ mạnh nhất trong:

1. quan hệ cấp thẳng trên thư mục đó;
2. quan hệ trên các thư mục cha, đi ngược lên cây. Qua một thư mục đang giới hạn thì chỉ còn `admin` đi
   tiếp xuống được.

Thư mục Home (không có cha) không truyền quyền xuống, như trước. Tệp lấy quan hệ mạnh nhất giữa thư mục
chứa nó và quan hệ cấp thẳng trên tệp (tệp chỉ nhận `editor`, `viewer`). Quan hệ đã hết hạn coi như không
có. Không có quan hệ nào thì bị từ chối. Admin toàn cục qua hết.

| Quan hệ | Đọc | Tạo | Sửa | Xóa | Chia sẻ, giới hạn truy cập |
|---|---|---|---|---|---|
| viewer | có | | | | |
| editor | có | có | có | | |
| admin | có | có | có | có | có |

## Các thành phần

- Nơi quyết định: `src/services/access_grants.rs`. Mọi câu hỏi về thư mục và tệp đi qua đây.
- Nơi chặn: `check_folder_permission`, `File::has_permission`, `Access` của lớp Nextcloud.
- Nơi quản trị: `POST /api/v1/access/{show,grant,revoke,restrict,candidates}` và hộp thoại chia sẻ.

Người được chia sẻ: admin toàn cục; admin của thư mục (với tệp: chủ tệp còn đọc được tệp, hoặc admin của
thư mục chứa). Giữ các rào đã có của lớp Nextcloud: không đổi quyền của chính mình, không hạ một admin
khác, không đổi thành viên bên trong drive dùng chung, kể cả chia sẻ riêng một tệp trong đó (chỉ admin
toàn cục; quản lý mà thêm được tài khoản có sẵn thì đặt lại được mật khẩu của tài khoản đó).

## RBAC

- **Có thời hạn:** bảng `access_expirations` (người, vai trò hoặc quyền, hạn). `SystemAccess` bỏ qua phần đã
  hết hạn ngay lúc kiểm tra; tác vụ `laranas:access:expire` chạy mỗi giờ gỡ hẳn và ghi nhật ký. Áp cho vai
  trò tùy chỉnh và quyền gán thêm, không áp cho `admin`/`manager`.
- **Nhật ký:** mỗi lần đổi vai trò, quyền hay chia sẻ ghi người làm, đối tượng, giá trị trước, giá trị sau và
  địa chỉ IP. IP chỉ hiện ở nhật ký kiểm toán, không bao giờ ở dòng hoạt động của tệp hay trang quản lý.
- **Theo dõi 403:** bảng `access_denials` đếm theo giờ, người và mạng. Vượt ngưỡng trong một giờ thì mục
  `AccessDenials` ở trang Sức khỏe chuyển sang cảnh báo (`ACCESS_DENIALS_WARN_PER_HOUR`, mặc định 50).
  Ai và từ mạng nào chỉ hiện cho người có quyền xem nhật ký.

## Chuyển dữ liệu

Migration chỉ đi tới:

- vai trò `Folder.{id}.{role}` nào giống hoặc yếu hơn quyền kế thừa từ cha thì bỏ, còn lại thành quan hệ;
- thư mục con mà một người của thư mục cha *không* có quyền (hoặc có quyền thấp hơn) thì được đánh dấu
  giới hạn và giữ quan hệ trực tiếp của những người đang vào được, để không ai được mở thêm quyền;
- quyền lẻ `Folder.{id}.*` / `File.{id}.*` thành quan hệ không rộng hơn quyền đang có.

Các dòng cũ trong bảng spatie được giữ nguyên nhưng không ai đọc nữa: khôi phục mã cũ là quay lại được.
Ngoại lệ duy nhất: admin của thư mục cha luôn vào được thư mục con đã giới hạn.
