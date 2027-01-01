//! Quyền hệ thống: danh mục cố định các quyền mở từng phần khu quản trị cho người không phải admin.
//! Tách hẳn với quyền thư mục (`Folder.{id}.*`), vốn chỉ đổi qua chia sẻ thư mục và drive.

use std::collections::BTreeSet;

use crate::services::permissions;
use crate::services::role_policy::{GlobalRole, RolePolicy};

pub const USERS_VIEW: &str = "users.view";
pub const USERS_MANAGE: &str = "users.manage";
pub const DRIVES_VIEW: &str = "drives.view";
pub const DRIVES_MANAGE: &str = "drives.manage";
pub const DISKS_VIEW: &str = "disks.view";
pub const AUDIT_VIEW: &str = "audit.view";
pub const LOGINS_VIEW: &str = "logins.view";
pub const MAINTENANCE_VIEW: &str = "maintenance.view";
pub const MAINTENANCE_RUN: &str = "maintenance.run";
pub const REDIRECTS_VIEW: &str = "redirects.view";
pub const REDIRECTS_MANAGE: &str = "redirects.manage";
pub const HEALTH_VIEW: &str = "health.view";

#[derive(Debug, Clone, Copy)]
pub struct SystemPermission {
    pub name: &'static str,
    pub group: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    /// Quyền được cấp kèm (quản lý thì đương nhiên xem được).
    pub implies: Option<&'static str>,
}

const fn entry(
    name: &'static str,
    group: &'static str,
    label: &'static str,
    description: &'static str,
    implies: Option<&'static str>,
) -> SystemPermission {
    SystemPermission {
        name,
        group,
        label,
        description,
        implies,
    }
}

/// Không có quyền quản lý ổ đĩa: ai gắn được đường dẫn bất kỳ trên máy chủ thì đọc được cả khóa bí
/// mật, tức là tự nâng lên admin. Việc đó luôn thuộc admin.
pub const CATALOG: &[SystemPermission] = &[
    entry(
        USERS_VIEW,
        "Người dùng",
        "Xem người dùng",
        "Xem danh sách tài khoản, thư mục và dung lượng của từng người.",
        None,
    ),
    entry(
        USERS_MANAGE,
        "Người dùng",
        "Quản lý người dùng",
        "Tạo, sửa, đặt lại mật khẩu, khóa, xóa và đặt hạn mức cho tài khoản thường.",
        Some(USERS_VIEW),
    ),
    entry(
        DRIVES_VIEW,
        "Drive dùng chung",
        "Xem drive dùng chung",
        "Xem danh sách drive, dung lượng và thành viên.",
        None,
    ),
    entry(
        DRIVES_MANAGE,
        "Drive dùng chung",
        "Quản lý drive dùng chung",
        "Tạo drive, đặt hạn mức và đổi thành viên của mọi drive, kể cả thêm chính mình.",
        Some(DRIVES_VIEW),
    ),
    entry(
        DISKS_VIEW,
        "Ổ đĩa",
        "Xem ổ đĩa",
        "Xem tình trạng và dung lượng các ổ lưu trữ.",
        None,
    ),
    entry(
        AUDIT_VIEW,
        "Giám sát",
        "Xem nhật ký kiểm toán",
        "Xem mọi hoạt động được ghi lại, kèm địa chỉ IP của người đổi quyền.",
        None,
    ),
    entry(
        LOGINS_VIEW,
        "Giám sát",
        "Xem lượt đăng nhập",
        "Xem lượt đăng nhập của mọi người, kèm địa chỉ IP.",
        None,
    ),
    entry(
        HEALTH_VIEW,
        "Giám sát",
        "Xem sức khỏe hệ thống",
        "Xem kết quả kiểm tra sức khỏe của máy chủ.",
        None,
    ),
    entry(
        MAINTENANCE_VIEW,
        "Vận hành",
        "Xem bảo trì dữ liệu",
        "Xem lịch sử các tác vụ bảo trì.",
        None,
    ),
    entry(
        MAINTENANCE_RUN,
        "Vận hành",
        "Chạy bảo trì dữ liệu",
        "Chạy ngay các tác vụ bảo trì.",
        Some(MAINTENANCE_VIEW),
    ),
    entry(
        REDIRECTS_VIEW,
        "Vận hành",
        "Xem quy tắc chuyển hướng",
        "Xem danh sách quy tắc chuyển hướng.",
        None,
    ),
    entry(
        REDIRECTS_MANAGE,
        "Vận hành",
        "Quản lý quy tắc chuyển hướng",
        "Thêm, sửa và xóa quy tắc chuyển hướng.",
        Some(REDIRECTS_VIEW),
    ),
];

pub fn find(name: &str) -> Option<&'static SystemPermission> {
    CATALOG.iter().find(|permission| permission.name == name)
}

/// Tạo các quyền trong danh mục còn thiếu ở bảng `permissions`.
pub async fn ensure_catalog() -> laravel::Result<()> {
    let existing: BTreeSet<String> = permissions::list_permissions(None)
        .await?
        .into_iter()
        .map(|permission| permission.name)
        .collect();
    for permission in CATALOG {
        if !existing.contains(permission.name) {
            permissions::ensure_permission(permission.name).await?;
        }
    }
    Ok(())
}

/// Quyền hệ thống hiệu lực của một người: qua vai trò, gán thêm, và quyền kèm theo.
pub struct SystemAccess {
    role: GlobalRole,
    granted: BTreeSet<&'static str>,
}

impl SystemAccess {
    pub async fn of(user_id: u64) -> laravel::Result<Self> {
        let role = RolePolicy::role_of(user_id).await?;
        let mut granted = BTreeSet::new();
        if role == GlobalRole::Admin {
            granted.extend(CATALOG.iter().map(|permission| permission.name));
        } else {
            let names: Vec<String> = CATALOG.iter().map(|permission| permission.name.to_owned()).collect();
            for name in permissions::granted_among(user_id, &names).await? {
                if let Some(permission) = find(&name) {
                    granted.insert(permission.name);
                    granted.extend(permission.implies);
                }
            }
        }
        Ok(Self { role, granted })
    }

    pub fn role(&self) -> GlobalRole {
        self.role
    }

    pub fn is_admin(&self) -> bool {
        self.role == GlobalRole::Admin
    }

    pub fn allows_any(&self, names: &[&str]) -> bool {
        self.is_admin() || names.iter().any(|name| self.granted.contains(name))
    }

    pub fn names(&self) -> Vec<&'static str> {
        self.granted.iter().copied().collect()
    }
}

pub async fn allows(user_id: u64, name: &str) -> laravel::Result<bool> {
    Ok(SystemAccess::of(user_id).await?.allows_any(&[name]))
}

/// Người không phải admin chỉ được sửa tài khoản thường: đặt lại mật khẩu của người có quyền cao hơn
/// (hoặc của quản trị drive) đồng nghĩa với chiếm luôn quyền đó.
pub async fn may_manage_account(actor_id: u64, target_id: u64) -> laravel::Result<bool> {
    if SystemAccess::of(actor_id).await?.is_admin() {
        return Ok(true);
    }
    let target = SystemAccess::of(target_id).await?;
    Ok(target.role == GlobalRole::Member
        && target.granted.is_empty()
        && RolePolicy::managed_drive_ids(target_id).await?.is_empty())
}
