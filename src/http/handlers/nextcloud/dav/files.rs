//! Collection `files/{user}/{path}`: mỗi method WebDAV một handler.

use laravel::http::{Method, Response};
use laravel::prelude::*;

use crate::models::User;
use crate::services::nextcloud::dav::access::Access;
use crate::services::nextcloud::dav::download;
use crate::services::nextcloud::dav::files::{self, Depth};
use crate::services::nextcloud::dav::ops;
use crate::services::nextcloud::dav::paths::Target;
use crate::services::nextcloud::dav::search;
use crate::services::nextcloud::dav::{HrefBase, paths, write, xml};
use crate::services::nextcloud::errors::CompatError;

pub async fn handle(
    user: &User,
    owner: &str,
    segments: &[String],
    method: &Method,
    request: &Request,
    base: &HrefBase,
) -> laravel::Result<Response> {
    match method.as_str() {
        "OPTIONS" => Ok(""
            .with_header("dav", "1, 3, 5")
            .with_header("allow", super::root::ALLOW)),
        "PROPFIND" => propfind(user, segments, request, base).await,
        "GET" | "HEAD" => download(user, segments, request).await,
        "PUT" => write::put(user, segments, request).await,
        "MKCOL" => write::mkcol(user, segments, request).await,
        "SEARCH" => search::handle(user, request).await,
        "DELETE" | "MOVE" | "COPY" | "PROPPATCH" => {
            let access = Access::load(user).await?;
            let target = paths::resolve(&access, segments).await?;
            match method.as_str() {
                "DELETE" => ops::destroy(&access, target).await,
                "MOVE" => ops::move_item(request, &access, target, segments, owner).await,
                "COPY" => ops::copy_item(request, &access, target, owner).await,
                _ => ops::favorite(request, &access, &target, segments, !matches!(target, Target::File(_))).await,
            }
        }
        _ => Err(CompatError::MethodNotAllowed.into()),
    }
}

/// `PROPFIND` (NC-4): 207 multistatus; mục không có hoặc không đọc được → 404.
async fn propfind(user: &User, segments: &[String], request: &Request, base: &HrefBase) -> laravel::Result<Response> {
    let depth = Depth::parse(request.header("depth"));
    let requested = xml::parse_propfind(request.content().map_or(&[], |bytes| bytes.as_ref()))?;
    let access = Access::load(user).await?;
    let target = paths::resolve(&access, segments).await?;
    files::propfind(access, &target, segments, depth, &requested, base).await
}

/// `GET`/`HEAD` tải xuống (NC-5).
async fn download(user: &User, segments: &[String], request: &Request) -> laravel::Result<Response> {
    let access = Access::load(user).await?;
    let target = paths::resolve(&access, segments).await?;
    download::respond(request, &access, target).await
}
