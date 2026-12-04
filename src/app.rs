use laravel::foundation::ApplicationBuilder;
use laravel::http::middleware::{LimitUploads, PreventRequestForgery};
use laravel::{Application, inertia, model};

use crate::config::UploadConfig;
use crate::http::guards::AuthFailure;
use crate::http::middleware::{BearerSkipsForgery, HandleInertiaRequests};
use crate::http::respond;
use crate::models::User;
use crate::routes;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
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
        .with_middleware(|middleware, config| {
            // Upload multipart: framework mac dinh chi 16 MiB
            // (`LimitUploads::DEFAULT`); nang len theo
            // `UPLOAD_MAX_SIZE_MB` (mac dinh 100 MiB, xem
            // `src/config/uploads.rs`). `LimitBody` (body JSON) giu
            // nguyen 2 MiB. Gan o nhom `web` la du cho moi route `/api/v1/*`.
            let upload_mb = config.section::<UploadConfig>().max_size_mb;
            // CSRF: thay `PreventRequestForgery` bang wrapper
            // `BearerSkipsForgery` (mien CSRF khi co Bearer, giu nguyen
            // khi khong co). `middleware.replace(...)` KHONG dung duoc o
            // day: no chi doi middleware CUNG type (so TypeId) nen goi
            // voi type khac se khong doi gi ca — phai go han roi append
            // wrapper vao cuoi nhom `web` (van sau `StartSession`, truoc
            // handler).
            middleware.remove::<PreventRequestForgery>();
            middleware.web(|web| {
                web.append(LimitUploads::megabytes(upload_mb));
                web.append(inertia::middleware(HandleInertiaRequests));
                web.append(BearerSkipsForgery::new());
            });
        })
        .with_errors(|errors, _| {
            // 401 cua guard (`AuthFailure`) tren `/api/v1/*` -> envelope
            // `{success:false, message:...}` (vong 401-envelope,
            // ke-hoach-401-envelope §3.1). Ngoai scope tra `None` de roi
            // ve render mac dinh cua framework (redirect guest ve
            // `/login` cho browser, body `{"message": ...}` cho request
            // xin JSON tren route web).
            errors.render(|error: &AuthFailure, request, status| {
                if !(request.path() == "/api/v1" || request.path().starts_with("/api/v1/")) {
                    return None;
                }
                Some(respond::fail(status.as_u16(), error.message()))
            });
        })
}

pub fn create() -> Application {
    configure().create()
}
