use crate::archive_db::{ArchiveDb, ArchiveDbError};
use crate::event_log::EventLogError;
use crate::sessions::SessionStoreError;
use crate::{DataRoot, EventLog, SessionMeta, SessionState, SessionsStore};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

const MAGIC: &[u8] = b"ELOG1";
const HOUR_MS: u64 = 60 * 60 * 1000;

#[derive(Debug, Clone)]
pub struct ArchivalConfig {
    pub archive_sweep_hours: u64,
    pub archive_after_hours: u64,
    pub restore_keep_hours: u64,
}

impl Default for ArchivalConfig {
    fn default() -> Self {
        Self {
            archive_sweep_hours: 1,
            archive_after_hours: 12,
            restore_keep_hours: 24,
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct SweepReport {
    pub archived: Vec<String>,
    pub resumed: Vec<String>,
    pub removed_hot: Vec<String>,
    pub bytes_compressed: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum ArchivalError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Serialization error: {0}")]
    Serde(#[from] serde_json::Error),
    #[error("Session store: {0}")]
    Session(#[from] SessionStoreError),
    #[error("Event log: {0}")]
    EventLog(#[from] EventLogError),
    #[error("Archive database: {0}")]
    Db(#[from] ArchiveDbError),
    #[error("archive not found for Session {0}")]
    NotFound(String),
    #[error("corrupt archive: {0}")]
    Corrupt(String),
}

#[derive(Clone)]
pub struct ArchivalSweeper {
    data_root: DataRoot,
    sessions: SessionsStore,
    config: ArchivalConfig,
}

impl ArchivalSweeper {
    pub fn new(data_root: DataRoot, sessions: SessionsStore, config: ArchivalConfig) -> Self {
        Self {
            data_root,
            sessions,
            config,
        }
    }

    pub fn spawn_scheduler<F>(self, on_sweep: F) -> tokio::task::JoinHandle<()>
    where
        F: Fn(Result<SweepReport, ArchivalError>) + Send + Sync + 'static,
    {
        let period = std::time::Duration::from_secs(self.config.archive_sweep_hours.max(1) * 3600);
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(period);
            loop {
                ticker.tick().await;
                on_sweep(self.sweep().await);
            }
        })
    }

    pub async fn sweep(&self) -> Result<SweepReport, ArchivalError> {
        self.sweep_at(now_ms()).await
    }

    pub async fn sweep_at(&self, now: u64) -> Result<SweepReport, ArchivalError> {
        let db = self.open_db().await?;
        let mut report = SweepReport::default();
        let mut metas = self.sessions.list(None).await;
        metas.sort_by(|left, right| left.id.cmp(&right.id));
        for meta in metas {
            self.import_legacy(&db, &meta.id).await?;
            match meta.state {
                SessionState::Active => self.sweep_active(&db, meta, now, &mut report).await?,
                SessionState::Restored => self.sweep_restored(&db, meta, now, &mut report).await?,
                SessionState::Archived => self.sweep_archived(&db, &meta, &mut report).await?,
            }
        }
        Ok(report)
    }

    async fn open_db(&self) -> Result<Arc<ArchiveDb>, ArchivalError> {
        let path = self.data_root.archive_db_file();
        blocking(move || Ok(Arc::new(ArchiveDb::open(&path)?))).await
    }

    async fn sweep_active(
        &self,
        db: &Arc<ArchiveDb>,
        mut meta: SessionMeta,
        now: u64,
        report: &mut SweepReport,
    ) -> Result<(), ArchivalError> {
        let id = meta.id.clone();
        if has_files(db, &id).await? && !self.data_root.session_events_dir(&id).exists() {
            self.remove_cold(db, &id).await?;
            meta.state = SessionState::Archived;
            meta.archived_at = Some(now);
            self.sessions.save(&meta).await?;
            report.archived.push(id);
            return Ok(());
        }
        let idle_since = meta.last_used_at.unwrap_or(meta.updated_at);
        let idle_limit = self.config.archive_after_hours.saturating_mul(HOUR_MS);
        if now.saturating_sub(idle_since) < idle_limit {
            return Ok(());
        }
        if self.archive(db, &id).await? {
            meta.state = SessionState::Archived;
            meta.archived_at = Some(now);
            meta.restored_at = None;
            meta.restored_seq = None;
            self.sessions.save(&meta).await?;
            report.archived.push(id);
        }
        Ok(())
    }

    async fn sweep_restored(
        &self,
        db: &Arc<ArchiveDb>,
        mut meta: SessionMeta,
        now: u64,
        report: &mut SweepReport,
    ) -> Result<(), ArchivalError> {
        let restored_at = meta.restored_at.unwrap_or(now);
        if now.saturating_sub(restored_at) < self.config.restore_keep_hours.saturating_mul(HOUR_MS)
        {
            return Ok(());
        }
        let log = EventLog::open(self.data_root.session_events_dir(&meta.id)).await?;
        if log.last_seq().await > meta.restored_seq.unwrap_or(0) {
            let (db, id) = (db.clone(), meta.id.clone());
            blocking(move || Ok(db.forget_files(&id)?)).await?;
            meta.state = SessionState::Active;
            meta.archived_at = None;
            meta.restored_at = None;
            meta.restored_seq = None;
            meta.last_used_at = Some(now);
            meta.updated_at = now;
            self.sessions.save(&meta).await?;
            report.resumed.push(meta.id.clone());
        } else {
            self.remove_cold(db, &meta.id).await?;
            meta.state = SessionState::Archived;
            self.sessions.save(&meta).await?;
            report.removed_hot.push(meta.id.clone());
        }
        Ok(())
    }

    async fn sweep_archived(
        &self,
        db: &Arc<ArchiveDb>,
        meta: &SessionMeta,
        report: &mut SweepReport,
    ) -> Result<(), ArchivalError> {
        let (db, id) = (db.clone(), meta.id.clone());
        let dir = self.data_root.session_dir(&id);
        if blocking(move || sweep_cold(&db, &dir, &id)).await? {
            report.removed_hot.push(meta.id.clone());
        }
        Ok(())
    }

    async fn remove_cold(&self, db: &Arc<ArchiveDb>, id: &str) -> Result<(), ArchivalError> {
        let (db, id) = (db.clone(), id.to_string());
        let dir = self.data_root.session_dir(&id);
        blocking(move || {
            let names = db.file_names(&id)?;
            Ok(remove_hot(&dir, names.iter().map(String::as_str))?)
        })
        .await
    }

    /// Copies the Session's files into the database, reads each back, indexes its events and only
    /// then deletes the hot copy, so an interrupted run leaves the originals intact.
    async fn archive(&self, db: &Arc<ArchiveDb>, id: &str) -> Result<bool, ArchivalError> {
        let (db, id) = (db.clone(), id.to_string());
        let dir = self.data_root.session_dir(&id);
        blocking(move || archive_files(&db, &dir, &id)).await
    }

    /// Moves a pre-database `events.zstd` into the database once, then deletes it.
    async fn import_legacy(&self, db: &Arc<ArchiveDb>, id: &str) -> Result<(), ArchivalError> {
        let legacy = self.data_root.session_archive_file(id);
        if !legacy.exists() {
            return Ok(());
        }
        let (db, id) = (db.clone(), id.to_string());
        blocking(move || {
            for (name, bytes) in read_archived_events(&legacy)? {
                db.put_file(&id, &format!("events/{name}"), &bytes)?;
                db.record_lines(&String::from_utf8_lossy(&bytes))?;
            }
            Ok(std::fs::remove_file(&legacy)?)
        })
        .await
    }

    pub async fn restore_session(&self, id: &str) -> Result<(), ArchivalError> {
        self.restore_at(id, now_ms()).await
    }

    pub async fn restore_at(&self, id: &str, now: u64) -> Result<(), ArchivalError> {
        let db = self.open_db().await?;
        let (owned, dir) = (id.to_string(), self.data_root.session_dir(id));
        blocking(move || restore_files(&db, &dir, &owned)).await?;
        let mut meta = self
            .sessions
            .get(id)
            .await
            .ok_or_else(|| SessionStoreError::NotFound(id.to_string()))?;
        let log = EventLog::open(self.data_root.session_events_dir(id)).await?;
        meta.state = SessionState::Restored;
        meta.restored_at = Some(now);
        meta.restored_seq = Some(log.last_seq().await);
        meta.last_used_at = Some(now);
        self.sessions.save(&meta).await?;
        Ok(())
    }
}

async fn has_files(db: &Arc<ArchiveDb>, id: &str) -> Result<bool, ArchivalError> {
    let (db, id) = (db.clone(), id.to_string());
    blocking(move || Ok(db.has_files(&id)?)).await
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, ArchivalError> + Send + 'static,
) -> Result<T, ArchivalError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| ArchivalError::Io(std::io::Error::other(error)))?
}

pub fn read_archived_events(archive_path: &Path) -> Result<Vec<(String, Vec<u8>)>, ArchivalError> {
    let compressed = std::fs::read(archive_path)?;
    let payload = decompress(&compressed)?;
    unpack(&payload)
}

fn hot_files(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir.join("events"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.ends_with(".jsonl") || name == "index.json" {
            files.push((format!("events/{name}"), entry.path()));
        }
    }
    let splices = dir.join("splices.jsonl");
    if splices.is_file() {
        files.push(("splices.jsonl".to_string(), splices));
    }
    walk_files(&dir.join("spill"), "spill", &mut files);
    files.sort();
    files
}

fn walk_files(dir: &Path, prefix: &str, out: &mut Vec<(String, PathBuf)>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = format!("{prefix}/{}", entry.file_name().to_string_lossy());
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => walk_files(&entry.path(), &name, out),
            Ok(kind) if kind.is_file() => out.push((name, entry.path())),
            _ => {}
        }
    }
}

fn archive_files(db: &ArchiveDb, dir: &Path, id: &str) -> Result<bool, ArchivalError> {
    let files = hot_files(dir);
    if !files.iter().any(|(name, _)| name.starts_with("events/")) {
        return Ok(false);
    }
    copy_files(db, id, &files)?;
    remove_hot(dir, files.iter().map(|(name, _)| name.as_str()))?;
    Ok(true)
}

fn sweep_cold(db: &ArchiveDb, dir: &Path, id: &str) -> Result<bool, ArchivalError> {
    if !db.has_files(id)? {
        return Ok(false);
    }
    let files: Vec<_> = hot_files(dir)
        .into_iter()
        .filter(|(name, _)| !name.starts_with("events/"))
        .collect();
    let stray = ["events", "exec", "seen"]
        .iter()
        .any(|name| dir.join(name).exists());
    if files.is_empty() && !stray {
        return Ok(false);
    }
    copy_files(db, id, &files)?;
    remove_hot(dir, files.iter().map(|(name, _)| name.as_str()))?;
    Ok(true)
}

fn copy_files(db: &ArchiveDb, id: &str, files: &[(String, PathBuf)]) -> Result<(), ArchivalError> {
    for (name, path) in files {
        let bytes = std::fs::read(path)?;
        db.put_file(id, name, &bytes)?;
        if db.get_file(id, name)?.as_deref() != Some(&bytes[..]) {
            return Err(ArchivalError::Corrupt("archive verification failed".into()));
        }
        if name.starts_with("events/") && name.ends_with(".jsonl") {
            db.record_lines(&String::from_utf8_lossy(&bytes))?;
        }
    }
    Ok(())
}

fn restore_files(db: &ArchiveDb, dir: &Path, id: &str) -> Result<(), ArchivalError> {
    let names = db.file_names(id)?;
    if names.is_empty() {
        return Err(ArchivalError::NotFound(id.to_string()));
    }
    match std::fs::remove_dir_all(dir.join("events")) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
        _ => {}
    }
    for name in names {
        if !safe_rel(&name) {
            return Err(ArchivalError::Corrupt("unsafe archive file name".into()));
        }
        let bytes = db
            .get_file(id, &name)?
            .ok_or_else(|| ArchivalError::Corrupt(format!("{name} has no content")))?;
        let path = dir.join(&name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = PathBuf::from(format!("{}.tmp.{}", path.display(), std::process::id()));
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, path)?;
    }
    Ok(())
}

fn remove_hot<'a>(dir: &Path, names: impl Iterator<Item = &'a str>) -> std::io::Result<()> {
    for name in names.filter(|name| safe_rel(name)) {
        ignore_missing(std::fs::remove_file(dir.join(name)))?;
    }
    for name in ["events", "exec", "seen"] {
        ignore_missing(std::fs::remove_dir_all(dir.join(name)))?;
    }
    prune_empty(&dir.join("spill"));
    Ok(())
}

fn ignore_missing(result: std::io::Result<()>) -> std::io::Result<()> {
    match result {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn prune_empty(dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            prune_empty(&entry.path());
            let _ = std::fs::remove_dir(entry.path());
        }
    }
}

fn safe_rel(name: &str) -> bool {
    (name == "splices.jsonl" || name.starts_with("events/") || name.starts_with("spill/"))
        && Path::new(name)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}

fn unpack(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, ArchivalError> {
    if !bytes.starts_with(MAGIC) {
        return Err(ArchivalError::Corrupt("bad magic".into()));
    }
    let mut offset = MAGIC.len();
    let count = take_u32(bytes, &mut offset)?;
    let mut files = Vec::new();
    for _ in 0..count {
        let name_len = take_u32(bytes, &mut offset)? as usize;
        let name = take(bytes, &mut offset, name_len)?;
        let name = String::from_utf8(name.to_vec())
            .map_err(|_| ArchivalError::Corrupt("file name is not UTF-8".into()))?;
        if !safe_name(&name) {
            return Err(ArchivalError::Corrupt("unsafe archive file name".into()));
        }
        let data_len = take_u64(bytes, &mut offset)? as usize;
        let data = take(bytes, &mut offset, data_len)?.to_vec();
        files.push((name, data));
    }
    Ok(files)
}

fn safe_name(name: &str) -> bool {
    name == "index.json"
        || (name.ends_with(".jsonl")
            && !name.contains(['/', '\\'])
            && name != ".."
            && !name.is_empty())
}

fn take<'a>(bytes: &'a [u8], offset: &mut usize, len: usize) -> Result<&'a [u8], ArchivalError> {
    let end = offset
        .checked_add(len)
        .ok_or_else(|| ArchivalError::Corrupt("length overflow".into()))?;
    let slice = bytes
        .get(*offset..end)
        .ok_or_else(|| ArchivalError::Corrupt("truncated archive".into()))?;
    *offset = end;
    Ok(slice)
}

fn take_u32(bytes: &[u8], offset: &mut usize) -> Result<u32, ArchivalError> {
    let slice = take(bytes, offset, 4)?;
    let array: [u8; 4] = slice
        .try_into()
        .map_err(|_| ArchivalError::Corrupt("bad u32".into()))?;
    Ok(u32::from_le_bytes(array))
}

fn take_u64(bytes: &[u8], offset: &mut usize) -> Result<u64, ArchivalError> {
    let slice = take(bytes, offset, 8)?;
    let array: [u8; 8] = slice
        .try_into()
        .map_err(|_| ArchivalError::Corrupt("bad u64".into()))?;
    Ok(u64::from_le_bytes(array))
}

fn decompress(compressed: &[u8]) -> Result<Vec<u8>, ArchivalError> {
    Ok(zstd::stream::decode_all(compressed)?)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
