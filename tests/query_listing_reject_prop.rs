//! Property test: unknown listing parameters are rejected with 400, never partially applied (Req 2.5).
//!
//! Mounts the real `query_listing` handlers on the in-process SQLite test app (the routes are not
//! mounted globally yet). For random filter, sort, include and field names outside every allowlist,
//! each listing endpoint answers 400 with no `data`, even when valid parameters ride along.

use app::models::User;
use app::services::permissions;
use laravel::db;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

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

    /// A parameter that the endpoint accepts, to prove it is not applied next to an unknown one.
    fn valid_param(self) -> &'static str {
        match self {
            Endpoint::AdminUsers => "filter[name]=a",
            _ => "filter[role]=viewer",
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Kind {
    Filter,
    Sort,
    Include,
    Field,
}

#[derive(Debug, Clone)]
struct Case {
    endpoint: Endpoint,
    kind: Kind,
    name: String,
    descending: bool,
    with_valid: bool,
}

fn case() -> impl Strategy<Value = Case> {
    (
        prop_oneof![
            Just(Endpoint::AdminUsers),
            Just(Endpoint::ManagerShareLinks),
            Just(Endpoint::MemberShareLinks)
        ],
        prop_oneof![
            Just(Kind::Filter),
            Just(Kind::Sort),
            Just(Kind::Include),
            Just(Kind::Field)
        ],
        // No allowlisted name starts with `x`.
        "x[a-z_]{1,8}",
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(|(endpoint, kind, name, descending, with_valid)| Case {
            endpoint,
            kind,
            name,
            descending,
            with_valid,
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

fn query_string(c: &Case) -> String {
    let unknown = match c.kind {
        Kind::Filter => format!("filter[{}]=v", c.name),
        Kind::Sort => format!("sort={}{}", if c.descending { "-" } else { "" }, c.name),
        Kind::Include => format!("include={}", c.name),
        Kind::Field => format!("fields[{}]=id", c.name),
    };
    if c.with_valid {
        format!("{}&{unknown}", c.endpoint.valid_param())
    } else {
        unknown
    }
}

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/query-listing-reject");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("APP_URL", "http://localhost"),
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "query-listing-reject-test-secret-0123456789"),
        ])
        .create()
}

async fn insert_admin() -> laravel::Result<User> {
    let username = format!("admin-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Admin', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<u64>()
        .await?
        .expect("user id");
    Ok(User::find(id).await?.expect("user"))
}

async fn check(app: &Application, admin: &User, c: &Case) -> Result<(), String> {
    let uri = format!("{}?{}", c.endpoint.uri(), query_string(c));
    let response = app.get(&uri).acting_as(admin).await;
    let status = response.status().as_u16();
    let json: serde_json::Value = response.json();
    if status != 400 {
        return Err(format!("{uri} answered {status}: {json}"));
    }
    if json["success"] != serde_json::json!(false) || !json["data"].is_null() {
        return Err(format!("{uri} 400 carried data: {json}"));
    }
    Ok(())
}

// Feature: spatie-rust-libs-integration, Property 4: Unknown listing parameters are always rejected, never partially applied
// **Validates: Requirements 2.5**
#[test]
fn unknown_listing_parameters_are_rejected_with_400() {
    let cases = cases();
    let app = application();
    let handle = app.clone();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let admin = insert_admin().await.expect("admin");
            permissions::assign_role(admin.id, "admin").await.expect("role");
            for (n, c) in cases.iter().enumerate() {
                if let Err(message) = check(&handle, &admin, c).await {
                    panic!("case {n} failed: {message}\ncase: {c:#?}");
                }
            }
        }));
}
