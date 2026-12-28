use laravel::http::{Method, Next, middleware};
use laravel::prelude::*;

/// Tiền tố của mọi URL WebDAV trong lớp tương thích Nextcloud.
pub const DAV_PREFIX: &str = "/remote.php/dav";

/// Method WebDAV mà client gửi, giữ lại sau khi [dav_methods] đổi request thành `POST` —
/// router của framework chỉ nhận các method HTTP chuẩn. Handler đọc lại bằng
/// `request.extension::<DavMethod>()`; method thật của request lúc đó là `POST`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DavMethod(pub Method);

/// Đổi method WebDAV (`PROPFIND`, `MKCOL`, `MOVE`…) dưới `/remote.php/dav` thành `POST` và
/// giữ method gốc trong request extension. Request ngoài tiền tố đó không bị đụng tới, nên
/// một method lạ ở nơi khác vẫn nhận 405 như trước.
#[middleware]
pub async fn dav_methods(request: Request, next: Next) -> Response {
    let method = request.method().clone();
    if is_dav_method(&method) && is_dav_path(request.path()) {
        let mut http = request.into_http();
        *http.method_mut() = Method::POST;
        http.extensions_mut().insert(DavMethod(method));
        return next.run(Request::from_http(http)).await;
    }
    next.run(request).await
}

pub fn is_dav_path(path: &str) -> bool {
    path == DAV_PREFIX || path.starts_with(&format!("{DAV_PREFIX}/"))
}

/// Method ngoài bộ chuẩn của router: GET, HEAD, POST, PUT, PATCH, DELETE, OPTIONS, TRACE, CONNECT.
fn is_dav_method(method: &Method) -> bool {
    !matches!(
        method.as_str(),
        "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS" | "TRACE" | "CONNECT"
    )
}
