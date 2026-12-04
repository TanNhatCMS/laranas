//! Property test: inactive upload sessions expire and release temporary
//! storage (Requirement 11.6).
//!
//! Runs the real `UploadSessionService::expire_inactive` with an injected fixed
//! `Clock` against an in-process SQLite database migrated with the
//! application's migrations and a faked `local` storage disk (Postgres is not
//! used), the same approach as `upload_incomplete_prop.rs`.
//!
//! Each case creates several sessions whose `last_activity_at` lies a random
//! distance before the clock, some with stored parts, some already
//! `completed`. Sessions `in_progress` and idle for more than 24 hours must be
//! returned, marked `expired`, and have every part object and part row removed.
//! All other sessions keep their status, part objects and part rows.

use app::services::trash_purge::Clock;
use app::services::upload_sessions::{
    STATUS_COMPLETED, STATUS_EXPIRED, STATUS_IN_PROGRESS, UploadSessionService, part_storage_path,
};
use laravel::db;
use laravel::storage::{self, Bytes};
use laravel::time::Timestamp;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;
const DAY: i64 = 24 * 3600;
const PART_SIZE: i64 = 4;

struct FixedClock(Timestamp);

impl Clock for FixedClock {
    fn now(&self) -> Timestamp {
        self.0
    }
}

#[derive(Debug, Clone)]
struct Spec {
    /// Seconds since last activity. Never exactly 24h (boundary is covered by
    /// the +/-1s neighbours).
    idle: i64,
    parts: usize,
    completed: bool,
}

#[derive(Debug, Clone)]
struct Case {
    sessions: Vec<Spec>,
}

fn idle() -> impl Strategy<Value = i64> {
    prop_oneof![0i64..DAY - 1, Just(DAY - 1), Just(DAY + 1), DAY + 1..4 * DAY,]
}

fn case() -> impl Strategy<Value = Case> {
    let spec = (idle(), 0usize..=3, proptest::bool::weighted(0.2)).prop_map(|(idle, parts, completed)| Spec {
        idle,
        parts,
        completed,
    });
    proptest::collection::vec(spec, 1..=5).prop_map(|sessions| Case { sessions })
}

fn cases() -> Vec<Case> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = case();
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/upload-expiry");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "upload-expiry-test-secret-0123456789"),
        ])
        .create()
}

async fn insert_user() -> laravel::Result<u64> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Upl', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<u64>()
        .await?
        .expect("user id"))
}

async fn insert_folder(name: &str) -> laravel::Result<u64> {
    db::query!(
        "INSERT INTO folders (name, folder_id, created_at, updated_at) \
         VALUES ({name}, NULL, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM folders WHERE name = {name}")
        .scalar::<u64>()
        .await?
        .expect("folder id"))
}

async fn insert_session(user_id: u64, folder_id: u64, name: &str, declared: i64) -> laravel::Result<u64> {
    db::query!(
        "INSERT INTO upload_sessions (user_id, folder_id, file_name, declared_size, part_size, status, \
         last_activity_at, created_at, updated_at) \
         VALUES ({user_id}, {folder_id}, {name}, {declared}, {PART_SIZE}, 'in_progress', \
         CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM upload_sessions WHERE file_name = {name}")
        .scalar::<u64>()
        .await?
        .expect("session id"))
}

async fn part_rows(session_id: u64) -> laravel::Result<i64> {
    Ok(
        db::query!("SELECT COUNT(*) FROM upload_session_parts WHERE upload_session_id = {session_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0),
    )
}

async fn check_case(c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let now: Timestamp = laravel::now().into();
    // Sessions left by earlier cases were "recent" for that case's clock but
    // may be stale for this one; retire them so they do not leak in.
    db::query!("UPDATE upload_sessions SET status = 'completed' WHERE status = 'in_progress'")
        .update()
        .await
        .map_err(e)?;
    let user_id = insert_user().await.map_err(e)?;
    let unique = uuid::Uuid::new_v4();
    let folder = insert_folder(&format!("f-{unique}")).await.map_err(e)?;

    let mut ids = Vec::new();
    for (n, s) in c.sessions.iter().enumerate() {
        // 4 parts declared; `s.parts` of them actually stored.
        let declared = PART_SIZE * 4;
        let id = insert_session(user_id, folder, &format!("s{n}-{unique}.bin"), declared)
            .await
            .map_err(e)?;
        for i in 0..s.parts {
            UploadSessionService::put_part(id, user_id, i as i64, Bytes::from(vec![1u8; PART_SIZE as usize]))
                .await
                .map_err(|err| format!("put_part: {err:?}"))?;
        }
        let activity = Timestamp::from_second(now.as_second() - s.idle).map_err(|x| x.to_string())?;
        let status = if s.completed {
            STATUS_COMPLETED
        } else {
            STATUS_IN_PROGRESS
        };
        db::table("upload_sessions")
            .filter(db::col("id").eq(id))
            .update(db::values! { status: status.to_string(), last_activity_at: activity })
            .await
            .map_err(e)?;
        ids.push(id);
    }

    let expect_expired: Vec<u64> = c
        .sessions
        .iter()
        .zip(&ids)
        .filter(|(s, _)| !s.completed && s.idle > DAY)
        .map(|(_, id)| *id)
        .collect();

    let mut returned = UploadSessionService::expire_inactive(&FixedClock(now))
        .await
        .map_err(e)?;
    returned.sort_unstable();
    if returned != expect_expired {
        return Err(format!("returned {returned:?}, expected {expect_expired:?}"));
    }

    for (s, id) in c.sessions.iter().zip(&ids) {
        let status = UploadSessionService::status(*id, user_id)
            .await
            .map_err(|err| format!("status: {err:?}"))?
            .session
            .status;
        let expired = expect_expired.contains(id);
        let want = if expired {
            STATUS_EXPIRED
        } else if s.completed {
            STATUS_COMPLETED
        } else {
            STATUS_IN_PROGRESS
        };
        if status != want {
            return Err(format!("session {id} ({s:?}) status {status}, expected {want}"));
        }
        let rows = part_rows(*id).await.map_err(e)?;
        for i in 0..4i64 {
            let exists = storage::exists(&part_storage_path(*id, i)).await.map_err(e)?;
            let should = !expired && (i as usize) < s.parts;
            if exists != should {
                return Err(format!("session {id} part {i}: exists={exists}, expected {should}"));
            }
        }
        let want_rows = if expired { 0 } else { s.parts as i64 };
        if rows != want_rows {
            return Err(format!("session {id}: {rows} part rows, expected {want_rows}"));
        }
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 37: Inactive sessions expire and release temporary storage
#[test]
fn inactive_sessions_expire_and_release_temporary_storage() {
    let cases = cases();
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let _disk = storage::fake("local").expect("fake local disk");
            for (n, c) in cases.iter().enumerate() {
                if let Err(message) = check_case(c).await {
                    panic!("case {n} failed: {message}\ncase: {c:#?}");
                }
            }
        }));
}
