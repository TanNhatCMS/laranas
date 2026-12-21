#[derive(Clone, Copy)]
struct DocServices;

impl DocServices {
    fn should_check_health(&self) -> bool {
        true
    }
}

impl spatie_health::checks::DatabaseDiagnostics for DocServices {
    fn ping(&self, _: &str) -> spatie_health::Result<()> {
        Ok(())
    }
    fn database_size_mb(&self, _: &str) -> spatie_health::Result<f64> {
        Ok(100.0)
    }
    fn table_size_mb(&self, _: &str, _: &str) -> spatie_health::Result<f64> {
        Ok(10.0)
    }
    fn connection_count(&self, _: &str) -> spatie_health::Result<u64> {
        Ok(5)
    }
}

impl spatie_health::checks::RedisDiagnostics for DocServices {
    fn ping(&self, _: &str) -> spatie_health::Result<bool> {
        Ok(true)
    }
    fn used_memory_bytes(&self, _: &str) -> spatie_health::Result<u64> {
        Ok(100 * 1024 * 1024)
    }
}

impl spatie_health::checks::Supervisor for DocServices {
    fn status(&self) -> spatie_health::Result<spatie_health::checks::SupervisorStatus> {
        Ok(spatie_health::checks::SupervisorStatus::Running)
    }
}

impl spatie_health::checks::Broadcaster for DocServices {
    fn channels(&self, _: &str, _: std::time::Duration) -> spatie_health::Result<serde_json::Value> {
        Ok(serde_json::json!({"channels": {}}))
    }
}

impl spatie_health::checks::BackupSource for DocServices {
    fn files(&self) -> spatie_health::Result<Vec<spatie_health::checks::BackupFile>> {
        Ok(vec![])
    }
}

impl spatie_health::notifications::Mailer for DocServices {
    fn send(&self, _: &str, _: &[String], _: &str, _: &str) -> spatie_health::Result<()> {
        Ok(())
    }
}
