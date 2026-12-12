//! Property test: a listing's scope is never widened by a filter (Req 2.3, 2.17).
//!
//! Mounts the real `member_share_links` handler on the test app (the routes are not mounted
//! globally yet). Every case creates a caller and links owned by the caller and by someone else,
//! then lists with a random combination of allowed filters, sort and paging. Every returned link
//! belongs to the caller; `filter[created_by]` is rejected, never used to reach other owners.
//! All cases share one rolled-back transaction, so each case creates its own rows.

use app::models::{File, ShareLink, User};
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 30;

#[derive(Debug, Clone)]
struct LinkSpec {
    mine: bool,
    editor: bool,
    on_file: bool,
    block_download: bool,
    revoked: bool,
    expired: bool,
}

#[derive(Debug, Clone)]
struct Case {
    links: Vec<LinkSpec>,
    role: Option<&'static str>,
    shareable_type: Option<&'static str>,
    block_download: Option<bool>,
    revoked: Option<bool>,
    sort: Option<&'static str>,
    per_page: Option<u8>,
    page: Option<u8>,
    /// Try to reach the other user's links by naming them.
    created_by_other: bool,
}

fn link_spec() -> impl Strategy<Value = LinkSpec> {
    (
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(|(mine, editor, on_file, block_download, revoked, expired)| LinkSpec {
            mine,
            editor,
            on_file,
            block_download,
            revoked,
            expired,
        })
}

fn case() -> impl Strategy<Value = Case> {
    (
        prop::collection::vec(link_spec(), 1..8),
        prop::option::of(prop_oneof![Just("editor"), Just("viewer")]),
        prop::option::of(prop_oneof![Just("file"), Just("folder")]),
        prop::option::of(any::<bool>()),
        prop::option::of(any::<bool>()),
        prop::option::of(prop_oneof![
            Just("id"),
            Just("-id"),
            Just("created_at"),
            Just("-created_at"),
            Just("expires_at"),
            Just("-expires_at")
        ]),
        prop::option::of(1u8..=10),
        prop::option::of(1u8..=3),
        any::<bool>(),
    )
        .prop_map(
            |(links, role, shareable_type, block_download, revoked, sort, per_page, page, created_by_other)| Case {
                links,
                role,
                shareable_type,
                block_download,
                revoked,
                sort,
                per_page,
                page,
                created_by_other,
            },
        )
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

fn query_string(c: &Case, other_id: u64) -> String {
    let mut parts = Vec::new();
    if let Some(role) = c.role {
        parts.push(format!("filter[role]={role}"));
    }
    if let Some(kind) = c.shareable_type {
        parts.push(format!("filter[shareable_type]={kind}"));
    }
    if let Some(flag) = c.block_download {
        parts.push(format!("filter[block_download]={flag}"));
    }
    if let Some(flag) = c.revoked {
        parts.push(format!("filter[revoked]={flag}"));
    }
    if let Some(sort) = c.sort {
        parts.push(format!("sort={sort}"));
    }
    if let Some(n) = c.per_page {
        parts.push(format!("per_page={n}"));
    }
    if let Some(n) = c.page {
        parts.push(format!("page={n}"));
    }
    if c.created_by_other {
        parts.push(format!("filter[created_by]={other_id}"));
    }
    parts.join("&")
}

fn application() -> Application {
    app::testing::configure().create()
}

async fn check(app: &Application, c: &Case) -> laravel::Result<Result<(), String>> {
    let caller = User::factory().member().create().await?;
    let other = User::factory().member().create().await?;
    let file = File::factory().create().await?;

    let mut mine_ids = Vec::new();
    for spec in &c.links {
        let owner = if spec.mine { &caller } else { &other };
        let mut factory = ShareLink::factory().for_(ShareLink::creator, owner).of_file(&file);
        if !spec.on_file {
            factory = ShareLink::factory().for_(ShareLink::creator, owner);
        }
        if spec.editor {
            factory = factory.editor();
        }
        if spec.block_download {
            factory = factory.block_download();
        }
        if spec.revoked {
            factory = factory.revoked();
        }
        if spec.expired {
            factory = factory.expired();
        }
        let link = factory.create().await?;
        if spec.mine {
            mine_ids.push(link.id);
        }
    }

    let uri = format!("/api/v1/share-links?{}", query_string(c, other.id));
    let response = app.get(&uri).acting_as(&caller).await;
    let status = response.status().as_u16();
    let json: serde_json::Value = response.json();

    if c.created_by_other {
        return Ok(if status == 400 && json["data"].is_null() {
            Ok(())
        } else {
            Err(format!("{uri} must be rejected with 400, got {status}: {json}"))
        });
    }
    if status != 200 {
        return Ok(Err(format!("{uri} answered {status}: {json}")));
    }
    let items = json["data"]["share_links"]["data"]
        .as_array()
        .ok_or_else(|| laravel::Error::msg(format!("no items array in {json}")))?;
    for item in items {
        let id = item["id"].as_u64().unwrap_or_default();
        if item["created_by"].as_u64() != Some(caller.id) || !mine_ids.contains(&id) {
            return Ok(Err(format!("{uri} returned a link outside the caller's scope: {item}")));
        }
    }
    Ok(Ok(()))
}

// Feature: spatie-rust-libs-integration, Property 3: A listing's scope is never widened by a filter
// **Validates: Requirements 2.3, 2.17**
#[laravel::test(app = application)]
async fn member_listing_never_returns_other_users_links(app: Application) -> laravel::Result<()> {
    for (n, c) in cases().iter().enumerate() {
        if let Err(message) = check(&app, c).await? {
            panic!("case {n} failed: {message}\ncase: {c:#?}");
        }
    }
    Ok(())
}
