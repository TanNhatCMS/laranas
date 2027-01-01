//! Comment tren file va `@username` mention (Req 12.1, 12.2, 15.1).
//!
//! - `post`: luu comment (tac gia, file, thoi diem) roi ghi mention. Mention
//!   chi duoc ghi trong luc comment duoc dang (`comment_posted`), cung
//!   `db::transaction` voi comment, nen khong co mention nao ma khong co
//!   comment tuong ung.
//! - Mention chi ghi cho user ton tai VA co quyen doc file (cung quy tac
//!   `access_grants::file_permissions`: admin, quan he tren file, hoac tren folder
//!   cha). `@username` khong khop user, hoac user khong co quyen, bi bo qua.
//! - Quyen dang / xem comment: quyen `read` tren file (Req 12.1).
use std::collections::HashSet;

use laravel::db;
use laravel::time::Timestamp;

use crate::models::{File, User};
use crate::services::access_grants::file_permissions;

/// Do dai toi da cua noi dung comment (ky tu).
pub const MAX_BODY_CHARS: usize = 5_000;

/// Mot comment kem tac gia va cac user duoc mention.
#[derive(Debug, Clone)]
pub struct CommentView {
    pub id: u64,
    pub file_id: u64,
    pub user_id: u64,
    pub author_name: String,
    pub author_username: String,
    pub body: String,
    pub created_at: Timestamp,
    pub mentions: Vec<MentionedUser>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MentionedUser {
    pub id: u64,
    pub username: String,
}

#[derive(Debug)]
pub enum CommentError {
    /// Noi dung rong (sau khi cat khoang trang).
    EmptyBody,
    /// Noi dung vuot `MAX_BODY_CHARS`.
    BodyTooLong,
    Db(laravel::Error),
}

impl From<laravel::Error> for CommentError {
    fn from(err: laravel::Error) -> Self {
        Self::Db(err)
    }
}

fn is_username_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '.'
}

/// Cac `@username` trong noi dung, theo thu tu xuat hien, khong trung.
/// `@` phai dung dau chuoi hoac sau mot ky tu khong thuoc username (de
/// `a@b.com` khong tinh la mention). Username la day `[A-Za-z0-9_.]` (cung
/// tap ky tu cua `validate::check_username`); dau `.` o cuoi (dau cau) bi cat.
pub fn parse_mentions(body: &str) -> Vec<String> {
    let chars: Vec<char> = body.chars().collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '@' && (i == 0 || !is_username_char(chars[i - 1])) {
            let mut j = i + 1;
            while j < chars.len() && is_username_char(chars[j]) {
                j += 1;
            }
            let name: String = chars[i + 1..j].iter().collect();
            let name = name.trim_end_matches('.');
            if !name.is_empty() && seen.insert(name.to_string()) {
                out.push(name.to_string());
            }
            i = j.max(i + 1);
        } else {
            i += 1;
        }
    }
    out
}

/// User co quyen doc file (Req 12.1, 12.2).
pub async fn can_read_file(user_id: u64, file: &File) -> laravel::Result<bool> {
    Ok(file_permissions(user_id, file).await?.read)
}

pub struct CommentService;

impl CommentService {
    /// Dang comment (Req 12.1) va ghi mention (Req 12.2). Goi sau khi da kiem
    /// tra quyen `read` cua tac gia tren file.
    pub async fn post(author: &User, file: &File, body: &str) -> Result<CommentView, CommentError> {
        let body = body.trim();
        if body.is_empty() {
            return Err(CommentError::EmptyBody);
        }
        if body.chars().count() > MAX_BODY_CHARS {
            return Err(CommentError::BodyTooLong);
        }
        let mentions = Self::resolve_mentions(file, body).await?;
        let file_id = file.id;
        let author_id = author.id;
        let now: Timestamp = laravel::now().into();
        let body_text = body.to_string();
        let comment_id = db::transaction(async |_tx| {
            let id = db::query!(
                "INSERT INTO comments (file_id, user_id, body, created_at, updated_at) \
                 VALUES ({file_id}, {author_id}, {body_text}, {now}, {now}) RETURNING id"
            )
            .scalar::<u64>()
            .await?
            .ok_or_else(|| laravel::Error::msg("Không lưu được bình luận."))?;
            // comment_posted: mention chi ton tai cho comment vua duoc luu.
            for mention in &mentions {
                let mentioned = mention.id;
                db::query!(
                    "INSERT INTO comment_mentions (comment_id, mentioned_user_id, created_at) \
                     VALUES ({id}, {mentioned}, {now})"
                )
                .insert()
                .await?;
            }
            Ok(id)
        })
        .await?;
        Ok(CommentView {
            id: comment_id,
            file_id,
            user_id: author_id,
            author_name: author.name.clone(),
            author_username: author.username.clone(),
            body: body.to_string(),
            created_at: now,
            mentions,
        })
    }

    /// `@username` trong `body` -> user ton tai va co quyen doc file.
    async fn resolve_mentions(file: &File, body: &str) -> laravel::Result<Vec<MentionedUser>> {
        let mut out = Vec::new();
        for name in parse_mentions(body) {
            let Some(user) = User::query().filter(User::username.eq(name.as_str())).first().await? else {
                continue;
            };
            if can_read_file(user.id, file).await? {
                out.push(MentionedUser {
                    id: user.id,
                    username: user.username,
                });
            }
        }
        Ok(out)
    }

    /// Comment cua file, cu nhat truoc (`created_at`, `id` tang dan).
    pub async fn list(file_id: u64) -> laravel::Result<Vec<CommentView>> {
        let rows = db::query!(
            "SELECT c.id, c.file_id, c.user_id, c.body, c.created_at, u.name, u.username \
             FROM comments c JOIN users u ON u.id = c.user_id \
             WHERE c.file_id = {file_id} ORDER BY c.created_at ASC, c.id ASC"
        )
        .select()
        .await?;
        let mut out = Vec::with_capacity(rows.len());
        for row in &rows {
            let id: u64 = row.try_get("id")?;
            out.push(CommentView {
                id,
                file_id: row.try_get("file_id")?,
                user_id: row.try_get("user_id")?,
                author_name: row.try_get("name")?,
                author_username: row.try_get("username")?,
                body: row.try_get("body")?,
                created_at: row.try_get("created_at")?,
                mentions: Self::mentions_of(id).await?,
            });
        }
        Ok(out)
    }

    async fn mentions_of(comment_id: u64) -> laravel::Result<Vec<MentionedUser>> {
        let rows = db::query!(
            "SELECT u.id, u.username FROM comment_mentions m JOIN users u ON u.id = m.mentioned_user_id \
             WHERE m.comment_id = {comment_id} ORDER BY m.id ASC"
        )
        .select()
        .await?;
        rows.iter()
            .map(|row| {
                Ok(MentionedUser {
                    id: row.try_get("id")?,
                    username: row.try_get("username")?,
                })
            })
            .collect()
    }

    /// Đánh dấu `user_id` đã đọc hết bình luận của `file_id` (mốc = bây giờ).
    pub async fn mark_read(user_id: u64, file_id: u64) -> laravel::Result<()> {
        let now: Timestamp = laravel::now().into();
        db::query!(
            "INSERT INTO comment_read_markers (user_id, file_id, read_at, created_at, updated_at)              VALUES ({user_id}, {file_id}, {now}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)              ON CONFLICT (user_id, file_id) DO UPDATE SET read_at = excluded.read_at, updated_at = CURRENT_TIMESTAMP"
        )
        .insert()
        .await?;
        Ok(())
    }

    /// Số bình luận của mỗi file mới hơn dấu đọc của `user_id` (`file_id -> count`);
    /// file chưa có dấu đọc thì tính tất cả bình luận.
    pub async fn unread_counts(user_id: u64, file_ids: &[u64]) -> laravel::Result<std::collections::HashMap<u64, i64>> {
        if file_ids.is_empty() {
            return Ok(std::collections::HashMap::new());
        }
        let rows = db::query!(
            "SELECT c.file_id AS file_id, COUNT(*) AS unread FROM comments c              LEFT JOIN comment_read_markers m ON m.file_id = c.file_id AND m.user_id = {user_id}              WHERE c.file_id IN ({...file_ids}) AND (m.read_at IS NULL OR c.created_at > m.read_at)              GROUP BY c.file_id"
        )
        .select()
        .await?;
        let mut out = std::collections::HashMap::new();
        for row in &rows {
            out.insert(row.try_get::<u64>("file_id")?, row.try_get::<i64>("unread")?);
        }
        Ok(out)
    }

    /// Xóa một bình luận: chỉ tác giả hoặc admin toàn cục. `false` khi không có bình luận
    /// đó (hoặc không phải của tác giả). Gọi sau khi đã kiểm quyền đọc file.
    pub async fn delete(actor: &User, comment_id: u64, is_admin: bool) -> Result<bool, CommentError> {
        let owner = db::query!("SELECT user_id FROM comments WHERE id = {comment_id}")
            .scalar::<u64>()
            .await?;
        let Some(owner_id) = owner else {
            return Ok(false);
        };
        if owner_id != actor.id && !is_admin {
            return Ok(false);
        }
        let deleted = db::query!("DELETE FROM comments WHERE id = {comment_id}")
            .update()
            .await?;
        Ok(deleted > 0)
    }
}
