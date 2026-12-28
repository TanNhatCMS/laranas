//! In-app notifications: a `database` notification channel that stores one row per recipient in
//! `notifications`, the notifications that use it, and the inbox queries behind the API and the
//! dashboard widget. Sent synchronously: the channel is a DB insert, so no queue worker is needed.
use laravel::db;
use laravel::notification;
use laravel::notification::Receives;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::models::User;
use crate::services::messages;

/// Longest `title` the `notifications.title` VARCHAR column holds.
const TITLE_MAX: usize = 255;
/// Most ids one mark-read request may carry.
pub const MARK_READ_MAX_IDS: usize = 100;

#[derive(Debug, Clone, Copy)]
pub struct Database;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatabaseMessage {
    pub kind: String,
    pub title: String,
    pub body: Option<String>,
    pub url: Option<String>,
}

#[notification::channel(name = "database")]
impl Database {
    async fn send(user_id: u64, message: DatabaseMessage) -> laravel::Result<()> {
        let now: Timestamp = laravel::now().into();
        let DatabaseMessage { kind, title, body, url } = message;
        db::query!(
            "INSERT INTO notifications (user_id, kind, title, body, url, created_at) \
             VALUES ({user_id}, {kind}, {title}, {body}, {url}, {now})"
        )
        .insert()
        .await?;
        Ok(())
    }

    fn check(message: &DatabaseMessage) -> laravel::Result<()> {
        if message.title.chars().count() > TITLE_MAX {
            return Err(laravel::abort_with(
                500,
                "a notification title holds at most 255 characters",
            ));
        }
        Ok(())
    }
}

impl Receives<Database> for User {
    fn route(&self) -> Option<u64> {
        Some(self.id)
    }
}

/// A storage disk has less than 5 % free space (sent to every admin, at most once a day per disk).
pub struct DiskLowSpace {
    pub disk_name: String,
    pub free_percent: f64,
}

#[notification]
impl DiskLowSpace {
    #[via(Database)]
    fn database(&self, _user: &User) -> DatabaseMessage {
        DatabaseMessage {
            kind: "disk_low_space".to_string(),
            title: messages::disk_low_space_title(&self.disk_name),
            body: Some(messages::disk_low_space_body(self.free_percent)),
            url: Some("/admin/disks".to_string()),
        }
    }
}

pub struct Inbox;

impl Inbox {
    /// Unread count and the newest `limit` notifications of one user.
    pub async fn summary(user_id: u64, limit: i64) -> laravel::Result<Value> {
        let unread = db::query!("SELECT COUNT(*) FROM notifications WHERE user_id = {user_id} AND read_at IS NULL")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        let mut items = Vec::new();
        for row in db::query!(
            "SELECT id, kind, title, body, url, read_at, created_at FROM notifications \
             WHERE user_id = {user_id} ORDER BY created_at DESC, id DESC LIMIT {limit}"
        )
        .select()
        .await?
        {
            items.push(json!({
                "id": row.try_get::<u64>("id")?,
                "kind": row.try_get::<String>("kind")?,
                "title": row.try_get::<String>("title")?,
                "body": row.try_get::<Option<String>>("body")?,
                "url": row.try_get::<Option<String>>("url")?,
                "read_at": row.try_get::<Option<Timestamp>>("read_at")?,
                "created_at": row.try_get::<Timestamp>("created_at")?,
            }));
        }
        Ok(json!({ "unread": unread, "items": items }))
    }

    /// Một thông báo của user (`None` khi không tồn tại hoặc không thuộc về user).
    pub async fn find(user_id: u64, id: u64) -> laravel::Result<Option<Value>> {
        Ok(db::query!(
            "SELECT id, kind, title, body, url, read_at, created_at FROM notifications              WHERE id = {id} AND user_id = {user_id}"
        )
        .select_one()
        .await?
        .map(|row| {
            json!({
                "id": row.try_get::<u64>("id").ok(),
                "kind": row.try_get::<String>("kind").ok(),
                "title": row.try_get::<String>("title").ok(),
                "body": row.try_get::<Option<String>>("body").ok(),
                "url": row.try_get::<Option<String>>("url").ok(),
                "read_at": row.try_get::<Option<Timestamp>>("read_at").ok(),
                "created_at": row.try_get::<Timestamp>("created_at").ok(),
            })
        }))
    }

    /// Mark the user's own notifications read: the given ids, or all of them when `ids` is `None`.
    /// Ids that belong to another user are ignored. Returns the number of rows changed.
    pub async fn mark_read(user_id: u64, ids: Option<&[u64]>) -> laravel::Result<u64> {
        let now: Timestamp = laravel::now().into();
        let Some(ids) = ids else {
            let changed =
                db::query!("UPDATE notifications SET read_at = {now} WHERE user_id = {user_id} AND read_at IS NULL")
                    .update()
                    .await?;
            return Ok(changed);
        };
        let mut changed = 0;
        for &id in ids {
            changed += db::query!(
                "UPDATE notifications SET read_at = {now} \
                 WHERE id = {id} AND user_id = {user_id} AND read_at IS NULL"
            )
            .update()
            .await?;
        }
        Ok(changed)
    }
}
