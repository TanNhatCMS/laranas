mod bearer_skips_forgery;
#[path = "dav_methods.rs"]
mod dav_methods_module;
mod force_json_accept;
mod handle_inertia_requests;
#[path = "require_admin.rs"]
mod require_admin_module;
#[path = "require_manager_or_admin.rs"]
mod require_manager_or_admin_module;
#[path = "watch_access.rs"]
mod watch_access_module;

pub use bearer_skips_forgery::BearerSkipsForgery;
pub use dav_methods_module::{DAV_PREFIX, DavMethod, dav_methods, is_dav_path};
pub use force_json_accept::ForceJsonAccept;
pub use handle_inertia_requests::HandleInertiaRequests;
// Ten module va ten fn giong nhau (`require_admin`) gay xung dot E0255
// neu `mod require_admin;` + `pub use require_admin::require_admin;`
// cung nam trong mod nay — doi ten module o day, fn giu nguyen.
pub use require_admin_module::require_admin;
pub use require_manager_or_admin_module::require_manager_or_admin;
pub use watch_access_module::{ACTOR_ID, CLIENT_IP, watch_access};
