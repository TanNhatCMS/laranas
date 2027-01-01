//! Liệt kê và thao tác trên `files/{user}/{path}` (docs/spec-nextcloud-compat.md NC-4…NC-10).

use laravel::prelude::*;

use super::HrefBase;
use super::access::Access;
use super::paths::Target;
use super::props::{Item, Listing};
use super::xml::{DavResponse, NS_DAV, PropValue, Requested, multistatus};
use crate::models::{File, Folder};

/// Header `Depth` của request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    Zero,
    One,
}

impl Depth {
    /// `0`, `1`; `infinity` và giá trị khác đều coi như 1 (client chỉ dùng 0 và 1).
    pub fn parse(value: Option<&str>) -> Self {
        match value.map(str::trim) {
            Some("0") => Self::Zero,
            _ => Self::One,
        }
    }
}

/// Phản hồi `207 Multi-Status`.
pub fn multistatus_response(body: String) -> Response {
    body.with_status(207)
        .with_header("content-type", "application/xml; charset=utf-8")
        .with_header("dav", "1, 3, 5")
}

/// Multistatus của một `PROPFIND`. Mục đầu tiên là mục được yêu cầu — client dựa vào đó.
/// `segments` là chính path client gọi (đã giải mã), dùng để dựng href.
pub async fn propfind(
    access: Access,
    target: &Target,
    segments: &[String],
    depth: Depth,
    requested: &Requested,
    base: &HrefBase,
) -> laravel::Result<Response> {
    let mut items: Vec<(Item, Vec<String>, bool)> = Vec::new();
    match target {
        Target::Root => {
            let entries = access.root_entries().await?;
            let home_id = if access.is_admin {
                Folder::home().await?.map(|home| home.id)
            } else {
                None
            };
            let listed: Vec<_> = entries
                .iter()
                .map(|entry| (Item::Folder(entry.folder.clone()), vec![entry.name.clone()], true))
                .collect();
            let files = access.root_files().await?;
            let shared: Vec<_> = files
                .iter()
                .map(|entry| (Item::File(entry.file.clone()), vec![entry.name.clone()], false))
                .collect();
            let root = Item::Root {
                home_id,
                entries,
                files,
            };
            items.push((root, Vec::new(), true));
            if depth == Depth::One {
                items.extend(listed);
                items.extend(shared);
            }
        }
        Target::Folder(folder) => {
            items.push((Item::Folder(folder.clone()), segments.to_vec(), true));
            if depth == Depth::One {
                // Chỉ liệt kê folder con user đi vào được, để client không mở phải mục 404.
                for child in Folder::children_alive(folder.id).await? {
                    if access.can_enter(&child) {
                        items.push((Item::Folder(child.clone()), joined(segments, &child.name), true));
                    }
                }
                for file in File::alive_in_folder(folder.id).await? {
                    // File kiểu `link` là lối tắt của web, client không mở được.
                    if file.file_type != "link" {
                        let name = file.name.clone().unwrap_or_default();
                        items.push((Item::File(file), joined(segments, &name), false));
                    }
                }
            }
        }
        Target::File(file) => items.push((Item::File(file.clone()), segments.to_vec(), false)),
    }
    let listing = Listing::load(access, items.iter().map(|(item, _, _)| item)).await?;
    let responses: Vec<DavResponse> = items
        .into_iter()
        .map(|(item, path, is_folder)| {
            let mut response = DavResponse {
                href: base.files(&path, is_folder),
                ..Default::default()
            };
            listing.fill(&mut response, &item, requested);
            // Tên client nhìn thấy là đoạn cuối của path nó gọi (gốc member có thể có hậu
            // số ` (2)` trong khi `folder.name` trong DB không có).
            if let Some(name) = path.last()
                && let Some((_, value)) = response
                    .found
                    .iter_mut()
                    .find(|(prop, _)| prop.ns == NS_DAV && prop.name == "displayname")
            {
                *value = PropValue::Text(name.clone());
            }
            response
        })
        .collect();
    Ok(multistatus_response(multistatus(&responses)))
}

fn joined(prefix: &[String], name: &str) -> Vec<String> {
    let mut path = prefix.to_vec();
    path.push(name.to_string());
    path
}
