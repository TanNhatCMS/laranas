/// Chuoi tieng Viet goc (`lang/en/messages.php` cua app PHP chi co ban
/// tieng Anh cua Laravel, khong co `lang/vi/` du code goi `__('messages.…')`;
/// cac chuoi duoi day lay dung nghia cac chuoi da xuat hien trong controller
/// goc). Ham nhan `attribute` de ghep nhu `__('messages.required',
/// ['attribute' => '...'])`.
pub fn required(attribute: &str) -> String {
    format!("Trường {attribute} là bắt buộc.")
}

pub fn unique(attribute: &str) -> String {
    format!("{attribute} đã tồn tại.")
}

pub fn regex(attribute: &str) -> String {
    format!("{attribute} không đúng định dạng.")
}

pub fn min(attribute: &str, min: usize) -> String {
    format!("{attribute} phải có ít nhất {min} ký tự.")
}

pub fn max(attribute: &str, max: usize) -> String {
    format!("{attribute} không được vượt quá {max} ký tự.")
}

pub fn confirmed(attribute: &str) -> String {
    format!("{attribute} không khớp.")
}

pub fn in_list(attribute: &str) -> String {
    format!("{attribute} đã chọn không hợp lệ.")
}

pub fn numeric(attribute: &str) -> String {
    format!("{attribute} phải là số.")
}

pub fn exists(attribute: &str) -> String {
    format!("{attribute} đã chọn không hợp lệ.")
}

pub fn not_found(attribute: &str) -> String {
    format!("Không tìm thấy {attribute}.")
}

pub fn permission_denied() -> String {
    "Bạn không có quyền thực hiện hành động này.".to_string()
}

pub fn credentials() -> String {
    "Thông tin đăng nhập không đúng.".to_string()
}

pub fn token_expired() -> String {
    "Phiên đăng nhập đã hết hạn, vui lòng đăng nhập lại.".to_string()
}

pub fn role_name_has_dot() -> String {
    "Tên vai trò không được chứa dấu chấm.".to_string()
}

pub fn role_name_reserved() -> String {
    "Tên này dành riêng cho vai trò hệ thống.".to_string()
}

pub fn too_many_permissions(max: usize) -> String {
    format!("Mỗi vai trò chỉ gán được tối đa {max} quyền một lần.")
}

pub fn folder_role_permissions_locked() -> String {
    "Không thể đổi quyền của vai trò thư mục. Hãy quản lý thành viên của thư mục đó.".to_string()
}

pub fn permission_not_assignable() -> String {
    "Có quyền không tồn tại hoặc là quyền thư mục, không gán được cho vai trò.".to_string()
}

pub fn folder_move_cycle() -> String {
    "Không thể chuyển thư mục vào chính nó hoặc vào thư mục con của nó.".to_string()
}

pub fn last_admin() -> String {
    "Không thể gỡ quản trị viên cuối cùng của hệ thống.".to_string()
}

pub fn remote_cache_offline() -> String {
    "Ổ cache dùng cho các ổ từ xa đang ngoại tuyến. Hãy kiểm tra ổ có vai trò cache.".to_string()
}

/// `pinned`: the disk already trusts one certificate and the server showed another.
pub fn webdav_certificate(pinned: bool, fingerprint: &str) -> String {
    let shown = format!("Vân tay SHA-256 máy chủ đang dùng: {fingerprint}");
    if pinned {
        format!(
            "Chứng chỉ của máy chủ không khớp vân tay đã khai báo, nên LaraNAS chưa gửi mật khẩu. Nếu bạn không \
             đổi chứng chỉ trên NAS, có thể máy khác đang giả làm máy chủ này. {shown}"
        )
    } else {
        format!(
            "Chứng chỉ HTTPS của máy chủ không được tin cậy (thường là chứng chỉ tự ký của NAS, hoặc chứng chỉ không \
             khớp địa chỉ đang dùng), nên LaraNAS chưa gửi mật khẩu. Hãy so vân tay dưới đây với chứng chỉ trên NAS, \
             nếu khớp thì điền vào ô vân tay chứng chỉ; hoặc bật tự ghi nhớ chứng chỉ ở lần kết nối đầu. {shown}"
        )
    }
}

pub fn notification_ids_invalid() -> String {
    "Danh sách thông báo không hợp lệ (tối đa 100 id).".to_string()
}

pub fn disk_low_space_title(disk_name: &str) -> String {
    format!("Ổ đĩa {disk_name} sắp đầy")
}

pub fn disk_low_space_body(free_percent: f64) -> String {
    format!("Chỉ còn trống {free_percent:.1}% dung lượng.")
}

pub fn dashboard_widget_failed() -> String {
    "Không tải được mục này.".to_string()
}

pub fn invalid_role() -> String {
    "Vai trò không hợp lệ. Chỉ chấp nhận member, manager hoặc admin.".to_string()
}

pub fn updated(attribute: &str) -> String {
    format!("{attribute} đã được cập nhật.")
}

pub fn deleted(attribute: &str) -> String {
    format!("{attribute} đã được xóa.")
}

pub fn deleted_permanently(attribute: &str) -> String {
    format!("{attribute} đã được xóa vĩnh viễn.")
}

pub fn cannot_delete(attribute: &str) -> String {
    format!("Không thể xóa {attribute}.")
}

pub fn invalid_type(attribute: &str, ty: &str) -> String {
    format!("{attribute} phải là {ty}.")
}

pub fn array(attribute: &str) -> String {
    format!("{attribute} phải là một mảng.")
}

pub fn boolean(attribute: &str) -> String {
    format!("{attribute} phải là true hoặc false.")
}

pub fn user_removed_from_folder() -> String {
    "Người dùng đã được xóa khỏi thư mục.".to_string()
}

pub fn set_to_shortcut(attribute: &str) -> String {
    format!("Đã thêm {attribute} vào lối tắt.")
}

pub fn set_to_not_shortcut(attribute: &str) -> String {
    format!("Đã xóa {attribute} khỏi lối tắt.")
}

pub fn disk_not_found() -> String {
    "Không tìm thấy ổ đĩa.".to_string()
}

pub fn disk_has_thumbnails(count: i64) -> String {
    format!(
        "Ổ đĩa còn {count} thumbnail. Hãy bỏ ổ này khỏi MEDIA_DISK (nếu đang dùng) rồi di chuyển dữ liệu sang ổ khác trước."
    )
}

pub fn disk_name_required() -> String {
    "Tên ổ đĩa là bắt buộc.".to_string()
}

pub fn disk_config_incomplete(field: &str) -> String {
    format!("Cấu hình ổ đĩa thiếu {field}.")
}
pub fn disk_probe_failed(error: &str) -> String {
    format!("Không đọc/ghi được ổ đĩa: {error}")
}
pub fn disk_probe_slow(elapsed_ms: u128) -> String {
    format!("Ổ đĩa phản hồi chậm ({elapsed_ms} ms).")
}
pub fn disk_health_changed(name: &str, status: &str) -> String {
    format!("Ổ đĩa {name} chuyển sang trạng thái {status}.")
}
pub fn disk_unavailable() -> String {
    "Ổ đĩa hiện không khả dụng để ghi (đã tắt, chỉ đọc hoặc ngoại tuyến).".to_string()
}
pub fn disk_offline() -> String {
    "Ổ đĩa chứa tệp này đang ngoại tuyến, vui lòng thử lại sau.".to_string()
}
pub fn disk_insufficient_space(free: u64) -> String {
    format!("Ổ đĩa không đủ dung lượng trống (còn {free} byte).")
}
pub fn uploader_quota_full() -> String {
    "Không thể chuyển ra ngoài drive: người tải lên không còn đủ dung lượng cá nhân.".to_string()
}
pub fn migration_same_disk() -> String {
    "Ổ đĩa đích phải khác ổ đĩa nguồn.".to_string()
}
pub fn migration_already_active() -> String {
    "Ổ đĩa nguồn đang có một tác vụ di chuyển chưa hoàn tất.".to_string()
}
pub fn migration_insufficient_space(free: u64, required: u64) -> String {
    format!("Ổ đĩa đích không đủ dung lượng trống (còn {free} byte, cần {required} byte).")
}

/// Names the category only; the allowlist is never echoed.
pub fn invalid_query(kind: &str) -> String {
    match kind {
        "filters" | "filter" => "Tham số lọc (filter) không hợp lệ.",
        "sorts" | "sort" => "Tham số sắp xếp (sort) không hợp lệ.",
        "includes" | "include" => "Tham số include không hợp lệ.",
        "fields" | "field" => "Tham số fields không hợp lệ.",
        "paging" | "page" => "Tham số phân trang (paging) không hợp lệ.",
        _ => "Tham số truy vấn không hợp lệ.",
    }
    .to_string()
}

pub fn account_disabled() -> String {
    "Tài khoản đã bị khóa. Vui lòng liên hệ quản trị viên.".to_string()
}

pub fn account_lock_changed(locked: bool) -> &'static str {
    if locked {
        "Đã khóa tài khoản."
    } else {
        "Đã mở khóa tài khoản."
    }
}

pub fn share_link_ids(max: usize) -> String {
    format!("Trường ids phải là danh sách từ 1 đến {max} ID liên kết.")
}

pub fn share_links_revoked(revoked: usize, skipped: usize) -> String {
    if skipped == 0 {
        format!("Đã thu hồi {revoked} liên kết.")
    } else {
        format!("Đã thu hồi {revoked} liên kết, bỏ qua {skipped}.")
    }
}

pub fn drive_limit_reached(max: i64) -> String {
    format!("Bạn đã tạo đủ {max} drive. Hãy liên hệ admin nếu cần thêm.")
}

pub fn drive_creation_disabled() -> String {
    "Quản lý hiện không được tự tạo drive. Hãy liên hệ admin.".to_string()
}

pub fn drive_name_taken() -> String {
    "Tên này đã được dùng, có thể bởi một thư mục trong thùng rác. Hãy chọn tên khác.".to_string()
}

pub fn drive_purge_admin_only() -> String {
    "Chỉ admin được xóa vĩnh viễn drive dùng chung hoặc thư mục đang chứa nó.".to_string()
}

pub fn drive_root_not_movable() -> String {
    "Không thể di chuyển thư mục gốc của drive dùng chung hoặc thư mục đang chứa nó.".to_string()
}

pub fn unlock_before_removal() -> String {
    "Tài khoản đang bị khóa. Hãy mở khóa trước khi gỡ khỏi drive.".to_string()
}

pub fn cannot_lock_self() -> String {
    "Không thể tự khóa tài khoản của chính mình.".to_string()
}

pub fn login_blocked() -> String {
    "Đăng nhập bị chặn vì nghi ngờ bất thường. Vui lòng kiểm tra email để xác minh.".to_string()
}

pub fn too_many_login_attempts() -> String {
    "Quá nhiều lần đăng nhập thất bại. Vui lòng thử lại sau.".to_string()
}

pub fn page_expired() -> String {
    "Trang đã hết hạn. Vui lòng thử lại.".to_string()
}

/// Cursor `changes` cu hon moc da xoa (P6): client phai dong bo lai tu dau.
pub fn changes_cursor_expired() -> String {
    "Dữ liệu đồng bộ đã quá cũ. Hãy tải lại toàn bộ danh sách.".to_string()
}

pub fn disk_tier_invalid() -> String {
    "Tầng lưu trữ phải là hot hoặc cold.".to_string()
}

pub fn invalid_characters(field: &str) -> String {
    format!("{field} chứa ký tự không hợp lệ")
}
