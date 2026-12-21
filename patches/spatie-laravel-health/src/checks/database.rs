use crate::{Check, CheckResult, Context, Error, Result};
use serde_json::json;
use std::{collections::BTreeMap, sync::Arc};

/// Diagnostics on application-owned connections. Sizes use 1,048,576 bytes per MB.
pub trait DatabaseDiagnostics: Send + Sync {
    fn ping(&self, connection: &str) -> Result<()>;
    fn database_size_mb(&self, connection: &str) -> Result<f64>;
    fn table_size_mb(&self, connection: &str, table: &str) -> Result<f64>;
    fn connection_count(&self, connection: &str) -> Result<u64>;
}

/// Diagnostics using the application's Laravel database manager.
#[derive(Default)]
pub struct LaravelDatabase;

impl LaravelDatabase {
    fn connection(name: &str) -> Result<laravel::db::Connection> {
        Ok(if name == "default" {
            laravel::db::default_connection()?
        } else {
            laravel::db::connection(name)?
        })
    }
}

impl DatabaseDiagnostics for LaravelDatabase {
    fn ping(&self, connection: &str) -> Result<()> {
        tokio::runtime::Handle::current()
            .block_on(Self::connection(connection)?.query("SELECT 1").select())?;
        Ok(())
    }
    fn database_size_mb(&self, connection: &str) -> Result<f64> {
        let connection = Self::connection(connection)?;
        let sql = match connection.driver() {
            laravel::db::Driver::Sqlite => {
                "SELECT page_count * page_size AS bytes FROM pragma_page_count(), pragma_page_size()"
            }
            laravel::db::Driver::Postgres => "SELECT pg_database_size(current_database()) AS bytes",
            laravel::db::Driver::MySql | laravel::db::Driver::MariaDb => {
                "SELECT CAST(COALESCE(SUM(data_length + index_length), 0) AS SIGNED) AS bytes FROM information_schema.tables WHERE table_schema = DATABASE()"
            }
        };
        let bytes = tokio::runtime::Handle::current()
            .block_on(connection.query(sql).select_one())?
            .ok_or_else(|| Error::Invalid("database did not return its size".into()))?
            .try_get::<i64>("bytes")?;
        Ok(bytes as f64 / 1024.0 / 1024.0)
    }
    fn table_size_mb(&self, name: &str, table: &str) -> Result<f64> {
        let connection = Self::connection(name)?;
        let sql = match connection.driver() {
            laravel::db::Driver::Postgres => {
                "SELECT pg_total_relation_size(CAST($1 AS regclass)) AS bytes"
            }
            laravel::db::Driver::MySql | laravel::db::Driver::MariaDb => {
                "SELECT CAST(data_length + index_length AS SIGNED) AS bytes FROM information_schema.tables WHERE table_schema = DATABASE() AND table_name = ?"
            }
            laravel::db::Driver::Sqlite => {
                return Err(Error::Invalid(
                    "SQLite does not expose portable per-table sizes".into(),
                ));
            }
        };
        let bytes = tokio::runtime::Handle::current()
            .block_on(connection.query(sql).bind(table).select_one())?
            .ok_or_else(|| Error::Invalid(format!("table {table} was not found")))?
            .try_get::<i64>("bytes")?;
        Ok(bytes as f64 / 1024.0 / 1024.0)
    }
    fn connection_count(&self, name: &str) -> Result<u64> {
        let connection = Self::connection(name)?;
        let sql = match connection.driver() {
            laravel::db::Driver::Postgres => "SELECT COUNT(*) AS connections FROM pg_stat_activity",
            laravel::db::Driver::MySql | laravel::db::Driver::MariaDb => {
                "SELECT CAST(COUNT(*) AS SIGNED) AS connections FROM information_schema.PROCESSLIST"
            }
            laravel::db::Driver::Sqlite => {
                return Err(Error::Invalid(
                    "SQLite has no server connection count".into(),
                ));
            }
        };
        let count = tokio::runtime::Handle::current()
            .block_on(connection.query(sql).select_one())?
            .ok_or_else(|| Error::Invalid("database returned no connection count".into()))?
            .try_get::<i64>("connections")?;
        Ok(u64::try_from(count)?)
    }
}

#[must_use]
pub struct DatabaseCheck {
    probe: Arc<dyn DatabaseDiagnostics>,
    connection: String,
}
impl DatabaseCheck {
    pub fn new(probe: Arc<dyn DatabaseDiagnostics>) -> Self {
        Self {
            probe,
            connection: "default".into(),
        }
    }
    pub fn connection_name(mut self, connection: impl Into<String>) -> Self {
        self.connection = connection.into();
        self
    }
}
impl Check for DatabaseCheck {
    fn default_name(&self) -> &'static str {
        "Database"
    }
    fn run(&self, _: &Context<'_>) -> Result<CheckResult> {
        let result = CheckResult::make().meta(json!({"connection_name":self.connection}));
        Ok(match self.probe.ping(&self.connection) {
            Ok(()) => result,
            Err(_) => result.failed("Could not connect to the database"),
        })
    }
}

#[must_use]
pub struct DatabaseSizeCheck {
    probe: Arc<dyn DatabaseDiagnostics>,
    connection: String,
    maximum_gb: f64,
}
impl DatabaseSizeCheck {
    pub fn new(probe: Arc<dyn DatabaseDiagnostics>) -> Self {
        Self {
            probe,
            connection: "default".into(),
            maximum_gb: 1.0,
        }
    }
    pub fn connection_name(mut self, connection: impl Into<String>) -> Self {
        self.connection = connection.into();
        self
    }
    pub fn fail_when_size_above_gb(mut self, maximum: f64) -> Self {
        self.maximum_gb = maximum;
        self
    }
}
impl Check for DatabaseSizeCheck {
    fn default_name(&self) -> &'static str {
        "DatabaseSize"
    }
    fn run(&self, _: &Context<'_>) -> Result<CheckResult> {
        let gb = (self.probe.database_size_mb(&self.connection)? / 1000.0 * 100.0).round() / 100.0;
        let result = CheckResult::make()
            .meta(json!({"database_size":gb}))
            .short_summary(format!("{gb} GB"));
        Ok(if gb >= self.maximum_gb {
            result.failed(format!(
                "Database size is {gb} GB, threshold {} GB",
                self.maximum_gb
            ))
        } else {
            result
        })
    }
}

#[must_use]
pub struct DatabaseTableSizeCheck {
    probe: Arc<dyn DatabaseDiagnostics>,
    connection: String,
    tables: BTreeMap<String, f64>,
}
impl DatabaseTableSizeCheck {
    pub fn new(probe: Arc<dyn DatabaseDiagnostics>) -> Self {
        Self {
            probe,
            connection: "default".into(),
            tables: BTreeMap::new(),
        }
    }
    pub fn connection_name(mut self, connection: impl Into<String>) -> Self {
        self.connection = connection.into();
        self
    }
    pub fn table(mut self, table: impl Into<String>, maximum_mb: f64) -> Self {
        self.tables.insert(table.into(), maximum_mb);
        self
    }
}
impl Check for DatabaseTableSizeCheck {
    fn default_name(&self) -> &'static str {
        "DatabaseTableSize"
    }
    fn run(&self, _: &Context<'_>) -> Result<CheckResult> {
        let mut sizes = vec![];
        let mut large = vec![];
        for (name, max) in &self.tables {
            let actual = self.probe.table_size_mb(&self.connection, name)?;
            sizes.push(json!({"name":name,"actualSize":actual,"maxSize":max}));
            if actual > *max {
                large.push(format!("{name} ({actual} MB)"));
            }
        }
        let result = CheckResult::make().meta(json!(sizes));
        Ok(if large.is_empty() {
            result.short_summary("Table sizes are ok")
        } else {
            result.failed(format!("Tables too big: {}", large.join(", ")))
        })
    }
}

#[must_use]
pub struct DatabaseConnectionCountCheck {
    probe: Arc<dyn DatabaseDiagnostics>,
    connection: String,
    warning: Option<u64>,
    failure: u64,
}
impl DatabaseConnectionCountCheck {
    pub fn new(probe: Arc<dyn DatabaseDiagnostics>) -> Self {
        Self {
            probe,
            connection: "default".into(),
            warning: None,
            failure: 50,
        }
    }
    pub fn connection_name(mut self, connection: impl Into<String>) -> Self {
        self.connection = connection.into();
        self
    }
    pub fn warn_when_more_connections_than(mut self, count: u64) -> Self {
        self.warning = Some(count);
        self
    }
    pub fn fail_when_more_connections_than(mut self, count: u64) -> Self {
        self.failure = count;
        self
    }
}
impl Check for DatabaseConnectionCountCheck {
    fn default_name(&self) -> &'static str {
        "DatabaseConnectionCount"
    }
    fn run(&self, _: &Context<'_>) -> Result<CheckResult> {
        let count = self.probe.connection_count(&self.connection)?;
        let result = CheckResult::make()
            .meta(json!({"connection_count":count}))
            .short_summary(format!("{count} connections"));
        Ok(if count > self.failure {
            result.failed(format!("Too many database connections ({count})"))
        } else if self.warning.is_some_and(|warning| count > warning) {
            result.warning(format!("{count} connections"))
        } else {
            result
        })
    }
}
