//! Gốc `/remote.php/dav`: client thăm dò bằng `OPTIONS` và `HEAD` ngay khi đăng nhập.

use laravel::http::{Method, Request, Response};
use laravel::prelude::*;

use crate::services::nextcloud::dav::xml::{DavResponse, PropName, PropValue, multistatus};
use crate::services::nextcloud::errors::CompatError;

/// Client đọc `Allow` để biết server làm được gì: thiếu `SEARCH` thì nó tắt cả Yêu thích,
/// Gần đây, Ảnh và tìm trong thư mục.
pub(super) const ALLOW: &str =
    "OPTIONS, GET, HEAD, POST, PUT, DELETE, PROPFIND, PROPPATCH, COPY, MOVE, MKCOL, LOCK, UNLOCK, SEARCH, REPORT";

pub fn handle(method: &Method, request: &Request) -> laravel::Result<Response> {
    match method.as_str() {
        "OPTIONS" => Ok(""
            .with_header("dav", "1, 3, 5")
            .with_header("allow", ALLOW)
            .with_header("ms-author-via", "DAV")),
        "GET" | "HEAD" => Ok("".with_header("dav", "1, 3, 5")),
        "PROPFIND" => {
            let root = DavResponse {
                href: format!("{}/remote.php/dav/", request.origin()),
                found: vec![
                    (PropName::dav("resourcetype"), PropValue::Collection),
                    (PropName::dav("displayname"), PropValue::Empty),
                ],
                missing: Vec::new(),
            };
            Ok(crate::services::nextcloud::dav::files::multistatus_response(
                multistatus(&[root]),
            ))
        }
        _ => Err(CompatError::MethodNotAllowed.into()),
    }
}
