//! Property test: an Admin_Area handler's own role check agrees with the route guard (Req 11.6).
//!
//! The handlers are mounted WITHOUT `require_admin` on `/__test/handler/*` routes (the page
//! handlers are already unguarded in the real app, which only puts `Authenticate` in front of
//! them, so they are requested at their real paths). A separate `/__test/guard` route carries
//! `require_admin` alone. Each case creates a member, applies a generated sequence of
//! grants and revocations of the global roles `admin` and `manager`, then requests every
//! handler and the guard as that user. The handler's allow/deny decision must equal the guard's,
//! and both must equal the role state the sequence produced. All cases share one rolled-back
//! transaction.

use std::collections::BTreeSet;

use app::http::middleware::require_admin;
use app::models::User;
use app::modules::missing_pages::handlers as missing;
use app::modules::query_listing::handlers as listing;
use app::modules::suspicious_login::handlers as login;
use app::services::permissions;
use laravel::prelude::*;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 40;
const GUARD: &str = "/__test/guard";

/// (path, is_page). API paths are the unguarded test mounts; pages are the real routes.
const HANDLERS: &[(&str, bool)] = &[
    ("/__test/handler/admin-users", false),
    ("/__test/handler/admin-attempts", false),
    ("/__test/handler/admin-rules", false),
    ("/admin/users", true),
    ("/admin/login-attempts", true),
    ("/admin/health", true),
];

#[derive(Debug, Clone, Copy)]
enum Op {
    GrantAdmin,
    RevokeAdmin,
    GrantManager,
    RevokeManager,
}

impl Op {
    fn role(self) -> &'static str {
        match self {
            Op::GrantAdmin | Op::RevokeAdmin => "admin",
            Op::GrantManager | Op::RevokeManager => "manager",
        }
    }

    fn grants(self) -> bool {
        matches!(self, Op::GrantAdmin | Op::GrantManager)
    }
}

fn ops() -> impl Strategy<Value = Vec<Op>> {
    prop::collection::vec(
        prop_oneof![
            Just(Op::GrantAdmin),
            Just(Op::RevokeAdmin),
            Just(Op::GrantManager),
            Just(Op::RevokeManager),
        ],
        0..7,
    )
}

fn cases() -> Vec<Vec<Op>> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = ops();
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn application() -> Application {
    app::testing::configure()
        .with_routing(|routing, _| {
            routing.web(|route: &mut Router| {
                route
                    .get(GUARD, async |_request: Request| "ok")
                    .middleware(require_admin);
                route.get("/__test/handler/admin-users", listing::admin_users);
                route.get("/__test/handler/admin-attempts", login::admin_attempts);
                route.get("/__test/handler/admin-rules", missing::admin_rules);
            });
        })
        .create()
}

/// Allowed means a plain 200; denied must be 403 for the API and a redirect to `/` for pages.
fn decision(path: &str, is_page: bool, status: u16, location: Option<&str>) -> Result<bool, String> {
    match (status, is_page) {
        (200, _) => Ok(true),
        (403, false) => Ok(false),
        (301..=303 | 307 | 308, true) if location == Some("/") => Ok(false),
        _ => Err(format!("{path} answered {status} (location {location:?})")),
    }
}

async fn check(app: &Application, ops: &[Op]) -> laravel::Result<Result<(), String>> {
    let user = User::factory().member().create().await?;
    let mut held: BTreeSet<&str> = BTreeSet::new();
    for op in ops {
        if op.grants() {
            permissions::assign_role(user.id, op.role()).await?;
            held.insert(op.role());
        } else {
            permissions::remove_role(user.id, op.role()).await?;
            held.remove(op.role());
        }
    }
    let is_admin = held.contains("admin");

    let guard = app.get(GUARD).acting_as(&user).await;
    let guard_allows = match decision(GUARD, false, guard.status().as_u16(), None) {
        Ok(allowed) => allowed,
        Err(message) => return Ok(Err(message)),
    };
    if guard_allows != is_admin {
        return Ok(Err(format!(
            "guard allowed={guard_allows} but roles {held:?} say admin={is_admin}"
        )));
    }

    for (path, is_page) in HANDLERS {
        let response = app.get(path).acting_as(&user).await;
        let location = response
            .headers()
            .get("location")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let handler_allows = match decision(path, *is_page, response.status().as_u16(), location.as_deref()) {
            Ok(allowed) => allowed,
            Err(message) => return Ok(Err(message)),
        };
        if handler_allows != guard_allows {
            return Ok(Err(format!(
                "{path}: handler allowed={handler_allows}, guard allowed={guard_allows}, roles {held:?}"
            )));
        }
    }
    Ok(Ok(()))
}

// Feature: spatie-rust-libs-integration, Property 20: An Admin_Area handler's own role check agrees with the route guard
// **Validates: Requirements 11.6**
#[laravel::test(app = application)]
async fn admin_handler_role_check_matches_the_guard(app: Application) -> laravel::Result<()> {
    for (n, ops) in cases().iter().enumerate() {
        if let Err(message) = check(&app, ops).await? {
            panic!("case {n} failed: {message}\nops: {ops:?}");
        }
    }
    Ok(())
}
