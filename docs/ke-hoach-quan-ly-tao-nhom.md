# Quản lý tự tạo nhóm

Trạng thái: **đã duyệt cả bốn điểm, đã viết mã** (2026-12-26). Bổ sung cho
[ke-hoach-nhom-quan-ly.md](ke-hoach-nhom-quan-ly.md); "nhóm" vẫn là một drive dùng chung.

## 1. Hiện trạng

- Chỉ admin tạo được drive (`/admin/shared-drives`). Người tạo tự động là quản trị của drive.
- Drive mới có 15 GiB. Không có giới hạn số drive. Chỉ admin đổi được dung lượng.
- Tệp trong drive tính vào dung lượng của drive, kể cả thùng rác và các phiên bản cũ.

## 2. Quy định

| Quy định | Đề xuất | Lý do |
| --- | --- | --- |
| Số drive một Quản lý được tự tạo | Tối đa **3** | Đủ cho vài nhóm hoặc dự án |
| Dung lượng mỗi drive tự tạo | **15 GiB**, Quản lý không đổi được | Bằng mức mặc định hiện nay |
| Tổng tối đa một Quản lý tự cấp | **45 GiB** (3 × 15) | Hệ quả của hai dòng trên, không cần giới hạn thứ ba |
| Cần thêm drive hoặc dung lượng | Nhờ admin tạo drive hoặc tăng dung lượng | Admin giữ quyền quyết định về ổ đĩa |

Cách đếm số drive:

- Đếm các drive do chính người đó tạo. Drive admin tạo rồi giao cho họ **không** bị tính.
- Drive trong thùng rác vẫn tính, vì vẫn chiếm dung lượng. Xóa vĩnh viễn thì được trả lại một suất.
- Admin không bị giới hạn.

Hai con số là cấu hình chung cho mọi Quản lý: `MANAGER_MAX_DRIVES=3` (`0` = tắt tính năng) và
`MANAGER_DRIVE_QUOTA_GB=15`. Đổi số chỉ áp dụng cho drive tạo sau đó, không sửa drive đang có. Đợt này không
làm giới hạn riêng cho từng người.

## 3. Quyền sau khi tạo

- Người tạo là quản trị của drive, nên drive hiện ngay ở `/manager/team`.
- Các giới hạn hiện có giữ nguyên: Quản lý chỉ tạo tài khoản mới, không thêm được tài khoản có sẵn và không cấp
  vai trò quản trị drive. Tự tạo drive không mở thêm đường chiếm tài khoản.
- Nếu bị hạ khỏi vai trò Quản lý, họ không tạo được drive nữa. Drive cũ vẫn còn và admin vẫn thấy.

## 4. API và giao diện

- `POST /api/v1/manager/drives/create`, body `{name}`. Tên trống, quá dài hoặc trùng: 400. Hết suất: 403 kèm
  "Bạn đã tạo đủ 3 drive. Hãy liên hệ admin nếu cần thêm."
- Đếm và tạo trong cùng một transaction có khóa, để bấm hai lần không vượt giới hạn.
- Ghi một dòng nhật ký cho mỗi drive được tạo.
- Trang "Nhóm của tôi" có nút "Tạo nhóm" và dòng "Đã tạo 1/3 nhóm". Hết suất thì nút bị khóa kèm lý do.
- Quản lý chưa có drive nào thấy nút này thay cho câu "Bạn chưa được giao drive nào".

## 5. Hai lỗi có sẵn được sửa cùng

- **Giới hạn dung lượng có thể bị lách (có sẵn):** chuyển thư mục giữa hai drive hiện không kiểm tra chỗ trống
  ở drive nhận. Một người có nhiều drive có thể tải đầy drive A, chuyển sang B, rồi tải đầy A lần nữa. Cần sửa
  cùng đợt này, nếu không mức 45 GiB không có tác dụng.
- **Xóa cả drive (có sẵn):** quản trị drive có quyền xóa thư mục gốc, kể cả xóa vĩnh viễn, và mọi tệp
  của nhóm mất theo. Đề xuất chỉ cho admin xóa vĩnh viễn thư mục gốc của drive; Quản lý chỉ đưa được vào thùng rác
  và nhờ admin xóa hẳn để lấy lại suất.

Giới hạn đã biết sau khi viết mã:

- Trình dọn thùng rác (`TRASH_RETENTION_DAYS`, mặc định 30 ngày) vẫn xóa hẳn drive trong thùng rác và trả lại suất.
- Chuyển mục ra ngoài drive tính vào dung lượng cá nhân của từng người tải lên. Chỉ cần một người không đủ chỗ thì cả
  lần chuyển bị từ chối, kể cả khi admin chuyển; thông báo không nêu tên hay số liệu của người đó.

## 6. Kiểm thử

- Tạo được đến giới hạn, lần sau bị từ chối; hai yêu cầu đồng thời không vượt giới hạn.
- Drive do admin giao không bị tính; drive trong thùng rác bị tính; xóa vĩnh viễn trả lại suất.
- Thành viên thường bị 403; `MANAGER_MAX_DRIVES=0` ẩn nút và chặn API.
- Chuyển thư mục sang drive không đủ chỗ bị từ chối và không có gì thay đổi.

## 7. Đã duyệt

| Câu hỏi | Quyết định |
| --- | --- |
| Số drive tối đa | 3 |
| Dung lượng mỗi drive | 15 GiB |
| Chặn chuyển thư mục vào drive không đủ chỗ | Có, với mọi người |
| Chỉ admin được xóa vĩnh viễn cả drive | Có |
