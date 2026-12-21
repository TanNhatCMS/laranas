use crate::{Result, Snapshot, integration::Cache};
mod model;
use laravel::storage::Disk;
pub use model::{HealthHistory, HistoryModel, ModelStore};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

pub trait ResultStore: Send {
    fn save(&mut self, snapshot: &Snapshot) -> Result<()>;
    fn latest(&self) -> Result<Option<Snapshot>>;
}

#[derive(Default)]
pub struct InMemoryStore(Option<Snapshot>);
impl ResultStore for InMemoryStore {
    fn save(&mut self, snapshot: &Snapshot) -> Result<()> {
        self.0 = Some(snapshot.clone());
        Ok(())
    }
    fn latest(&self) -> Result<Option<Snapshot>> {
        Ok(self.0.clone())
    }
}

pub struct CacheStore {
    pub cache: Arc<Cache>,
    pub key: String,
    pub ttl: Duration,
}
impl ResultStore for CacheStore {
    fn save(&mut self, snapshot: &Snapshot) -> Result<()> {
        self.cache
            .put(&self.key, serde_json::to_value(snapshot)?, self.ttl)
    }
    fn latest(&self) -> Result<Option<Snapshot>> {
        self.cache
            .get(&self.key)?
            .map(serde_json::from_value)
            .transpose()
            .map_err(Into::into)
    }
}

pub struct DiskStore {
    pub disk: Disk,
    pub path: String,
    pub runtime: tokio::runtime::Handle,
}
impl ResultStore for DiskStore {
    fn save(&mut self, snapshot: &Snapshot) -> Result<()> {
        self.runtime
            .block_on(self.disk.put(&self.path, serde_json::to_vec(snapshot)?))?;
        Ok(())
    }
    fn latest(&self) -> Result<Option<Snapshot>> {
        self.runtime.block_on(async {
            if !self.disk.exists(&self.path).await? {
                return Ok(None);
            }
            Ok(Some(serde_json::from_slice(
                &self.disk.get(&self.path).await?,
            )?))
        })
    }
}

pub struct JsonFileStore(pub PathBuf);
impl ResultStore for JsonFileStore {
    fn save(&mut self, snapshot: &Snapshot) -> Result<()> {
        let parent = self
            .0
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::create_dir_all(parent)?;
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        file.write_all(&serde_json::to_vec(snapshot)?)?;
        file.as_file().sync_all()?;
        file.persist(&self.0).map_err(|error| error.error)?;
        Ok(())
    }
    fn latest(&self) -> Result<Option<Snapshot>> {
        match fs::read(&self.0) {
            Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }
}
