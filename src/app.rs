use laravel::config::filesystems::Filesystems;
use laravel::foundation::ApplicationBuilder;
use laravel::http::middleware::{LimitUploads, PreventRequestForgery};
use laravel::model::Model;
use laravel::{Application, inertia, model};
use spatie_medialibrary::{DefaultPathGenerator, MediaLibrary};

use crate::config::UploadConfig;
use crate::http::guards::AuthFailure;
use crate::http::middleware::{BearerSkipsForgery, HandleInertiaRequests};
use crate::http::respond;
use crate::models::{File, User, thumbnail_collection};
use crate::routes;
use crate::services::activity_log::LOG_NAME;
use crate::services::disk_registry::{FrameworkDisks, boot_disks};

/// Thoi gian giu nhat ky hoat dong (ngay) cho ctivitylog:clean.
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
            // Chi dung duong ghi; bang ctivity_log do migration cua LaraNAS so huu.
            providers.add(spatie_activitylog::service_provider().without_migrations());
        })
        .with_config(|config, env| {
            // Mac dinh cua medialibrary (disk `public`, queue `media`) khong
            // hop LaraNAS: thumbnail nam tren FILESYSTEM_DISK nhu truoc, job
            // don file media chay tren queue `default` cua worker hien co.
            let mut media = config.section::<spatie_medialibrary::Config>().clone();
            if env.get::<String>("MEDIA_DISK").is_none() {
                media.disk = config.section::<Filesystems>().default.clone();
            }
            if env.get::<String>("MEDIA_QUEUE").is_none() {
                media.queue_name = "default".into();
            }
            config.set(media);

            // Log drive, giu 3650 ngay (ctivitylog:clean); bang mac dinh ctivity_log.
            let mut activity = config.section::<spatie_activitylog::Config>().clone();
            activity.default_log_name = Some(LOG_NAME.into());
            activity.clean_after_days = ACTIVITY_CLEAN_AFTER_DAYS;
            config.set(activity);
        })
        .with_services(|app| {
            app.instance(FrameworkDisks::default());
            app.singleton(|app| async move {
                let mut library = MediaLibrary::from_config(app.config());
                library
                    .path_generator(DefaultPathGenerator { prefix: "media".into() })
                    .register_collection(File::META.morph, thumbnail_collection());
                Ok(library)
            });
        })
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
        // Sau moi provider boot (ke ca migration cua efresh_database): tao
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
        })
}

pub fn create() -> Application {
    configure().create()
}
