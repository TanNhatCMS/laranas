//! Admin tools added for the admin area: quota lookup, manual maintenance runs and the new pages.

use app::jobs::{ChunkGcJob, ChunkReconcileJob};
use app::models::User;
use app::services::maintenance_runs::{CHUNKS_GC, MaintenanceRuns};
use laravel::testing::prelude::*;
use serde_json::json;

const PAGES: [&str; 4] = [
    "/admin/audit-log",
    "/admin/shared-drives",
    "/admin/maintenance",
    "/admin/redirect-rules",
];

#[laravel::test]
async fn quota_show_returns_usage_and_quota(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let user = User::factory().create().await?;
    app.post("/api/v1/admin/quota/set")
        .acting_as(&admin)
        .json(json!({ "user_id": user.id, "quota_bytes": 1_073_741_824_i64 }))
        .await
        .assert_ok();

    let res = app
        .post("/api/v1/admin/quota/show")
        .acting_as(&admin)
        .json(json!({ "user_id": user.id }))
        .await;
    res.assert_ok();
    let data = &res.json()["data"];
    assert_eq!(data["user_id"], user.id);
    assert_eq!(data["quota_bytes"], 1_073_741_824_i64);
    assert_eq!(data["used_bytes"], 0);

    let show = |body: serde_json::Value| app.post("/api/v1/admin/quota/show").acting_as(&admin).json(body);
    show(json!({})).await.assert_bad_request();
    show(json!({ "user_id": 999_999 })).await.assert_not_found();
    app.post("/api/v1/admin/quota/show")
        .acting_as(&user)
        .json(json!({ "user_id": user.id }))
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn maintenance_run_is_queued(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let queue = laravel::queue::fake();
    let run = |task: &str| {
        app.post("/api/v1/admin/maintenance/runs/create")
            .acting_as(&admin)
            .json(json!({ "task": task }))
    };

    let res = run("chunks:gc").await;
    res.assert_ok();
    assert_eq!(res.json()["data"]["status"], "queued");
    queue.assert_pushed_times::<ChunkGcJob>(1);
    run("chunks:reconcile").await.assert_ok();
    queue.assert_pushed_times::<ChunkReconcileJob>(1);
    run("drop:tables").await.assert_bad_request();
    app.post("/api/v1/admin/maintenance/runs/create")
        .acting_as(&admin)
        .json(json!({}))
        .await
        .assert_bad_request();
    Ok(())
}

#[laravel::test]
async fn maintenance_history_lists_runs_newest_first(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    MaintenanceRuns::track(CHUNKS_GC, async { Ok(1) }, |n| json!({ "deleted_blobs": n })).await?;
    MaintenanceRuns::track(
        CHUNKS_GC,
        async { Err::<i64, _>(laravel::Error::msg("hỏng")) },
        |_| json!({}),
    )
    .await
    .ok();

    let res = app
        .post("/api/v1/admin/maintenance/runs")
        .acting_as(&admin)
        .json(json!({ "task": "chunks:gc" }))
        .await;
    res.assert_ok();
    let data = &res.json()["data"];
    let runs = data["runs"].as_array().expect("runs");
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0]["succeeded"], false);
    assert_eq!(runs[0]["error"], "hỏng");
    assert_eq!(runs[1]["report"]["deleted_blobs"], 1);
    assert_eq!(data["latest"]["chunks:gc"]["succeeded"], false);

    app.post("/api/v1/admin/maintenance/runs")
        .acting_as(&admin)
        .json(json!({ "task": "nope" }))
        .await
        .assert_bad_request();
    let member = User::factory().create().await?;
    app.post("/api/v1/admin/maintenance/runs")
        .acting_as(&member)
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn admin_pages_render_for_admins_only(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let manager = User::factory().manager().create().await?;
    for path in PAGES {
        app.get(path).await.assert_redirect_to("/login");
        app.get(path).acting_as(&manager).await.assert_redirect_to("/");
        app.get(path).acting_as(&admin).await.assert_ok();
    }
    Ok(())
}
