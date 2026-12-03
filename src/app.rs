use laravel::foundation::ApplicationBuilder;
use laravel::http::middleware::PreventRequestForgery;
use laravel::{Application, inertia, model};

use crate::http::middleware::{BearerSkipsForgery, HandleInertiaRequests};
use crate::models::User;
use crate::routes;

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(laravel::db::migrations!("database/migrations"))
        .with_schema(laravel::db::schema!("database/schema"))
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_routing(|routing, _| {
            // API dang ky trong nhom web (co session) — xem routes/web.rs.
            // Khong dang ky `.api(...)` nua: nhom api stateless, session
            // guard (login/logout/profile) khong chay tren do.
            routing
                .web(routes::web::routes)
                .channels(routes::channels::routes)
                .health("/up");
        })
        .with_middleware(|middleware, _| {
            // CSRF: thay `PreventRequestForgery` bang wrapper
            // `BearerSkipsForgery` (mien CSRF khi co Bearer, giu nguyen
            // khi khong co). `middleware.replace(...)` KHONG dung duoc o
            // day: no chi doi middleware CUNG type (so TypeId) nen goi
            // voi type khac se khong doi gi ca — phai go han roi append
            // wrapper vao cuoi nhom `web` (van sau `StartSession`, truoc
            // handler).
            middleware.remove::<PreventRequestForgery>();
            middleware.web(|web| {
                web.append(inertia::middleware(HandleInertiaRequests));
                web.append(BearerSkipsForgery::new());
            });
        })
}

pub fn create() -> Application {
    configure().create()
}
