use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::{respond, validate};
use crate::models::{DiskMigration, PlacementRule, User};
use crate::services::disk_migration::{DiskMigrationService, MigrateError};
use crate::services::disk_registry::{
    CreateDiskInput, DiskConfig, DiskError, DiskExtras, DiskRegistry, LocalDiskConfig, S3DiskConfig, UpdateDiskInput,
    disk_to_json,
};
use crate::services::placement::{self, PlacementError};
use crate::services::{disk_sources, disk_usage, messages};

/// Anh xa `DiskError` -> HTTP: 400 cau hinh sai, 404 khong thay, 409 xung dot.
pub(super) fn disk_error(err: DiskError) -> respond::ApiResult {
    Ok(match err {
        DiskError::HasFiles(_)
        | DiskError::IsDefault
        | DiskError::DisableHasFiles(_)
        | DiskError::HasThumbnails(_)
        | DiskError::HasPlacementRules(_) => respond::fail(409, err.to_string()),
        DiskError::DriverOrMountPathLocked
        | DiskError::InvalidMountPath(_)
        | DiskError::ConnectionFailed(_)
        | DiskError::InvalidConfig(_) => respond::bad_request(err.to_string()),
        DiskError::NotFound => respond::not_found(err.to_string()),
        DiskError::Secret => respond::fail(500, err.to_string()),
        DiskError::Database(err) => return Err(err),
    })
}

fn migrate_error(err: MigrateError) -> respond::ApiResult {
    match err {
        MigrateError::Other(err) => Err(err),
        other => Ok(respond::fail(other.status(), other.to_string())),
    }
}

fn placement_error(err: PlacementError) -> respond::ApiResult {
    Ok(match err {
        PlacementError::InvalidTarget => respond::bad_request(err.to_string()),
        PlacementError::DiskNotFound
        | PlacementError::FolderNotFound
        | PlacementError::DriveNotFound
        | PlacementError::NotFound => respond::not_found(err.to_string()),
        PlacementError::Duplicate => respond::fail(409, err.to_string()),
        PlacementError::Db(err) => return Err(err),
    })
}

/// Truong tuy chon kieu bool: co nhung sai kieu -> loi 400.
fn opt_bool(body: &Value, field: &str) -> Result<Option<bool>, Response> {
    match body.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(respond::bad_request(format!("Trường {field} phải là true hoặc false."))),
    }
}

/// Truong tuy chon kieu chuoi: co nhung sai kieu -> loi 400.
fn opt_str(body: &Value, field: &str) -> Result<Option<String>, Response> {
    match body.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.trim().to_string())),
        Some(_) => Err(respond::bad_request(format!("Trường {field} phải là chuỗi."))),
    }
}

/// Truong tuy chon kieu so nguyen duong: co nhung sai kieu -> loi 400.
fn opt_u64(body: &Value, field: &str) -> Result<Option<u64>, Response> {
    match body.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .map(Some)
            .ok_or_else(|| respond::bad_request(format!("Trường {field} phải là số nguyên dương."))),
    }
}

fn required_id(body: &Value, field: &str) -> Result<u64, Response> {
    validate::as_u64(body, field).ok_or_else(|| respond::bad_request(messages::required(field)))
}

fn migration_json(m: &DiskMigration) -> Value {
    json!({
        "id": m.id,
        "source_disk_id": m.source_disk_id,
        "target_disk_id": m.target_disk_id,
        "status": m.status,
        "total_files": m.total_files,
        "moved_files": m.moved_files,
        "failed_files": m.failed_files,
        "bytes_moved": m.bytes_moved,
        "started_at": m.started_at,
        "finished_at": m.finished_at,
        "created_at": m.created_at,
    })
}

fn rule_json(rule: &PlacementRule) -> Value {
    json!({
        "id": rule.id,
        "folder_id": rule.folder_id,
        "shared_drive_id": rule.shared_drive_id,
        "disk_id": rule.disk_id,
    })
}

/// POST /api/v1/admin/disks — moi disk kem Disk_Usage va Disk_Health (khong co secret).
pub async fn index(_request: Request) -> respond::ApiResult {
    let disks: Vec<Value> = DiskRegistry::list_with_usage()
        .await?
        .iter()
        .map(|summary| summary.to_json(true))
        .collect();
    Ok(respond::ok(json!({ "disks": disks })))
}

/// Dung `CreateDiskInput` tu body; loi dau vao tra ve `Response` 400.
fn create_input(body: &Value) -> Result<CreateDiskInput, Response> {
    let name = opt_str(body, "name")?.unwrap_or_default();
    if name.is_empty() {
        return Err(respond::bad_request(messages::disk_name_required()));
    }
    let read_only = opt_bool(body, "read_only")?.unwrap_or(false);
    let config = match validate::as_str(body, "driver") {
        Some("local") => {
            let mount_path = opt_str(body, "mount_path")?.unwrap_or_default();
            if mount_path.is_empty() {
                return Err(respond::bad_request(messages::disk_config_incomplete("mount_path")));
            }
            DiskConfig::Local(LocalDiskConfig { mount_path })
        }
        Some("s3") => {
            let bucket = opt_str(body, "bucket")?.unwrap_or_default();
            if bucket.is_empty() {
                return Err(respond::bad_request(messages::disk_config_incomplete("bucket")));
            }
            let access_key = opt_str(body, "access_key")?.filter(|k| !k.is_empty());
            let secret_key = match body.get("secret_key") {
                None | Some(Value::Null) => None,
                Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
                Some(Value::String(_)) => None,
                Some(_) => return Err(respond::bad_request("Trường secret_key phải là chuỗi.")),
            };
            if access_key.is_some() != secret_key.is_some() {
                return Err(respond::bad_request(
                    "access_key và secret_key phải được cung cấp cùng nhau.",
                ));
            }
            let mut s3 = S3DiskConfig {
                bucket,
                region: opt_str(body, "region")?
                    .filter(|r| !r.is_empty())
                    .unwrap_or_else(|| "us-east-1".to_string()),
                endpoint: opt_str(body, "endpoint")?.filter(|e| !e.is_empty()),
                path_style: opt_bool(body, "path_style")?.unwrap_or(false),
                public_url: opt_str(body, "public_url")?.filter(|u| !u.is_empty()),
                access_key,
                secret_key_encrypted: None,
                credentials_from_env: false,
            };
            if let Some(secret) = secret_key
                && let Err(err) = s3.set_secret_key(&secret)
            {
                return Err(respond::fail(500, err.to_string()));
            }
            DiskConfig::S3(s3)
        }
        _ => return Err(respond::bad_request(messages::in_list("driver"))),
    };
    Ok(CreateDiskInput {
        name,
        read_only,
        config,
    })
}

/// POST /api/v1/admin/disk-sources — nguon o dia do he thong khai bao (khong co khoa bi mat).
pub async fn sources(_request: Request) -> respond::ApiResult {
    let sources: Vec<Value> = disk_sources::all()
        .iter()
        .map(disk_sources::Source::to_public_json)
        .collect();
    Ok(respond::ok(json!({ "sources": sources })))
}
/// `quota_bytes` tuy chon: vang mat = khong doi, `null` = go gioi han, so nguyen duong = dat.
fn quota_field(body: &Value) -> Result<Option<Option<u64>>, Response> {
    match body.get("quota_bytes") {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(value) => match value.as_u64() {
            Some(bytes) if bytes > 0 => Ok(Some(Some(bytes))),
            _ => Err(respond::bad_request(
                "Trường quota_bytes phải là số nguyên dương hoặc null.",
            )),
        },
    }
}
/// Dung `CreateDiskInput` + phan phu tu mot nguon he thong: `{source, name?, read_only?, quota_bytes?}`.
fn create_from_source(body: &Value, key: &str) -> Result<(CreateDiskInput, DiskExtras), Response> {
    let Some(source) = disk_sources::find(key) else {
        return Err(respond::not_found(
            "Không tìm thấy nguồn ổ đĩa trong cấu hình hệ thống.".to_string(),
        ));
    };
    let name = opt_str(body, "name")?
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| source.label());
    let read_only = opt_bool(body, "read_only")?.unwrap_or(false);
    let (config, mut extras) = source.to_disk().map_err(|err| respond::bad_request(err.to_string()))?;
    extras.quota_bytes = quota_field(body)?.flatten();
    Ok((
        CreateDiskInput {
            name,
            read_only,
            config,
        },
        extras,
    ))
}
/// Dung o dia tu `kind` + thong tin ket noi nhap tay (moi o dia mot bo thong tin rieng).
/// Cac truong khong dien lay mac dinh theo loai (xem `disk_sources`).
fn create_from_kind(body: &Value, kind: &str) -> Result<(CreateDiskInput, DiskExtras), Response> {
    if !disk_sources::KINDS.contains(&kind) {
        let message = if disk_sources::PLANNED_KINDS.contains(&kind) {
            "Loại kết nối này chưa được hỗ trợ."
        } else {
            "Loại kết nối không hợp lệ."
        };
        return Err(respond::bad_request(message));
    }
    let name = opt_str(body, "name")?.filter(|n| !n.is_empty());
    let Some(name) = name else {
        return Err(respond::bad_request(messages::disk_name_required()));
    };
    let mut fields = body.clone();
    fields["key"] = json!("manual");
    let source = serde_json::from_value::<disk_sources::Source>(fields)
        .map_err(|_| respond::bad_request("Thông tin kết nối không hợp lệ."))?;
    let read_only = opt_bool(body, "read_only")?.unwrap_or(false);
    let (config, mut extras) = source.to_disk().map_err(|err| respond::bad_request(err.to_string()))?;
    extras.quota_bytes = quota_field(body)?.flatten();
    Ok((
        CreateDiskInput {
            name,
            read_only,
            config,
        },
        extras,
    ))
}
/// POST /api/v1/admin/disks/create — `{source, name?, quota_bytes?}` (nguon tu cau hinh he thong),
/// `{kind, name, ...ket noi, quota_bytes?}` (nhap tay theo loai) hoac `{name, driver: local|s3, ...}` (cu).
pub async fn store(request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let created = match (validate::as_str(&body, "source"), validate::as_str(&body, "kind")) {
        (Some(key), _) => create_from_source(&body, key),
        (None, Some(kind)) => create_from_kind(&body, kind),
        (None, None) => create_input(&body).and_then(|input| {
            let quota_bytes = quota_field(&body)?.flatten();
            Ok((
                input,
                DiskExtras {
                    quota_bytes,
                    ..DiskExtras::default()
                },
            ))
        }),
    };
    let (input, extras) = match created {
        Ok(created) => created,
        Err(response) => return Ok(response),
    };
    match DiskRegistry::create_with(input, extras).await {
        Ok(disk) => {
            disk_usage::invalidate(disk.id);
            Ok(Json(json!({
                "success": true,
                "message": "Đã thêm ổ đĩa.",
                "data": { "disk": disk_to_json(&disk, true) },
            }))
            .with_status(201))
        }
        Err(err) => disk_error(err),
    }
}

/// POST /api/v1/admin/disks/update — `{disk_id, name?, is_enabled?, read_only?}`.
/// `driver` / `mount_path` chi de bi tu choi khi disk da co tep (Req 1.11).
pub async fn update(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let parsed = (|| {
        Ok::<_, Response>((
            required_id(&body, "disk_id")?,
            UpdateDiskInput {
                name: opt_str(&body, "name")?,
                is_enabled: opt_bool(&body, "is_enabled")?,
                read_only: opt_bool(&body, "read_only")?,
                driver: opt_str(&body, "driver")?,
                mount_path: opt_str(&body, "mount_path")?,
            },
        ))
    })();
    let (disk_id, input) = match parsed {
        Ok(parsed) => parsed,
        Err(response) => return Ok(response),
    };
    let quota = match quota_field(&body) {
        Ok(quota) => quota,
        Err(response) => return Ok(response),
    };
    let updated = match DiskRegistry::update(Some(admin.id), disk_id, input).await {
        Ok(disk) => match quota {
            Some(quota_bytes) => DiskRegistry::set_quota(Some(admin.id), disk_id, quota_bytes)
                .await
                .map(|_| disk),
            None => Ok(disk),
        },
        Err(err) => Err(err),
    };
    match updated {
        Ok(_) => {
            let disk = match DiskRegistry::find(disk_id).await {
                Ok(disk) => disk,
                Err(err) => return disk_error(err),
            };
            disk_usage::invalidate(disk_id);
            Ok(respond::ok(json!({ "disk": disk_to_json(&disk, true) })))
        }
        Err(err) => disk_error(err),
    }
}

/// POST /api/v1/admin/disks/delete — `{disk_id}`. Chi xoa dong DB.
pub async fn destroy(request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let disk_id = match required_id(&body, "disk_id") {
        Ok(id) => id,
        Err(response) => return Ok(response),
    };
    match DiskRegistry::delete(disk_id).await {
        Ok(()) => {
            disk_usage::invalidate(disk_id);
            Ok(respond::ok(json!({ "disk_id": disk_id })))
        }
        Err(err) => disk_error(err),
    }
}

/// POST /api/v1/admin/disks/default — `{disk_id}`.
pub async fn set_default(request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let disk_id = match required_id(&body, "disk_id") {
        Ok(id) => id,
        Err(response) => return Ok(response),
    };
    // `files.disk_id IS NULL` thuoc ve disk mac dinh nen Disk_Usage cua ca hai disk doi.
    let previous = DiskRegistry::list_with_usage()
        .await?
        .into_iter()
        .find(|s| s.disk.is_default)
        .map(|s| s.disk.id);
    match DiskRegistry::set_default(disk_id).await {
        Ok(()) => {
            disk_usage::invalidate(disk_id);
            if let Some(previous) = previous {
                disk_usage::invalidate(previous);
            }
            Ok(respond::ok(json!({ "disk_id": disk_id })))
        }
        Err(err) => disk_error(err),
    }
}

/// POST /api/v1/admin/disks/rescan — `{disk_id}`. Chi doc, khong sua du lieu.
pub async fn rescan(request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let disk_id = match required_id(&body, "disk_id") {
        Ok(id) => id,
        Err(response) => return Ok(response),
    };
    match DiskRegistry::rescan(disk_id).await {
        Ok(report) => Ok(respond::ok(json!({ "report": report }))),
        Err(err) => disk_error(err),
    }
}

/// POST /api/v1/admin/disks/usage — `{disk_id}`. Disk_Usage, muc canh bao va SMART (neu co).
pub async fn usage(request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let disk_id = match required_id(&body, "disk_id") {
        Ok(id) => id,
        Err(response) => return Ok(response),
    };
    let disk = match DiskRegistry::find(disk_id).await {
        Ok(disk) => disk,
        Err(err) => return disk_error(err),
    };
    let usage = disk_usage::usage(&disk).await?;
    let level = match (usage.total, usage.free) {
        (Some(total), Some(free)) => Some(disk_usage::classify(total, free)),
        _ => None,
    };
    let smart = disk_usage::smart(&disk).await;
    Ok(respond::ok(json!({
        "disk_id": disk.id,
        "usage": usage,
        "level": level,
        "health": { "status": disk.health_status, "message": disk.health_message, "checked_at": disk.health_checked_at },
        "smart": smart,
    })))
}

/// POST /api/v1/admin/disks/migrate — `{source_disk_id, target_disk_id}`.
pub async fn migrate(request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let ids = required_id(&body, "source_disk_id").and_then(|s| Ok((s, required_id(&body, "target_disk_id")?)));
    let (source, target) = match ids {
        Ok(ids) => ids,
        Err(response) => return Ok(response),
    };
    match DiskMigrationService::create(source, target).await {
        Ok(migration) => Ok(Json(json!({
            "success": true,
            "message": "Đã tạo tác vụ di chuyển dữ liệu.",
            "data": { "migration": migration_json(&migration) },
        }))
        .with_status(201)),
        Err(err) => migrate_error(err),
    }
}

/// POST /api/v1/admin/disks/migrations/list — `{migration_id?, disk_id?}`: mot tac vu hoac danh sach moi nhat.
pub async fn migrations_show(request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let parsed = opt_u64(&body, "migration_id").and_then(|m| Ok((m, opt_u64(&body, "disk_id")?)));
    let (migration_id, disk_id) = match parsed {
        Ok(parsed) => parsed,
        Err(response) => return Ok(response),
    };
    if let Some(id) = migration_id {
        return Ok(match DiskMigration::find(id).await? {
            Some(m) => respond::ok(json!({ "migration": migration_json(&m) })),
            None => respond::not_found(messages::not_found("Tác vụ di chuyển")),
        });
    }
    let mut migrations: Vec<DiskMigration> = DiskMigration::query().order_by(DiskMigration::id).get().await?;
    migrations.reverse();
    if let Some(disk_id) = disk_id {
        migrations.retain(|m| m.source_disk_id == disk_id || m.target_disk_id == disk_id);
    }
    let items: Vec<Value> = migrations.iter().map(migration_json).collect();
    Ok(respond::ok(json!({ "migrations": items })))
}

/// POST /api/v1/admin/disks/migrations/cancel — `{migration_id}`.
pub async fn migrations_cancel(request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let id = match required_id(&body, "migration_id") {
        Ok(id) => id,
        Err(response) => return Ok(response),
    };
    let Some(migration) = DiskMigration::find(id).await? else {
        return Ok(respond::not_found(messages::not_found("Tác vụ di chuyển")));
    };
    if migration.status != "queued" && migration.status != "running" {
        return Ok(respond::fail(409, "Tác vụ di chuyển đã kết thúc, không thể hủy."));
    }
    DiskMigrationService::cancel(id).await?;
    let updated = DiskMigration::find(id).await?.unwrap_or(migration);
    Ok(respond::ok(json!({ "migration": migration_json(&updated) })))
}

/// POST /api/v1/admin/placement-rules — danh sach rule.
pub async fn placement_rules_index(_request: Request) -> respond::ApiResult {
    let rules: Vec<Value> = placement::list_rules().await?.iter().map(rule_json).collect();
    Ok(respond::ok(json!({ "placement_rules": rules })))
}

/// POST /api/v1/admin/placement-rules/create — `{disk_id, folder_id | shared_drive_id}`.
pub async fn placement_rules_store(request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let parsed = required_id(&body, "disk_id").and_then(|disk| {
        let folder = opt_u64(&body, "folder_id")?;
        let drive = opt_u64(&body, "shared_drive_id")?;
        Ok((disk, folder, drive))
    });
    let (disk_id, folder_id, drive_id) = match parsed {
        Ok(parsed) => parsed,
        Err(response) => return Ok(response),
    };
    match placement::store_rule(folder_id, drive_id, disk_id).await {
        Ok(rule) => Ok(Json(json!({
            "success": true,
            "message": "Đã tạo quy tắc đặt tệp.",
            "data": { "placement_rule": rule_json(&rule) },
        }))
        .with_status(201)),
        Err(err) => placement_error(err),
    }
}

/// POST /api/v1/admin/placement-rules/delete — `{id}`.
pub async fn placement_rules_destroy(request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let id = match required_id(&body, "id") {
        Ok(id) => id,
        Err(response) => return Ok(response),
    };
    match placement::destroy_rule(id).await {
        Ok(()) => Ok(respond::ok(json!({ "id": id }))),
        Err(err) => placement_error(err),
    }
}
