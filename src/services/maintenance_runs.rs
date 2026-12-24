//! Lan chay gan nhat cua cac tac vu bao tri chunk (`maintenance_runs`), cho dashboard admin.
//! Job va lenh console deu ghi qua `track`, nen ca hai cach chay deu hien len.
use laravel::db;
use laravel::time::Timestamp;
use serde_json::{Value, json};

pub const CHUNKS_GC: &str = "chunks:gc";
pub const CHUNKS_RECONCILE: &str = "chunks:reconcile";
pub const CHUNKS_TIER: &str = "chunks:tier";
pub const TASKS: [&str; 3] = [CHUNKS_GC, CHUNKS_RECONCILE, CHUNKS_TIER];

pub struct MaintenanceRuns;

impl MaintenanceRuns {
    /// Chay `work`, ghi mot dong ket qua roi tra lai ket qua goc. Loi khi ghi chi log,
    /// khong lam hong tac vu bao tri.
    pub async fn track<T>(
        task: &'static str,
        work: impl Future<Output = laravel::Result<T>>,
        report: impl FnOnce(&T) -> Value,
    ) -> laravel::Result<T> {
        let started: Timestamp = laravel::now().into();
        let result = work.await;
        let (succeeded, report_json, error) = match &result {
            Ok(value) => (true, Some(report(value).to_string()), None),
            Err(err) => (false, None, Some(err.to_string())),
        };
        let finished: Timestamp = laravel::now().into();
        if let Err(err) = db::query!(
            "INSERT INTO maintenance_runs (task, succeeded, report, error, started_at, finished_at) \
             VALUES ({task}, {succeeded}, {report_json}, {error}, {started}, {finished})"
        )
        .insert()
        .await
        {
            tracing::warn!(%err, task, "cannot record maintenance run");
        }
        result
    }

    /// Dong moi nhat cua moi tac vu trong `TASKS`; `null` khi tac vu chua chay lan nao.
    pub async fn latest() -> laravel::Result<Value> {
        let mut out = serde_json::Map::new();
        for task in TASKS {
            let row = db::query!(
                "SELECT succeeded, report, error, finished_at FROM maintenance_runs \
                 WHERE task = {task} ORDER BY finished_at DESC, id DESC LIMIT 1"
            )
            .select_one()
            .await?;
            let value = match row {
                Some(row) => {
                    let report: Option<String> = row.try_get("report")?;
                    json!({
                        "succeeded": row.try_get::<bool>("succeeded")?,
                        "report": report.and_then(|r| serde_json::from_str::<Value>(&r).ok()),
                        "error": row.try_get::<Option<String>>("error")?,
                        "finished_at": row.try_get::<Timestamp>("finished_at")?,
                    })
                }
                None => Value::Null,
            };
            out.insert(task.to_string(), value);
        }
        Ok(Value::Object(out))
    }

    /// Cac lan chay gan nhat (moi tac vu lan luot), moi nhat truoc; `task` = chi mot tac vu.
    pub async fn history(task: Option<&str>, limit: i64) -> laravel::Result<Vec<Value>> {
        let limit = limit.clamp(1, 200);
        let rows = match task {
            Some(task) => {
                db::query!(
                    "SELECT id, task, succeeded, report, error, started_at, finished_at FROM maintenance_runs \
                     WHERE task = {task} ORDER BY finished_at DESC, id DESC LIMIT {limit}"
                )
                .select()
                .await?
            }
            None => {
                db::query!(
                    "SELECT id, task, succeeded, report, error, started_at, finished_at FROM maintenance_runs \
                     ORDER BY finished_at DESC, id DESC LIMIT {limit}"
                )
                .select()
                .await?
            }
        };
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let report: Option<String> = row.try_get("report")?;
            out.push(json!({
                "id": row.try_get::<i64>("id")?,
                "task": row.try_get::<String>("task")?,
                "succeeded": row.try_get::<bool>("succeeded")?,
                "report": report.and_then(|r| serde_json::from_str::<Value>(&r).ok()),
                "error": row.try_get::<Option<String>>("error")?,
                "started_at": row.try_get::<Timestamp>("started_at")?,
                "finished_at": row.try_get::<Timestamp>("finished_at")?,
            }));
        }
        Ok(out)
    }
}
