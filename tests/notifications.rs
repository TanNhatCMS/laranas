//! In-app notifications: the `database` channel stores one row per recipient, and each user only
//! sees and marks read their own notifications.

use app::models::User;
use app::notifications::{Database, DiskLowSpace};
use laravel::notification;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

async fn inbox(app: &Application, user: &User) -> Value {
    let response = app.post("/api/v1/notifications").acting_as(user).json(json!({})).await;
    response.assert_ok();
    response.json()["data"].clone()
}

fn disk_alert() -> DiskLowSpace {
    DiskLowSpace {
        disk_name: "Main".to_string(),
        free_percent: 3.2,
    }
}

#[laravel::test]
async fn database_channel_stores_one_row_per_recipient(app: Application) -> laravel::Result<()> {
    let alice = User::factory().admin().create().await?;
    let bob = User::factory().admin().create().await?;
    let carol = User::factory().member().create().await?;

    notification::to([alice.clone(), bob.clone()].as_slice())
        .send(disk_alert())
        .await?;

    let a = inbox(&app, &alice).await;
    assert_eq!(a["unread"], 1);
    assert_eq!(a["items"][0]["kind"], "disk_low_space");
    assert_eq!(a["items"][0]["title"], "Ổ đĩa Main sắp đầy");
    assert_eq!(a["items"][0]["url"], "/admin/disks");
    assert_eq!(inbox(&app, &bob).await["unread"], 1);
    assert_eq!(inbox(&app, &carol).await["unread"], 0, "only recipients get the row");
    Ok(())
}

#[laravel::test]
async fn mark_read_only_touches_own_notifications(app: Application) -> laravel::Result<()> {
    let alice = User::factory().admin().create().await?;
    let bob = User::factory().admin().create().await?;
    notification::to([alice.clone(), bob.clone()].as_slice())
        .send(disk_alert())
        .await?;
    let bob_id = inbox(&app, &bob).await["items"][0]["id"].clone();

    // Alice cannot mark Bob's notification read.
    app.post("/api/v1/notifications/read")
        .acting_as(&alice)
        .json(json!({ "ids": [bob_id] }))
        .await
        .assert_ok();
    assert_eq!(inbox(&app, &bob).await["unread"], 1);

    // Without `ids`, every own notification is marked read.
    app.post("/api/v1/notifications/read")
        .acting_as(&alice)
        .json(json!({}))
        .await
        .assert_ok();
    let a = inbox(&app, &alice).await;
    assert_eq!(a["unread"], 0);
    assert!(!a["items"][0]["read_at"].is_null());
    assert_eq!(inbox(&app, &bob).await["unread"], 1);
    Ok(())
}

#[laravel::test]
async fn mark_read_rejects_malformed_ids(app: Application) -> laravel::Result<()> {
    let user = User::factory().member().create().await?;
    for body in [json!({ "ids": "1" }), json!({ "ids": [-1] }), json!({ "ids": ["x"] })] {
        app.post("/api/v1/notifications/read")
            .acting_as(&user)
            .json(body)
            .await
            .assert_status(400);
    }
    Ok(())
}

#[laravel::test]
async fn guest_cannot_read_notifications(app: Application) -> laravel::Result<()> {
    app.post("/api/v1/notifications")
        .json(json!({}))
        .await
        .assert_status(401);
    Ok(())
}

#[laravel::test]
async fn fake_records_the_database_message(_app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let notifications = notification::fake();
    notification::to(&admin).send(disk_alert()).await?;
    notifications.assert_sent_to_where::<DiskLowSpace>(&admin, |sent| {
        sent.message::<Database>()
            .is_some_and(|m| m.body.as_deref() == Some("Chỉ còn trống 3.2% dung lượng."))
    });
    Ok(())
}
