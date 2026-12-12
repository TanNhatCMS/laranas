//! Property test: sensitive columns never appear in a listing response (Req 2.6, 13.4).
//!
//! Covers the `user_json` and `share_link_json` serializers directly, and the three
//! `query_listing` endpoints over HTTP. Login-history coverage (login attempt `data`) must be
//! added after task 7.5, once those handlers exist.

use app::http::serialize::{share_link_json, user_json};
use app::models::{ShareLink, User};
use app::services::permissions;
use laravel::db;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};
use serde_json::Value;

const CASES: u32 = 50;
const FORBIDDEN: [&str; 4] = ["password", "remember_token", "token_hash", "data"];

#[derive(Debug, Clone, Copy)]
enum Endpoint {
    AdminUsers,
    ManagerShareLinks,
    MemberShareLinks,
}

impl Endpoint {
    fn uri(self) -> &'static str {
        match self {
            Endpoint::AdminUsers => "/api/v1/admin/users",
            Endpoint::ManagerShareLinks => "/api/v1/manager/share-links",
            Endpoint::MemberShareLinks => "/api/v1/share-links",
        }
    }
}

#[derive(Debug, Clone)]
struct Case {
    endpoint: Endpoint,
    sort: &'static str,
    descending: bool,
    per_page: u32,
    secret: String,
}

fn case() -> impl Strategy<Value = Case> {
    (
        prop_oneof![
            Just(Endpoint::AdminUsers),
            Just(Endpoint::ManagerShareLinks),
            Just(Endpoint::MemberShareLinks)
        ],
        prop_oneof![Just("id"), Just("created_at")],
        any::<bool>(),
        1u32..=30,
        "[a-f0-9]{16,32}",
    )
        .prop_map(|(endpoint, sort, descending, per_page, secret)| Case {
            endpoint,
            sort,
            descending,
            per_page,
            secret,
        })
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

/// Every object key at any depth.
fn forbidden_key(value: &Value) -> Option<String> {
    match value {
        Value::Object(map) => map.iter().find_map(|(key, inner)| {
            if FORBIDDEN.contains(&key.as_str()) {
                Some(key.clone())
            } else {
                forbidden_key(inner)
            }
        }),
        Value::Array(items) => items.iter().find_map(forbidden_key),
        _ => None,
    }
}

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/query-listing-sensitive");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("APP_URL", "http://localhost"),
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "query-listing-sensitive-test-secret-0123456789"),
        ])
        .create()
}

async fn insert_user(prefix: &str, password: &str, remember: &str) -> laravel::Result<User> {
    let username = format!("{prefix}-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, remember_token, created_at, updated_at) \
         VALUES ('Name', {username}, {password}, {remember}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<u64>()
        .await?
        .expect("user id");
    Ok(User::find(id).await?.expect("user"))
}

async fn insert_link(owner: u64, token_hash: &str) -> laravel::Result<()> {
    let owner = owner as i64;
    db::query!(
        "INSERT INTO share_links (token_hash, shareable_type, shareable_id, role, block_download, created_by, \
         created_at, updated_at) VALUES ({token_hash}, 'file', 1, 'viewer', 0, {owner}, CURRENT_TIMESTAMP, \
         CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(())
}

async fn check(app: &Application, admin: &User, c: &Case) -> Result<(), String> {
    let order = if c.descending { "-" } else { "" };
    let uri = format!(
        "{}?sort={order}{}&per_page={}&include={}",
        c.endpoint.uri(),
        c.sort,
        c.per_page,
        if matches!(c.endpoint, Endpoint::ManagerShareLinks) {
            "creator"
        } else {
            ""
        }
    );
    let uri = uri.trim_end_matches("&include=").to_string();
    let response = app.get(&uri).acting_as(admin).await;
    let status = response.status().as_u16();
    let text = response.text();
    if status != 200 {
        return Err(format!("{uri} answered {status}: {text}"));
    }
    let json: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    if json["data"].is_null() {
        return Err(format!("{uri} carried no data: {text}"));
    }
    // `data` is a legitimate envelope/paginator key, so check the row objects, not the wrapper.
    let key = if matches!(c.endpoint, Endpoint::AdminUsers) {
        "users"
    } else {
        "share_links"
    };
    let rows = json["data"][key]["data"]
        .as_array()
        .ok_or_else(|| format!("{uri} has no rows array: {text}"))?;
    if rows.is_empty() {
        return Err(format!("{uri} returned no rows: {text}"));
    }
    if let Some(key) = rows.iter().find_map(forbidden_key) {
        return Err(format!("{uri} leaked key `{key}`: {text}"));
    }
    if text.contains(&c.secret) {
        return Err(format!("{uri} leaked a sensitive value: {text}"));
    }
    Ok(())
}

// Feature: spatie-rust-libs-integration, Property 5: Sensitive columns never appear in a listing or login-history response
// **Validates: Requirements 2.6, 13.4**
#[test]
fn listing_endpoints_never_expose_sensitive_columns() {
    let cases = cases();
    let app = application();
    let handle = app.clone();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let admin = insert_user("admin", "admin-hash-secret", "admin-remember-secret")
                .await
                .expect("admin");
            permissions::assign_role(admin.id, "admin").await.expect("role");
            for (n, c) in cases.iter().enumerate() {
                let user = insert_user("u", &c.secret, &format!("rm{}", c.secret))
                    .await
                    .expect("user");
                insert_link(user.id, &format!("th{}", c.secret)).await.expect("link");
                insert_link(admin.id, &format!("ta{}", c.secret)).await.expect("link");
                if let Err(message) = check(&handle, &admin, c).await {
                    panic!("case {n} failed: {message}\ncase: {c:#?}");
                }
            }

            // Serializers directly, on every stored row.
            let users = User::query().get().await.expect("users");
            for user in &users {
                let json = user_json(user);
                assert_eq!(forbidden_key(&json), None, "user_json leaked: {json}");
            }
            let links = ShareLink::query().get().await.expect("links");
            assert!(!links.is_empty());
            for link in &links {
                let json = share_link_json(link);
                assert_eq!(forbidden_key(&json), None, "share_link_json leaked: {json}");
            }
        }));
}
