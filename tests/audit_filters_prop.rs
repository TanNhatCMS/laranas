//! Property test: audit log filtering returns exactly the matching entries (Req 12.5).
//!
//! Runs the real `POST /api/v1/admin/audit-log` handler and `ActivityLogService::query`
//! against an in-process SQLite database migrated with the application's
//! migrations (Postgres is not used), same approach as
//! `share_link_manage_auth_prop.rs`.
//!
//! Each case clears `activity_log`, inserts a random set of entries (random
//! actor, action, subject kind/id and `created_at`, tagged with a unique `n`
//! in `properties`), then sends a random combination of the filters
//! `actor_id`, `action`, `subject_type`, `subject_id` (only with a
//! `subject_type`), `from`, `to` (epoch seconds or RFC 3339, both inclusive).
//! The returned set of entries must equal the set computed by a plain Rust
//! model, and the result must be ordered newest first.

use app::models::User;
use app::services::permissions;
use laravel::db::{self, values};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};
use std::collections::BTreeSet;

const CASES: u32 = 100;
const BASE: i64 = 1_700_000_000;
const SPAN: i64 = 12;
const ACTIONS: [&str; 3] = ["created", "deleted", "shared"];

#[derive(Debug, Clone)]
struct Entry {
    actor: Option<i64>,
    action: usize,
    folder: bool,
    subject_id: u64,
    at: i64,
}

#[derive(Debug, Clone)]
struct Filters {
    actor: Option<i64>,
    action: Option<usize>,
    /// `Some((folder?, id?))`: subject_type, optional subject_id.
    subject: Option<(bool, Option<u64>)>,
    from: Option<i64>,
    to: Option<i64>,
    from_rfc3339: bool,
    to_rfc3339: bool,
}

#[derive(Debug, Clone)]
struct Case {
    entries: Vec<Entry>,
    filters: Filters,
}

fn entry() -> impl Strategy<Value = Entry> {
    (
        prop::option::of(1i64..=3),
        0usize..ACTIONS.len(),
        any::<bool>(),
        1u64..=3,
        0i64..SPAN,
    )
        .prop_map(|(actor, action, folder, subject_id, off)| Entry {
            actor,
            action,
            folder,
            subject_id,
            at: BASE + off,
        })
}

fn filters() -> impl Strategy<Value = Filters> {
    (
        prop::option::of(1i64..=3),
        prop::option::of(0usize..ACTIONS.len()),
        prop::option::of((any::<bool>(), prop::option::of(1u64..=3))),
        prop::option::of(0i64..SPAN),
        prop::option::of(0i64..SPAN),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(|(actor, action, subject, from, to, from_rfc3339, to_rfc3339)| Filters {
            actor,
            action,
            subject,
            from: from.map(|o| BASE + o),
            to: to.map(|o| BASE + o),
            from_rfc3339,
            to_rfc3339,
        })
}

fn case() -> impl Strategy<Value = Case> {
    (prop::collection::vec(entry(), 0..30), filters()).prop_map(|(entries, filters)| Case { entries, filters })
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/audit-filters");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "audit-filters-test-secret-0123456789abcdef"),
        ])
        .create()
}

async fn insert_user(prefix: &str) -> laravel::Result<User> {
    let username = format!("{prefix}-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Audit', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<u64>()
        .await?
        .expect("user id");
    Ok(User::find(id).await?.expect("user"))
}

async fn insert_entry(n: usize, e: &Entry) -> laravel::Result<()> {
    let at: Timestamp = Timestamp::from_second(e.at).expect("timestamp");
    let causer_type: Option<String> = e.actor.map(|_| "App\\Models\\User".to_string());
    let causer: Option<String> = e.actor.map(|id| id.to_string());
    let subject_type = if e.folder {
        "App\\Models\\Folder"
    } else {
        "App\\Models\\File"
    };
    db::table("activity_log")
        .insert(values! {
            log_name: "drive".to_string(),
            description: ACTIONS[e.action].to_string(),
            subject_type: subject_type.to_string(),
            subject_id: e.subject_id.to_string(),
            causer_type: causer_type,
            causer_id: causer,
            properties: Some(serde_json::json!({ "n": n })),
            created_at: at,
            updated_at: at,
        })
        .await?;
    Ok(())
}

fn expected(c: &Case) -> BTreeSet<usize> {
    let f = &c.filters;
    c.entries
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            f.actor.is_none_or(|a| e.actor == Some(a))
                && f.action.is_none_or(|a| e.action == a)
                && f.subject
                    .is_none_or(|(folder, id)| e.folder == folder && id.is_none_or(|i| e.subject_id == i))
                && f.from.is_none_or(|t| e.at >= t)
                && f.to.is_none_or(|t| e.at <= t)
        })
        .map(|(n, _)| n)
        .collect()
}

fn time_json(secs: i64, rfc3339: bool) -> serde_json::Value {
    if rfc3339 {
        serde_json::json!(Timestamp::from_second(secs).expect("timestamp").to_string())
    } else {
        serde_json::json!(secs)
    }
}

fn body(f: &Filters) -> serde_json::Value {
    let mut b = serde_json::Map::new();
    if let Some(a) = f.actor {
        b.insert("actor_id".into(), a.into());
    }
    if let Some(a) = f.action {
        b.insert("action".into(), ACTIONS[a].into());
    }
    if let Some((folder, id)) = f.subject {
        b.insert("subject_type".into(), (if folder { "folder" } else { "file" }).into());
        if let Some(id) = id {
            b.insert("subject_id".into(), id.into());
        }
    }
    if let Some(t) = f.from {
        b.insert("from".into(), time_json(t, f.from_rfc3339));
    }
    if let Some(t) = f.to {
        b.insert("to".into(), time_json(t, f.to_rfc3339));
    }
    b.insert("per_page".into(), 200.into());
    serde_json::Value::Object(b)
}

async fn check_case(app: &Application, admin: &User, c: &Case) -> Result<(), String> {
    db::query!("DELETE FROM activity_log")
        .update()
        .await
        .map_err(|e| format!("clear: {e:?}"))?;
    for (n, e) in c.entries.iter().enumerate() {
        insert_entry(n, e).await.map_err(|err| format!("insert: {err:?}"))?;
    }

    let response = app
        .post("/api/v1/admin/audit-log")
        .acting_as(admin)
        .json(body(&c.filters))
        .await;
    let status = response.status().as_u16();
    let json: serde_json::Value = response.json();
    if status != 200 {
        return Err(format!("status {status}: {json}"));
    }
    let activities = json["data"]["activities"]
        .as_array()
        .ok_or_else(|| format!("no activities array: {json}"))?;
    if json["data"]["has_more"] != serde_json::json!(false) {
        return Err(format!("unexpected has_more: {json}"));
    }

    let mut got = Vec::new();
    for a in activities {
        let n = a["properties"]["n"]
            .as_u64()
            .ok_or_else(|| format!("entry without tag: {a}"))? as usize;
        got.push(n);
    }
    let got_set: BTreeSet<usize> = got.iter().copied().collect();
    if got_set.len() != got.len() {
        return Err(format!("duplicate entries returned: {got:?}"));
    }
    let want = expected(c);
    if got_set != want {
        return Err(format!("returned {got_set:?}, expected {want:?}"));
    }
    // Newest first (created_at desc, id desc; ids follow insertion order).
    let order_key = |n: &usize| (c.entries[*n].at, *n);
    if got.windows(2).any(|w| order_key(&w[0]) < order_key(&w[1])) {
        return Err(format!("not ordered newest first: {got:?}"));
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 44: Audit log filtering returns exactly the matching entries
#[test]
fn audit_log_filtering_returns_exactly_the_matching_entries() {
    let cases = cases();
    let app = application();
    let handle = app.clone();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let admin = insert_user("admin").await.expect("admin");
            permissions::assign_role(admin.id, "admin").await.expect("role");
            for (n, c) in cases.iter().enumerate() {
                if let Err(message) = check_case(&handle, &admin, c).await {
                    panic!("case {n} failed: {message}\ncase: {c:#?}");
                }
            }
        }));
}
