//! WebDAV của lớp tương thích Nextcloud (`/remote.php/dav`, docs/spec-nextcloud-compat.md NC-4…NC-14).
//!
//! Method WebDAV đến request dưới dạng `POST` kèm method gốc trong extension
//! `DavMethod` (xem `http::middleware::dav_methods`); mọi hàm ở đây nhận method đã khôi phục.

pub mod access;
pub mod download;
pub mod files;
pub mod ops;
pub mod paths;
pub mod props;
pub mod search;
pub mod trashbin;
pub mod uploads;
pub mod versions;
pub mod write;
pub mod xml;

use super::errors::CompatError;

/// Mục dưới `/remote.php/dav` mà một path chỉ tới.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resource {
    /// `/remote.php/dav`
    Root,
    /// `files/{user}/{path…}`
    Files { user: String, path: Vec<String> },
    /// `uploads/{user}/{key}/{…}` — tải lên chia mảnh kiểu cũ.
    Uploads {
        user: String,
        key: String,
        rest: Vec<String>,
    },
    /// `trashbin/{user}/{…}`
    Trashbin { user: String, rest: Vec<String> },
    /// `versions/{user}/{…}`
    Versions { user: String, rest: Vec<String> },
    /// `comments/files/{fileId}/{…}` (NC-17): bình luận của một file.
    Comments { file_id: String, rest: Vec<String> },
}

impl Resource {
    /// Tách path sau `/remote.php/dav`, giải mã từng đoạn. Collection khác (`avatars`,
    /// `principals`…) và đoạn mã hóa sai đều ra 404.
    pub fn parse(path: &str) -> Result<Self, CompatError> {
        // Router đã percent-decode `{*path}`: không decode lần hai (tên chứa `%` sẽ hỏng).
        let segments: Vec<String> = path
            .split('/')
            .filter(|segment| !segment.is_empty())
            .map(str::to_string)
            .collect();
        let (first, rest) = match segments.split_first() {
            Some(split) => split,
            None => return Ok(Self::Root),
        };
        if first == "comments" {
            // comments/files/{fileId}[/{commentId}]
            let (collection, tail) = rest.split_first().ok_or_else(paths::not_found)?;
            if collection != "files" {
                return Err(paths::not_found());
            }
            let (file_id, after) = tail.split_first().ok_or_else(paths::not_found)?;
            return Ok(Self::Comments {
                file_id: file_id.clone(),
                rest: after.to_vec(),
            });
        }
        let (user, tail) = match rest.split_first() {
            Some((user, tail)) => (user.clone(), tail.to_vec()),
            None => return Err(paths::not_found()),
        };
        Ok(match first.as_str() {
            "files" => Self::Files { user, path: tail },
            "uploads" => Self::Uploads {
                user,
                key: tail.first().ok_or_else(paths::not_found)?.clone(),
                rest: tail.split_at(1).1.to_vec(),
            },
            "trashbin" => Self::Trashbin { user, rest: tail },
            "versions" => Self::Versions { user, rest: tail },
            _ => return Err(paths::not_found()),
        })
    }
}

/// Đặt trước mọi href của một request: client tách href theo URL gốc nó đã gọi, nên href
/// phải tuyệt đối và bắt đầu đúng bằng origin + `/remote.php/dav`.
#[derive(Debug, Clone)]
pub struct HrefBase {
    pub origin: String,
    /// `{user}` client đặt trong URL — tên đăng nhập đã cấp cho nó.
    pub login: String,
}

impl HrefBase {
    pub fn files(&self, segments: &[String], is_folder: bool) -> String {
        let mut href = format!("{}/remote.php/dav/files/{}", self.origin, self.login);
        for segment in segments {
            href.push('/');
            href.push_str(&paths::percent_encode(segment));
        }
        if is_folder {
            href.push('/');
        }
        href
    }
}
