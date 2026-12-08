//! The shared MCP host: one registry per Project root (canonical) plus one for `global`
//! servers, and the loopback link a Session's tool process calls it with.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use rmcp::model::Tool;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::mcpclient::{McpRegistry, Scope, WithinError};
pub use crate::mcpclient::{CALL_TIMEOUT, CONNECT_TIMEOUT};

/// A shared server unused for this long is stopped by the daemon's reaper.
pub const IDLE: Duration = Duration::from_secs(600);
/// Distinct Project roots one host serves; a ninth evicts the least recently used idle one.
pub const MAX_ROOTS: usize = 8;

struct Pooled {
    registry: Arc<McpRegistry>,
    /// `mcp.json`'s mtime when this registry was loaded; a change swaps it.
    mtime: Option<SystemTime>,
    env: BTreeMap<String, String>,
    /// When a request last used this root, for LRU eviction.
    used: Instant,
}

/// The daemon's shared MCP servers. Root-scope servers live per canonical root, global-scope
/// servers in one registry for the config root, and a Session-scope server is never served here.
pub struct McpHost {
    mcp_file: Option<PathBuf>,
    config_root: PathBuf,
    records: PathBuf,
    pool: tokio::sync::Mutex<HashMap<PathBuf, Pooled>>,
}

impl McpHost {
    pub fn new(mcp_file: Option<PathBuf>, config_root: PathBuf, data_root: PathBuf) -> Self {
        Self {
            mcp_file,
            config_root,
            records: data_root.join("mcp-host"),
            pool: tokio::sync::Mutex::new(HashMap::new()),
        }
    }

    pub fn adopt_orphans(data_root: &Path) {
        crate::bash::reap_zombies();
        let dir = data_root.join("mcp-host");
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if let Ok(text) = std::fs::read_to_string(&path) {
                if let Ok(record) = serde_json::from_str::<Record>(&text) {
                    if crate::background::identity_matches(
                        record.pid,
                        &record.start_time,
                        &record.boot_id,
                    ) {
                        crate::bash::kill_group(record.pid);
                        crate::bash::reap_group(record.pid);
                    }
                }
            }
            let _ = std::fs::remove_file(&path);
        }
    }

    pub async fn list(
        &self,
        root: &Path,
        gate: &[String],
        server: &str,
        connect_budget: Duration,
        env: &BTreeMap<String, String>,
    ) -> Result<Vec<Tool>, HostError> {
        let registry = self.registry_for(root, gate, server, env).await?;
        registry
            .list_one(server, connect_budget)
            .await
            .map_err(HostError::from)
    }

    pub async fn call(
        &self,
        root: &Path,
        gate: &[String],
        name: &str,
        args: &Value,
        budgets: Option<(Duration, Duration)>,
        env: &BTreeMap<String, String>,
    ) -> Result<String, HostError> {
        let server = name.split_once('.').map_or(name, |(server, _)| server);
        let registry = self.registry_for(root, gate, server, env).await?;
        let (connect_budget, call_budget) = budgets.unwrap_or((CONNECT_TIMEOUT, CALL_TIMEOUT));
        registry
            .call_within(name, args, connect_budget, call_budget)
            .await
            .map_err(HostError::from)
    }

    /// Stops each shared server idle past `IDLE`; retires a root whose servers are all stopped.
    pub async fn stop_idle(&self, now: Instant) -> usize {
        let registries: Vec<(PathBuf, Arc<McpRegistry>)> = {
            let pool = self.pool.lock().await;
            pool.iter()
                .map(|(key, entry)| (key.clone(), Arc::clone(&entry.registry)))
                .collect()
        };
        let mut stopped = 0;
        for (key, registry) in registries {
            stopped += registry.stop_idle(now, IDLE).await;
            if registry.connected_count().await > 0 {
                continue;
            }
            let mut pool = self.pool.lock().await;
            let idle = pool
                .get(&key)
                .is_some_and(|entry| Arc::ptr_eq(&entry.registry, &registry));
            if idle {
                pool.remove(&key);
            }
        }
        stopped
    }

    pub async fn forget(&self, server: &str) {
        let registries: Vec<Arc<McpRegistry>> = {
            let pool = self.pool.lock().await;
            pool.values()
                .map(|entry| Arc::clone(&entry.registry))
                .collect()
        };
        for registry in registries {
            registry.stop(server).await;
        }
        let dir = self
            .mcp_file
            .as_deref()
            .and_then(Path::parent)
            .unwrap_or(&self.config_root);
        let _ = std::fs::remove_file(dir.join("mcp-cache").join(format!("{server}.json")));
    }

    /// The registry that must serve `server` for `root`, after the scope and gate checks.
    async fn registry_for(
        &self,
        root: &Path,
        gate: &[String],
        server: &str,
        env: &BTreeMap<String, String>,
    ) -> Result<Arc<McpRegistry>, HostError> {
        let config = self.registry(&self.config_root, &BTreeMap::new()).await?;
        let Some(scope) = config.scope_of(server) else {
            return Err(unknown_tool(server));
        };
        if scope == Scope::Session {
            return Err(unknown_tool(server));
        }
        let (dir, env) = match scope {
            Scope::Global => (self.config_root.clone(), &BTreeMap::new()),
            _ => (root.to_path_buf(), env),
        };
        let registry = self.registry(&dir, env).await?;
        if registry.gated(server) == Some(true) && !gate.iter().any(|name| name == server) {
            return Err(unknown_tool(server));
        }
        Ok(registry)
    }

    async fn registry(
        &self,
        dir: &Path,
        env: &BTreeMap<String, String>,
    ) -> Result<Arc<McpRegistry>, HostError> {
        let key = std::fs::canonicalize(dir).map_err(|error| bad_root(dir, &error))?;
        let mtime = self.mcp_mtime();
        {
            let mut pool = self.pool.lock().await;
            if let Some(entry) = pool.get_mut(&key) {
                entry.used = Instant::now();
                if entry.mtime == mtime && entry.env == *env {
                    return Ok(Arc::clone(&entry.registry));
                }
                entry.mtime = mtime;
                entry.env = env.clone();
                entry.registry = Arc::new(self.load(&key, env));
                return Ok(Arc::clone(&entry.registry));
            }
        }
        self.evict_idle_root().await?;
        let registry = Arc::new(self.load(&key, env));
        let mut pool = self.pool.lock().await;
        let entry = pool.entry(key).or_insert_with(|| Pooled {
            registry: Arc::clone(&registry),
            mtime,
            env: env.clone(),
            used: Instant::now(),
        });
        Ok(Arc::clone(&entry.registry))
    }

    /// Makes room for one more root: the least recently used root whose servers are all idle.
    async fn evict_idle_root(&self) -> Result<(), HostError> {
        let mut order: Vec<PathBuf> = {
            let pool = self.pool.lock().await;
            if pool.len() < MAX_ROOTS {
                return Ok(());
            }
            let mut order: Vec<(PathBuf, Instant)> = pool
                .iter()
                .map(|(key, entry)| (key.clone(), entry.used))
                .collect();
            order.sort_by_key(|entry| entry.1);
            order.into_iter().map(|(key, _)| key).collect()
        };
        order.reverse();
        while let Some(key) = order.pop() {
            let registry = {
                let pool = self.pool.lock().await;
                pool.get(&key).map(|entry| Arc::clone(&entry.registry))
            };
            let Some(registry) = registry else {
                continue;
            };
            registry.stop_idle(Instant::now(), Duration::ZERO).await;
            if registry.connected_count().await > 0 {
                continue;
            }
            let mut pool = self.pool.lock().await;
            let unchanged = pool
                .get(&key)
                .is_some_and(|entry| Arc::ptr_eq(&entry.registry, &registry));
            if unchanged {
                pool.remove(&key);
                return Ok(());
            }
        }
        Err(HostError {
            status: 503,
            kind: HostKind::Failed,
            message: "mcp host full".to_string(),
        })
    }

    fn load(&self, root: &Path, env: &BTreeMap<String, String>) -> McpRegistry {
        McpRegistry::load_with(root, self.mcp_file.as_deref(), None)
            .with_records(self.records.clone())
            .with_project_env(env.clone())
    }

    fn mcp_mtime(&self) -> Option<SystemTime> {
        let file = self.mcp_file.as_deref()?;
        std::fs::metadata(file).ok()?.modified().ok()
    }
}

/// What a tool process calls the daemon's host with: one request per list or call.
#[derive(Clone)]
pub struct HostLink {
    client: reqwest::Client,
    base: String,
}

impl HostLink {
    pub fn new(base: impl Into<String>) -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(3))
            .build()
            .unwrap_or_default();
        Self {
            client,
            base: base.into(),
        }
    }

    pub async fn list(
        &self,
        server: &str,
        connect_budget: Duration,
    ) -> Result<Vec<Tool>, HostError> {
        let body = ListRequest {
            server: server.to_string(),
            connect_ms: Some(budget_ms(connect_budget)),
        };
        let total = connect_budget + Duration::from_secs(10);
        let response = self.post("/list", &body, total).await?;
        let answer: ListResponse = self.answer(response).await?;
        Ok(answer.tools)
    }

    pub async fn call(
        &self,
        name: &str,
        args: &Value,
        budgets: Option<(Duration, Duration)>,
    ) -> Result<String, HostError> {
        let (connect_budget, call_budget) = budgets.unwrap_or((CONNECT_TIMEOUT, CALL_TIMEOUT));
        let body = CallRequest {
            name: name.to_string(),
            args: args.clone(),
            connect_ms: Some(budget_ms(connect_budget)),
            call_ms: Some(budget_ms(call_budget)),
        };
        let total = connect_budget + call_budget + Duration::from_secs(10);
        let response = self.post("/call", &body, total).await?;
        let answer: CallResponse = self.answer(response).await?;
        Ok(answer.ok)
    }

    async fn post(
        &self,
        path: &str,
        body: &impl Serialize,
        total: Duration,
    ) -> Result<reqwest::Response, HostError> {
        let url = format!("{}{}", self.base.trim_end_matches('/'), path);
        self.client
            .post(url)
            .timeout(total)
            .json(body)
            .send()
            .await
            .map_err(|error| HostError {
                status: 502,
                kind: HostKind::Failed,
                message: format!("mcp host unreachable: {error}"),
            })
    }

    async fn answer<T: DeserializeOwned>(
        &self,
        response: reqwest::Response,
    ) -> Result<T, HostError> {
        if response.status().is_success() {
            return response.json().await.map_err(|error| HostError {
                status: 502,
                kind: HostKind::Failed,
                message: format!("mcp host answered unreadable json: {error}"),
            });
        }
        let status = response.status().as_u16();
        match response.json::<ErrorBody>().await {
            Ok(body) => Err(HostError {
                status,
                kind: body.kind,
                message: body.error,
            }),
            Err(error) => Err(HostError {
                status,
                kind: HostKind::Failed,
                message: format!("mcp host answered {status} without a reason: {error}"),
            }),
        }
    }
}

fn budget_ms(budget: Duration) -> u64 {
    u64::try_from(budget.as_millis()).unwrap_or(u64::MAX)
}

/// A list or call failure, with the status and kind the route answers with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostError {
    pub status: u16,
    pub kind: HostKind,
    pub message: String,
}

impl HostError {
    pub fn body(&self) -> ErrorBody {
        ErrorBody {
            error: self.message.clone(),
            kind: self.kind,
        }
    }
}

impl From<WithinError> for HostError {
    fn from(error: WithinError) -> Self {
        match error {
            WithinError::Warming => Self {
                status: 503,
                kind: HostKind::Warming,
                message: "mcp host warming: the server is still starting; run this call again"
                    .to_string(),
            },
            WithinError::Timeout => Self {
                status: 504,
                kind: HostKind::Timeout,
                message: "mcp host timeout: the server did not answer in time".to_string(),
            },
            WithinError::Failed(error) => Self {
                status: 502,
                kind: HostKind::Failed,
                message: error.to_string(),
            },
        }
    }
}

impl From<HostError> for WithinError {
    fn from(error: HostError) -> Self {
        match error.kind {
            HostKind::Warming => WithinError::Warming,
            HostKind::Timeout => WithinError::Timeout,
            HostKind::Failed => WithinError::Failed(crate::ToolError::msg(error.message)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HostKind {
    Failed,
    Warming,
    Timeout,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListRequest {
    pub server: String,
    pub connect_ms: Option<u64>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CallRequest {
    pub name: String,
    pub args: Value,
    pub connect_ms: Option<u64>,
    pub call_ms: Option<u64>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListResponse {
    pub tools: Vec<Tool>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CallResponse {
    pub ok: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorBody {
    pub error: String,
    pub kind: HostKind,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    pid: u32,
    start_time: String,
    boot_id: String,
}

pub(crate) fn write_record(dir: &Path, pid: u32) -> PathBuf {
    let path = dir.join(format!("{pid}.json"));
    let record = Record {
        pid,
        start_time: crate::background::proc_start_time(pid).unwrap_or_default(),
        boot_id: crate::background::boot_id(),
    };
    if let Ok(text) = serde_json::to_string(&record) {
        if let Err(error) = std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&path, text))
        {
            eprintln!("mcp host: cannot record the process group {pid}: {error}");
        }
    }
    path
}

fn unknown_tool(server: &str) -> HostError {
    HostError {
        status: 404,
        kind: HostKind::Failed,
        message: format!("unknown tool {server:?}"),
    }
}

fn bad_root(root: &Path, error: &std::io::Error) -> HostError {
    HostError {
        status: 400,
        kind: HostKind::Failed,
        message: format!("bad project root {}: {error}", root.display()),
    }
}
