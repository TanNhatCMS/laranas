use laravel::prelude::*;
use serde_json::json;

use crate::http::{respond, validate};
use crate::jobs::{ChunkGcJob, ChunkReconcileJob, ChunkTierJob};
use crate::services::maintenance_runs::{CHUNKS_GC, CHUNKS_RECONCILE, CHUNKS_TIER, MaintenanceRuns, TASKS};
use crate::services::messages;

/// POST /api/v1/admin/maintenance/runs — `{task?, limit?}` (limit 1–200, mac dinh 50).
/// Lich su chay cac tac vu bao tri chunk, kem lan chay gan nhat cua tung tac vu.
pub async fn index(request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let task = validate::as_str(&body, "task").filter(|t| !t.is_empty());
    if let Some(task) = task
        && !TASKS.contains(&task)
    {
        return Ok(respond::bad_request(messages::in_list("task")));
    }
    let limit = validate::as_i64(&body, "limit").unwrap_or(50);
    Ok(respond::ok(json!({
        "tasks": TASKS,
        "latest": MaintenanceRuns::latest().await?,
        "runs": MaintenanceRuns::history(task, limit).await?,
    })))
}

/// POST /api/v1/admin/maintenance/runs/create — `{task}`. Xep tac vu vao queue de queue worker
/// chay ngay (giong lich chay); ket qua hien o `index` khi job xong.
pub async fn store(request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(task) = validate::as_str(&body, "task") else {
        return Ok(respond::bad_request(messages::required("task")));
    };
    match task {
        CHUNKS_GC => {
            ChunkGcJob::dispatch(ChunkGcJob).await?;
        }
        CHUNKS_RECONCILE => {
            ChunkReconcileJob::dispatch(ChunkReconcileJob).await?;
        }
        CHUNKS_TIER => {
            ChunkTierJob::dispatch(ChunkTierJob).await?;
        }
        _ => return Ok(respond::bad_request(messages::in_list("task"))),
    }
    Ok(respond::ok_msg(
        "Đã xếp tác vụ bảo trì vào hàng đợi.",
        json!({ "task": task, "status": "queued" }),
    ))
}
