//! Nhật ký thay đổi quyền (trước/sau, IP), quyền hệ thống có thời hạn và việc đếm lỗi 403.
mod support;

use app::jobs::run_access_expiry;
use app::models::{Folder, User};
use app::modules::health::AccessDenialsCheck;
use app::services::system_permissions::{self, AUDIT_VIEW, HEALTH_VIEW};
use app::services::{access_denials, access_grants, permissions};
use laravel::testing::prelude::*;
use laravel::time::{SignedDuration, Timestamp};
use serde_json::Value;
use spatie_health::integration::{Cache, SystemClock, blocking};
use spatie_health::{Check, CheckResult, Context, Status};

async fn audit(app: &Application, admin: &User, action: &str) -> Vec<Value> {
    let response = app
        .post("/api/v1/admin/audit-log")
        .acting_as(admin)
        .json(json!({ "action": action }))
        .await;
    response.assert_ok();
    response.json()["data"]["activities"].as_array().unwrap().clone()
}

#[laravel::test]
async fn sharing_is_audited_with_before_after_and_ip(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let (owner, guest) = (User::factory().create().await?, User::factory().create().await?);
    let home = support::root_folder().await?;
    let folder = Folder::factory().child_of(&home).authored(&owner).create().await?;
    for relation in ["viewer", "editor"] {
        app.post("/api/v1/access/grant")
            .acting_as(&owner)
            .json(json!({
                "shareable_type": "folder", "shareable_id": folder.id, "user_id": guest.id, "relation": relation,
            }))
            .await
            .assert_ok();
    }

    let entries = audit(&app, &admin, "shared").await;
    let entry = &entries[0];
    assert_eq!(entry["causer"]["id"], json!(owner.id));
    assert_eq!(entry["subject_id"], json!(folder.id));
    assert_eq!(entry["properties"]["old"], json!("viewer"));
    assert_eq!(entry["properties"]["new"], json!("editor"));
    assert_eq!(entry["properties"]["user_id"], json!(guest.id));
    assert!(entry["ip"].as_str().is_some_and(|ip| !ip.is_empty()), "{entry}");
    assert!(entry["properties"].get("_ip").is_none());

    // Người chỉ xem được hoạt động của thư mục thì không thấy địa chỉ IP.
    let feed = app
        .post("/api/v1/activity")
        .acting_as(&guest)
        .json(json!({ "subject_type": "folder", "subject_id": folder.id }))
        .await;
    feed.assert_ok();
    let ip = entry["ip"].as_str().unwrap();
    let text = feed.json().to_string();
    assert!(text.contains("shared"), "{text}");
    assert!(
        !text.contains(ip) && !text.contains("\"ip\"") && !text.contains("_ip"),
        "{text}"
    );
    Ok(())
}

#[laravel::test]
async fn system_access_expires_on_time(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let user = User::factory().member().create().await?;
    let role = permissions::ensure_role("auditor").await?;
    let (audit_view, health_view) = (
        permissions::ensure_permission(AUDIT_VIEW).await?,
        permissions::ensure_permission(HEALTH_VIEW).await?,
    );
    permissions::sync_role_permissions(role, &[audit_view]).await?;
    let until = |hours| Timestamp::from(laravel::now()) + SignedDuration::from_hours(hours);
    let update = |body: Value| {
        app.post("/api/v1/admin/users/access/update")
            .acting_as(&admin)
            .json(body)
    };
    let body = |hours: i64| {
        json!({
            "user_id": user.id, "role_ids": [role], "permission_ids": [health_view],
            "role_expirations": { role.to_string(): until(hours) },
        })
    };
    update(body(-1)).await.assert_bad_request();
    update(body(2)).await.assert_ok();
    assert!(system_permissions::allows(user.id, AUDIT_VIEW).await?);

    // Client chưa biết tới hạn gửi lại danh sách cũ thì hạn vẫn còn.
    update(json!({ "user_id": user.id, "role_ids": [role], "permission_ids": [health_view] }))
        .await
        .assert_ok();

    app.travel_to(until(3));
    assert!(!system_permissions::allows(user.id, AUDIT_VIEW).await?);
    assert!(system_permissions::allows(user.id, HEALTH_VIEW).await?);
    app.get("/admin/audit-log").acting_as(&user).await.assert_redirect();

    let (expired, _) = run_access_expiry().await?;
    assert_eq!(expired, 1);
    assert!(!permissions::has_role(user.id, "auditor").await?);
    assert_eq!(audit(&app, &admin, "user_access_expired").await.len(), 1);
    // Chạy lại không ghi thêm.
    assert_eq!(run_access_expiry().await?.0, 0);
    Ok(())
}

async fn check(threshold: u32) -> laravel::Result<CheckResult> {
    blocking(move || {
        let config = laravel::config();
        let cache = Cache::new(laravel::cache::manager().default_store()?)?;
        let context = Context {
            config: &config,
            cache: &cache,
            clock: &SystemClock,
        };
        AccessDenialsCheck { threshold }.run(&context)
    })
    .await
}

#[laravel::test]
async fn refused_requests_are_counted_and_raise_a_warning(app: Application) -> laravel::Result<()> {
    // Đăng nhập thật: `acting_as` bỏ qua guard, nơi người gọi được ghi lại.
    let prober = User::factory().member().with_password("password").create().await?;
    let login = app
        .post("/api/v1/auth/login")
        .json(json!({ "username": prober.username, "password": "password" }))
        .await;
    login.assert_ok();
    let token = login.json()["access_token"].as_str().expect("access_token").to_owned();
    let home = support::root_folder().await?;
    let folder = Folder::factory().child_of(&home).create().await?;
    for _ in 0..3 {
        app.post("/api/v1/access/show")
            .header("authorization", format!("Bearer {token}"))
            .json(json!({ "shareable_type": "folder", "shareable_id": folder.id }))
            .await
            .assert_forbidden();
    }

    let recent = access_denials::recent().await?;
    let row = recent
        .iter()
        .find(|row| row.user_id == Some(prober.id))
        .expect("counted per user");
    assert_eq!((row.hits, row.last_path.as_str()), (3, "/api/v1/access/show"));

    assert_eq!(check(4).await?.status, Status::Ok);
    let warned = check(3).await?;
    assert_eq!(warned.status, Status::Warning);
    // `/health/json` dành cho hệ thống giám sát ngoài: chỉ có con số.
    let text = format!("{} {}", warned.meta, warned.notification_message);
    assert!(
        !text.contains(&row.network) && !text.contains(&prober.username),
        "{text}"
    );

    app.travel_to(Timestamp::from(laravel::now()) + SignedDuration::from_hours(3));
    assert_eq!(check(3).await?.status, Status::Ok);
    app.travel_to(Timestamp::from(laravel::now()) + SignedDuration::from_hours(24 * 40));
    access_denials::prune().await?;
    app.assert_database_empty("access_denials").await;
    Ok(())
}

#[laravel::test]
async fn an_allowed_request_is_not_counted(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let home = support::root_folder().await?;
    let folder = Folder::factory().child_of(&home).authored(&owner).create().await?;
    app.post("/api/v1/access/show")
        .acting_as(&owner)
        .json(json!({ "shareable_type": "folder", "shareable_id": folder.id }))
        .await
        .assert_ok();
    app.assert_database_empty("access_denials").await;
    assert_eq!(
        access_grants::folder_relation(owner.id, folder.id).await?,
        Some(access_grants::Relation::Admin)
    );
    Ok(())
}
