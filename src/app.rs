use laravel::config::filesystems::Filesystems;
use laravel::foundation::ApplicationBuilder;
use laravel::http::middleware::{LimitUploads, PreventRequestForgery, TokenMismatch};
use laravel::prelude::Redirect;
use laravel::{Application, inertia, model};

use crate::config::{NextcloudConfig, UploadConfig};
use crate::http::guards::AuthFailure;
use crate::http::middleware::{BearerSkipsForgery, HandleInertiaRequests, dav_methods, watch_access};
use crate::http::respond;
use crate::models::User;
use crate::routes;
use crate::services::activity_log::LOG_NAME;
use crate::services::disk_registry::{FrameworkDisks, boot_disks};
use crate::services::nextcloud;
use crate::services::{media_disks, messages};

/// Thoi gian giu nhat ky hoat dong (ngay) cho `activitylog:clean`, khi
/// `ACTIVITYLOG_CLEAN_AFTER_DAYS` khong dat.
const ACTIVITY_CLEAN_AFTER_DAYS: u32 = 3650;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        // Provider chi nap `PermissionConfig` (teams=false) truoc `schema::migrate`;
        // khong goi `spatie_permission::migrate`, khong dang ky migration nhung.
        .with_providers(|providers| {
            providers.add(spatie_permission::service_provider::<User, spatie_permission::Role>());
            // Medialibrary chi luu thumbnail (collection `thumbnail` cua File).
            providers.add(spatie_medialibrary::service_provider());
            // Chi dung duong ghi; bang `activity_log` do migration cua LaraNAS so huu.
            providers.add(spatie_activitylog::service_provider().without_migrations());
            providers.add(crate::modules::response_cache::provider());
            providers.add(crate::modules::query_listing::provider());
            providers.add(crate::modules::suspicious_login::provider());
            providers.add(crate::modules::missing_pages::provider());
            providers.add(crate::modules::health::provider());
            providers.add(crate::modules::csp::provider());
        })
        .with_config(|config, env| {
            // Mac dinh cua medialibrary (disk `public`, queue `media`) khong
            // hop LaraNAS: thumbnail nam tren FILESYSTEM_DISK nhu truoc, job
            // don file media chay tren queue `default` cua worker hien co.
            let mut media = config.section::<spatie_medialibrary::Config>().clone();
            if env
                .get::<String>("MEDIA_DISK")
                .is_none_or(|disk| disk.trim().is_empty())
            {
                media.disk = config.section::<Filesystems>().default.clone();
            }
            if env.get::<String>("MEDIA_QUEUE").is_none() {
                media.queue_name = "default".into();
            }
            config.set(media);

            // Log drive, mac dinh giu 3650 ngay (`activitylog:clean`); bang mac dinh `activity_log`.
            let mut activity = config.section::<spatie_activitylog::Config>().clone();
            activity.default_log_name = Some(LOG_NAME.into());
            activity.clean_after_days = env
                .get::<u32>("ACTIVITYLOG_CLEAN_AFTER_DAYS")
                .filter(|days| *days > 0)
                .unwrap_or(ACTIVITY_CLEAN_AFTER_DAYS);
            config.set(activity);

            // Chay sau default cua provider (thu tu: provider, roi configure).
            crate::modules::response_cache::configure(config, env);
            crate::modules::query_listing::configure(config, env);
            crate::modules::suspicious_login::configure(config, env);
            crate::modules::missing_pages::configure(config, env);
            crate::modules::health::configure(config, env);
            crate::modules::csp::configure(config, env);
        })
        .with_services(|app| {
            app.instance(FrameworkDisks::default());
            app.instance(crate::services::remote_disk::RemoteFakes::default());
            crate::modules::url_signing::register(app);
            app.singleton(|app| async move { Ok(media_disks::library(app.config())) });
        })
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_routing(|routing, config| {
            // API dang ky trong nhom web (co session) — xem routes/web.rs.
            // Khong dang ky `.api(...)` nua: nhom api stateless, session
            // guard (login/logout/profile) khong chay tren do.
            routing
                .web(routes::web::routes)
                .channels(routes::channels::routes)
                .health("/up");
            // Lop tuong thich Nextcloud. Route khong nhom (Basic auth) va phan trinh duyet
            // cua Login Flow v2 (nhom web) cung mot cong tac.
            if config.section::<NextcloudConfig>().enabled {
                routing
                    .web(routes::web::nextcloud_routes)
                    .routes(routes::nextcloud::routes);
            }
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
            // Lớp tương thích Nextcloud: method WebDAV đổi thành POST trước khi route
            // (router không nhận PROPFIND, MKCOL…). Phải là middleware global.
            if config.section::<NextcloudConfig>().enabled {
                middleware.append(dav_methods);
            }
            // Ngoài mọi guard: 403 của route nào cũng được đếm, và nhật ký biết IP của request.
            middleware.append(watch_access);
            crate::modules::csp::install(middleware, config);
            crate::modules::missing_pages::install(middleware, config);
            middleware.web(|web| {
                web.append(LimitUploads::megabytes(upload_mb));
                // Phai dung TRUOC inertia: chi lop ngoai moi thay HTML da render.
                web.append(crate::modules::response_cache::CachePublic::new());
                web.append(inertia::middleware(HandleInertiaRequests));
                web.append(BearerSkipsForgery::new());
                web.append(crate::modules::suspicious_login::device_cookie());
            });
        })
        // Sau moi provider boot (ke ca migration cua refresh_database): tao
        // Default_Disk neu can va nap Storage_Disk dang bat (Req 7.1, 7.2).
        .booted(boot_disks)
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
            // Lỗi của lớp tương thích Nextcloud: XML `d:error` dưới `/remote.php/dav`,
            // envelope OCS `failure` ở những nơi khác, 401 luôn kèm thử thách Basic.
            errors.render(|error: &nextcloud::errors::CompatError, request, status| {
                Some(nextcloud::errors::render(error, request, status))
            });
            // CSRF het han: chi Inertia duoc redirect back (303) kem flash
            // `status`; con lai de framework tra 403 + `X-CSRF-Error`.
            errors.render(|_: &TokenMismatch, request, _| {
                request.header("X-Inertia")?;
                Some(Redirect::back().status(303).with("status", messages::page_expired()))
            });
            // 405 tren `/api/*` luon la JSON, ke ca khi khong gui `Accept`
            // (route API nam trong nhom web nen framework tra trang HTML).
            errors.respond(|response, _error, request| {
                let path = request.path();
                if response.status().as_u16() == 405 && (path == "/api" || path.starts_with("/api/")) {
                    return respond::message_only("Method Not Allowed").with_status(405);
                }
                response
            });
        })
}

pub fn create() -> Application {
    configure().create()
}
