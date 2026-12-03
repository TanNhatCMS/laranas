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
