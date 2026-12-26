# Kế hoạch: Phạm vi nhóm, trang "Nhóm của tôi" và thu hồi liên kết cho Quản lý

Trạng thái: **mục 1 (`ae04f4d`), mục 2 (`3f0d417`) và mục 3 đã xong**. Mục 5.4 (tài khoản thành viên) bổ sung
ngày 2026-12-24; ngày 2026-12-25 đã chốt Quản lý quản lý mọi thành viên trong drive. Còn một câu hỏi chờ
xác nhận ở mục 10. Soạn ngày 2026-12-24 trên nhánh `dev` (`7f6fee4`).

## 1. Mục tiêu

1. Quản lý chỉ thấy dữ liệu của nhóm mình, không còn thấy toàn hệ thống.
2. Quản lý tự thêm, xóa, đổi vai trò thành viên trong drive mình phụ trách, **tạo tài khoản thành viên
   mới và quản lý tài khoản của mọi thành viên trong drive**.
3. Quản lý thu hồi được liên kết chia sẻ trong drive của mình, từng cái hoặc nhiều cái.

**Ngoài phạm vi đợt này:** quota, bàn giao tệp, thùng rác nhóm, trang nhật ký nhóm, đóng yêu cầu
tệp, chính sách chia sẻ, báo cáo. Đổi vai trò toàn cục và xóa tài khoản vẫn chỉ dành cho admin.

## 2. Hiện trạng

| Chỗ | Hôm nay | Vấn đề |
| --- | --- | --- |
| `RoleDashboard` (`src/services/dashboard.rs`) | 5 widget nhóm và widget `activity` tính trên toàn hệ thống | Quản lý thấy tên tệp, người dùng và IP ngoài nhóm |
| `GET /api/v1/manager/share-links` | `ShareLink::query()` không lọc | Thấy liên kết của mọi người |
| `GET /api/v1/manager/login-attempts` | Không lọc, có `ip_address` | Thấy lượt đăng nhập của mọi người, kể cả admin |
| `/api/v1/admin/shared-drives/*` | Chỉ admin | Quản lý không sửa được thành viên |
| Trang liên kết chia sẻ của Quản lý | Nút "Thu hồi" chỉ hiện với admin | API `share-links/revoke` đã cho phép người giữ `Folder.{id}.admin`, chỉ giao diện chưa mở |
| `RolePolicy::managed_drive_ids` | Có sẵn, chưa nơi nào gọi | Dùng làm gốc cho phạm vi nhóm |

## 3. Quyết định thiết kế

### 3.1. "Nhóm" là gì

Nhóm của một Quản lý là các drive dùng chung mà họ giữ `Folder.{root}.admin` ở thư mục gốc. Không
thêm bảng và không cần migration cho phạm vi. Admin gán bằng vai trò "Quản trị drive" ở `/admin/shared-drives`.

- Bỏ qua drive có thư mục gốc đã vào thùng rác.
- **Admin** vào các trang `/manager/*` vẫn thấy toàn hệ thống như hiện nay.
- Một thành viên thường có quyền quản trị drive nhưng không có vai trò toàn cục `manager` thì vẫn
  không vào được các trang này.
- Không dùng `managed_assignment_ids`: hàm đó trộn id drive và id thư mục trong cùng một tập.

### 3.2. Xác định phạm vi theo cây thư mục, không theo role

Một mục thuộc nhóm khi thư mục của nó nằm trong cây của `root_folder_id`. Không dựa vào
`Folder.{id}.admin` của từng thư mục con, vì `folders::update` khi di chuyển thư mục chỉ đổi
`folder_id`, không gán lại role. Thư mục chuyển từ ngoài vào sẽ thiếu role, thư mục chuyển ra ngoài
vẫn giữ role cũ.

### 3.3. Giới hạn quyền của Quản lý với thành viên

| Hành động | Quản lý |
| --- | --- |
| Tạo tài khoản mới với vai trò `editor` hoặc `viewer` | Được |
| Thêm tài khoản đã có vào drive | Không (3.4) |
| Đổi qua lại `editor` và `viewer`, gỡ `editor` hoặc `viewer` | Được |
| Cấp vai trò `admin` của drive | Không |
| Đổi hoặc gỡ người đang là `admin` của drive, kể cả chính mình | Không |

Nhờ vậy Quản lý không tự khóa mình, không loại được Quản lý khác và không tự nhân rộng quyền. Admin
vẫn làm được mọi việc qua `/admin/shared-drives`.

### 3.4. Thêm người đã có tài khoản: chỉ admin

Quản lý không có API thêm tài khoản có sẵn vào drive. Họ đặt lại được mật khẩu của thành viên (5.4), nên
tự chọn được thành viên là chiếm được tài khoản bất kỳ. Quản lý tạo tài khoản mới; người đã có tài khoản
do admin thêm ở `/admin/shared-drives`. Thiết kế ban đầu cho thêm bằng username chính xác.

Cũng vì vậy, `folders/update` không cho ai di chuyển thư mục gốc của drive (hoặc thư mục chứa nó): thư mục
được chuyển nhận luôn thành viên của thư mục cha mới. Đổi tên vẫn được.

### 3.5. Lượt đăng nhập: ẩn IP với Quản lý

Một người vào drive là Quản lý xem được lịch sử đăng nhập của họ, nên chỉ lọc theo thành viên là chưa đủ:

- API và widget của Quản lý **không trả `ip_address`**; admin vẫn thấy.
- Không hiện lượt đăng nhập của admin toàn cục, dù họ là thành viên drive.
- Lượt đăng nhập không gắn với tài khoản nào chỉ admin thấy.

### 3.6. Liên kết nào thuộc nhóm

Liên kết trỏ tới tệp hoặc thư mục nằm trong cây drive, **bất kể ai tạo**. Liên kết mà thành viên tạo
trong thư mục riêng của họ không thuộc nhóm.

## 4. Mục 1: phạm vi nhóm

### 4.1. Service mới `src/services/team_scope.rs`

```rust
pub enum TeamScope {
    All,              // admin
    Drives(Vec<u64>), // manager; rỗng = chưa được gán drive nào
}

impl TeamScope {
    pub async fn for_user(user_id: u64) -> laravel::Result<Self>;
    pub fn contains_drive(&self, drive_id: u64) -> bool;
    /// Thành viên các drive, đã bỏ admin toàn cục.
    pub async fn member_ids(&self) -> laravel::Result<Vec<u64>>;
    /// Id liên kết có đích nằm trong cây.
    pub async fn share_link_ids(&self) -> laravel::Result<Vec<u64>>;
    /// "all" hoặc id drive đã sắp xếp, dùng trong khóa cache.
    pub fn cache_key(&self) -> String;
}
```

Cây thư mục lấy bằng một câu `WITH RECURSIVE` bắt đầu từ
`SELECT root_folder_id FROM shared_drives WHERE id IN ({...drive_ids})`, cùng cách với `QuotaService`.
`db::query!` báo lỗi khi danh sách rỗng, nên phạm vi rỗng phải trả kết quả rỗng trước khi chạy SQL.
`drive_ids` rỗng không bao giờ được hiểu thành "tất cả".

### 4.2. Dashboard

| Widget | Dữ liệu khi là Quản lý |
| --- | --- |
| `team_kpis` | Thành viên khác nhau, thư mục, tệp, dung lượng trong cây |
| `top_items` | Tệp và thư mục lớn nhất trong cây |
| `team` | Liên kết, lượt tải lên, người tải nhiều nhất trong cây; đăng nhập của thành viên |
| `failed_logins` | Của thành viên, không có IP |
| `file_requests` | Yêu cầu có thư mục đích trong cây |
| `activity` | Hoạt động trên tệp và thư mục trong cây; `scope: "team"` |

- **Khóa cache phải theo phạm vi**, ví dụ `dashboard:team:{cache_key}`. Hiện ba khóa `team_kpis`,
  `top_items`, `team` dùng chung cho mọi người: giữ nguyên sẽ làm số liệu của admin lọt sang Quản lý.
  Khóa chứa danh sách drive nên mất quyền một drive là đổi khóa ngay.
- `ActivityFilter` thêm trường phạm vi tùy chọn. Mục đã xóa vĩnh viễn không còn trong cây nên không
  hiện với Quản lý; admin vẫn xem ở nhật ký kiểm toán.
- `widgets.tsx` hiện tên người thực hiện cho cả `scope` `all` và `team`.

### 4.3. Hai trang danh sách

- `manager_share_links`: `ShareLink::query().filter(ShareLink::id.is_in(ids))`, áp dụng trước bộ lọc
  của người dùng nên bộ lọc chỉ thu hẹp được.
- `manager_attempts`: lọc `user_type` và `user_id` theo `member_ids`; dùng hàm JSON không có IP.
- Bảng đăng nhập của Quản lý bỏ cột IP.

### 4.4. Khi chưa được gán drive

Các trang trả 200 với dữ liệu rỗng. Giao diện hiện: "Bạn chưa được giao drive nào. Hãy nhờ quản trị
viên cấp vai trò Quản trị drive."

## 5. Mục 2: trang "Nhóm của tôi" (`/manager/team`)

### 5.1. API

Nằm trong nhóm `/api/v1/manager` (`JwtAuth` và `require_manager_or_admin`), envelope và lỗi 400 theo
quy ước dự án.

| Route | Body | Trả về |
| --- | --- | --- |
| `POST /manager/drives` | không có | `{drives: [{id, name, root_folder_id, used_bytes, quota_bytes, file_count}]}` |
| `POST /manager/drives/members` | `{drive_id}` | `{members: [{id, name, username, role, locked, can_manage}]}` |
| `POST /manager/drives/members/update` | `{drive_id, user_id, role}` | `{drive_id, user_id, role}` |
| `POST /manager/drives/members/delete` | `{drive_id, user_id}` | `{drive_id, user_id}` |

| Tình huống | Mã |
| --- | --- |
| Thiếu trường, `role` khác `editor` và `viewer` | 400 |
| Khách | 401 |
| Vai trò toàn cục `member`, hoặc đích là `admin` của drive | 403 |
| Drive không tồn tại **hoặc** ngoài phạm vi (cùng thông báo); không thấy người dùng | 404 |
| Gỡ người đang bị khóa | 400 |

Handler `src/http/handlers/team_{drives,members,accounts,account_locks}.rs` kiểm tra phạm vi và quy tắc 3.3,
rồi gọi `SharedDriveService` sẵn có. Mọi ghi quyền vẫn đi qua wrapper `services/permissions`. Thao tác
gỡ chạy qua `on_own_task` như handler admin.

### 5.2. Nhật ký

Thêm `drive_member_added`, `drive_member_role_changed`, `drive_member_removed`; đối tượng là thư mục
gốc, thuộc tính gồm `user_id`, vai trò cũ và mới. Handler admin hiện **không ghi gì** khi sửa thành
viên, nên ghi luôn cho cả hai. Thêm nhãn tiếng Việt ở trang nhật ký kiểm toán.

### 5.3. Giao diện

- `resources/js/pages/manager/Team.tsx`: bảng drive (tên, đã dùng, hạn mức, số tệp, nút "Thành viên").
- Hộp thoại thành viên riêng của trang, không dùng chung với `admin/SharedDrives.tsx` vì khác cả API lẫn
  thao tác. Dòng có vai trò `admin` chỉ để xem.
- Thêm mục "Nhóm của tôi" vào `NAV_GROUPS` và `ROUTE_LINKS`.
- Route trang là một dòng trong `AREA_ROUTES`, nhờ đó `area_route_matrix_prop` tự kiểm tra quyền.

### 5.4. Tài khoản thành viên

Quản lý tạo được tài khoản mới (luôn là vai trò toàn cục `member`) và quản lý tài khoản của **mọi thành
viên trong drive mình phụ trách**, kể cả tài khoản có sẵn được thêm vào sau.

| Người trong drive | Vai trò trong drive | Đổi tên, đặt lại mật khẩu, khóa và mở khóa |
| --- | --- | --- |
| Thành viên giữ `editor` hoặc `viewer` | Được | Được |
| Người đang là `admin` của drive, kể cả chính mình | Không (3.3) | Không, chỉ admin |
| `editor` hoặc `viewer` ở đây nhưng là `admin` của một drive khác | Được | Không, chỉ admin |
| Người có vai trò toàn cục `manager` hoặc `admin` | Theo 3.3 | Không, chỉ admin |

- **Không cần migration.** Quyền tính lại ở mỗi yêu cầu: người đó phải đang giữ `editor` hoặc `viewer` ở
  thư mục gốc của một drive trong phạm vi. Gỡ khỏi drive hoặc đổi Quản lý là đổi quyền ngay.
- Người chỉ được cấp quyền ở một thư mục con không phải thành viên drive, nên không thuộc quyền quản lý.
- Đổi tên, mật khẩu và khóa có tác dụng trên toàn hệ thống, không riêng trong drive. Người thuộc nhiều
  drive thì Quản lý của drive nào cũng làm được, và ai cũng mở khóa được. Hộp xác nhận phải nói rõ điều này.
- Tài khoản bị khóa vẫn là thành viên, nên vẫn hiện trong danh sách để mở khóa.
- Gỡ khỏi drive không xóa tài khoản; từ đó chỉ admin quản lý được, kể cả tài khoản do nhóm tạo. Tài
  khoản đang bị khóa thì phải mở khóa trước khi gỡ, nếu không Quản lý không tự mở lại được. Xóa tài
  khoản vẫn chỉ dành cho admin vì có thể kéo theo tệp riêng.
- Đặt lại mật khẩu và khóa đều thu hồi refresh token, "ghi nhớ đăng nhập" và phiên (`AccountService`).
  Access token đã cấp cho client API vẫn dùng được tới khi hết hạn (tối đa 1 ngày) nếu chỉ đặt lại mật khẩu;
  khóa thì chặn ngay.

**Hệ quả của phạm vi này:** Quản lý đặt lại mật khẩu của một thành viên là đăng nhập được bằng tài khoản đó
và xem được tệp riêng của họ, cả ngoài drive. Nhật ký giúp phát hiện sau, không ngăn được. Vì vậy chỉ admin
quyết định tài khoản có sẵn nào vào drive (3.4).

| Route | Body |
| --- | --- |
| `POST /manager/accounts/create` | `{drive_id, name, username, password, role}`: tạo và thêm vào drive trong một transaction |
| `POST /manager/accounts/update` | `{user_id, name?, password?}` |
| `POST /manager/accounts/lock` | `{user_id, locked}` |

Đích không thuộc drive nào trong phạm vi trả 404; đích trong drive nhưng thuộc các dòng "Không" của bảng
trên trả 403. Kiểm tra tên, username, mật khẩu dùng chung quy tắc với `auth/register`. Ghi
nhật ký `account_created`, `account_updated`, `user_locked`, `user_unlocked`; không bao giờ ghi mật
khẩu. Đặt lại mật khẩu ghi `password_reset: true` trong thuộc tính để admin lọc được.

## 6. Mục 3: thu hồi liên kết của nhóm

### 6.1. API

`POST /api/v1/manager/share-links/revoke`, body `{ids: [1, 2, 3]}`, từ 1 đến 100 id.

- Trả `{revoked: [..], skipped: [..]}`. `skipped` gồm id ngoài phạm vi, không tồn tại hoặc đã thu hồi,
  không nói rõ lý do để không lộ liên kết của nhóm khác.
- Danh sách rỗng, quá 100 hoặc sai kiểu: 400.
- Mỗi liên kết thu hồi ghi một dòng `share_revoked` như API hiện có.
- Cần route riêng vì `share-links/revoke` kiểm tra theo role từng thư mục, sẽ từ chối sai với thư mục
  chuyển từ ngoài vào (mục 3.2). Route cũ giữ nguyên.

### 6.2. Danh sách

- Thêm `item_name` và `drive_name` cho từng dòng, lấy theo lô cho cả trang, không truy vấn từng dòng.
- Thêm bộ lọc `filter[no_expiry]=true` để tìm liên kết không có hạn.
- Sửa cột trạng thái: liên kết hết hạn đang bị ghi là "Đang hoạt động". Tách thành "Đang hoạt động",
  "Hết hạn", "Đã thu hồi". Bộ lọc `revoked=false` gồm cả liên kết hết hạn nên ghi là "Chưa thu hồi".
  Liên kết tới mục đã xóa tạm ghi là "Mục trong thùng rác" và vẫn thu hồi được.

### 6.3. Giao diện

- Cột ô chọn và nút "Thu hồi đã chọn (n)", có hộp xác nhận. Chỉ chọn trong trang hiện tại; đổi trang
  hoặc bộ lọc thì bỏ chọn.
- Nút "Thu hồi" từng dòng hiện cho cả Quản lý và admin, cùng dùng API mới.
- Nếu có `skipped`, báo: "Đã thu hồi 5 liên kết, bỏ qua 2."

## 7. Kiểm thử

**Test hiện có phải đổi vì hành vi đổi:**
- `tests/modules_query_listing.rs`: `manager_sees_links_of_every_owner` thành "chỉ thấy liên kết trong
  drive mình", thêm ca admin vẫn thấy hết.
- `tests/js/pages/manager/ShareLinks.test.tsx`, `tests/js/components/menuLinks.test.tsx`,
  `tests/js/pages/admin/SharedDrives.test.tsx`.

**Test mới:**
- `tests/team_scope.rs`: không có drive, một drive, nhiều drive; thư mục chuyển vào và chuyển ra; drive
  trong thùng rác; mất quyền là mất dữ liệu ngay; dashboard của admin tải trước không lọt sang Quản lý.
- `tests/manager_team.rs`: mọi dòng của bảng 3.3 và bảng mã lỗi 5.1; có ghi nhật ký; gỡ thành viên
  không mất tệp.
- `tests/manager_share_link_revocations.rs`: trong và ngoài phạm vi lẫn nhau, id trùng, gọi lại lần
  hai, giới hạn 100.
- `tests/manager_team.rs`, phần tài khoản: sửa và khóa được cả thành viên có sẵn lẫn tài khoản do nhóm tạo; mọi dòng
  "Không" của bảng 5.4 trả 403; người ngoài drive, người chỉ có quyền ở thư mục con và người vừa bị gỡ
  trả 404; đặt lại mật khẩu làm phiên và refresh token cũ hết hiệu lực; nhật ký không chứa mật khẩu.
- Đăng nhập: Quản lý không nhận IP, không thấy admin và người ngoài nhóm.
- Vitest cho `Team.tsx` và chọn nhiều liên kết.

**Trước khi xong:** `cargo test`, `cargo clippy --all-targets`, `cargo fmt`, `bun run types:check`,
`bun run test`, `bun run check`.

## 8. Thứ tự làm

| Bước | Nội dung | Phụ thuộc |
| --- | --- | --- |
| 1 | `TeamScope`, dashboard, hai danh sách, ẩn IP, trạng thái rỗng | không |
| 2a | API và trang "Nhóm của tôi", nhật ký thành viên | 1 |
| 2b | Tạo và quản lý tài khoản thành viên (5.4) | 2a |
| 3 | Thu hồi liên kết, bộ lọc, tên mục | 1 |

Mỗi bước là một PR riêng, tự chạy được.

**Khi triển khai bước 1:** Quản lý nào chưa có vai trò "Quản trị drive" sẽ thấy trang trống. Admin cần
gán drive cho họ trước. Không bước nào có migration nên quay lui chỉ cần trả lại code cũ.

## 9. Rủi ro

- **Chiếm tài khoản thành viên:** Quản lý đặt lại được mật khẩu của mọi thành viên trong drive (5.4). Giảm
  nhẹ bằng 3.4 và nhật ký; admin nên cân nhắc trước khi thêm một người vào drive.
- **Di chuyển thư mục (lỗi có sẵn, đã sửa ở PR 90, `4484fdd`):** trước đó `folders::update` không kiểm tra quyền ở thư mục
  đích và không gán lại role; `files::update` thì có kiểm tra. Hệ quả: người dùng đẩy được thư mục của
  họ vào drive bất kỳ, và người có quyền sửa đưa được thư mục ra khỏi drive, thoát khỏi phạm vi của
  Quản lý. Nên sửa riêng, tốt nhất trước bước 2.
- **Gán quyền theo cây lớn:** thêm hoặc gỡ thành viên ghi role cho từng thư mục con. Drive nhiều thư
  mục sẽ chậm, giống trang admin hiện nay.
- **Đổi quyền đồng thời:** admin nâng một người lên `admin` đúng lúc Quản lý gỡ họ thì có thể gỡ nhầm.
  Hiếm và có nhật ký, nên chấp nhận.

## 10. Quyết định

Hai đề xuất đầu đã được duyệt ngày 2026-12-24.

| Câu hỏi | Đề xuất |
| --- | --- |
| Quản lý có được xem IP đăng nhập không? | Không (3.5) |
| Quản lý có được cấp vai trò `admin` của drive không? | Không, chỉ admin (3.3) |
| Quản lý được sửa tài khoản nào? | Mọi thành viên trong drive, trừ `admin` của drive và người có vai trò toàn cục `manager` hoặc `admin` (5.4). Chốt ngày 2026-12-25 |
| **Chờ xác nhận:** Ai được thêm tài khoản có sẵn vào drive? | Chỉ admin (3.4), thay cho "thêm bằng username" đã duyệt ngày 2026-12-24. Đã làm theo phương án này |
