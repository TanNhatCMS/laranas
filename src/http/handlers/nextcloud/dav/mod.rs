//! Lớp DAV: bộ điều phối và các collection của `/remote.php/dav`.

pub mod comments;
pub mod files;
pub mod root;

use laravel::auth::Authenticated;
use laravel::prelude::*;

use crate::http::middleware::DavMethod;
use crate::models::{AppToken, User};
use crate::services::nextcloud::dav::{HrefBase, Resource, paths, search, trashbin, uploads, versions};

/// `any /remote.php/dav`.
pub async fn root(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    dispatch(user, "", &request).await
}

/// `any /remote.php/dav/{*path}`.
pub async fn nested(
    Authenticated(user): Authenticated<User>,
    Params(path): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    dispatch(user, &path, &request).await
}

/// Khôi phục method WebDAV client gửi (đã bị đổi thành `POST`) rồi chuyển cho đúng collection.
async fn dispatch(user: User, path: &str, request: &Request) -> laravel::Result<Response> {
    let method = request
        .extension::<DavMethod>()
        .cloned()
        .map_or_else(|| request.method().clone(), |dav| dav.0);
    let base = HrefBase {
        origin: request.origin(),
        login: user.username.clone(),
    };
    match Resource::parse(path)? {
        Resource::Root if method.as_str() == "SEARCH" => search::handle(&user, request).await,
        Resource::Root => root::handle(&method, request),
        Resource::Files { user: owner, path } => {
            owns_path(&user, request, &owner)?;
            files::handle(&user, &owner, &path, &method, request, &base).await
        }
        Resource::Uploads { user: owner, key, rest } => {
            owns_path(&user, request, &owner)?;
            uploads::handle(&user, &key, &rest, &method, request).await
        }
        Resource::Trashbin { user: owner, rest } => {
            owns_path(&user, request, &owner)?;
            trashbin::handle(&user, &owner, &rest, &method, request).await
        }
        // Path versions bắt đầu bằng `{fileId}` (NC-14), không phải `{user}`: quyền đọc file
        // do service kiểm (role + read trên thư mục chứa), không qua owns_path.
        Resource::Versions { user: file_id, rest } => versions::handle(&user, &file_id, &rest, &method, request).await,
        Resource::Comments { file_id, rest } => comments::handle(&user, &file_id, &rest, &method, request).await,
    }
}

/// `{user}` trong URL phải là tên đã cấp cho client: username hiện tại, hoặc tên lúc cấp
/// token nếu admin đã đổi username sau đó.
fn owns_path(user: &User, request: &Request, owner: &str) -> laravel::Result<()> {
    let issued = request
        .extension::<AppToken>()
        .is_some_and(|token| token.login_name == owner);
    if owner != user.username && !issued {
        return Err(paths::not_found().into());
    }
    Ok(())
}
