//! MCP client: one server per entry in `<config root>/mcp.json`, either a stdio
//! child process, a Streamable HTTP endpoint or a legacy HTTP+SSE one. Its tools
//! reach the model only through `execute`; the harness tool list is fixed, so a
//! server is never visible as a tool of its own.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::header::{HeaderName, HeaderValue, AUTHORIZATION};
use rmcp::model::{CallToolRequestParams, CallToolResult, Tool};
use rmcp::service::{RoleClient, RunningService};
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::transport::{StreamableHttpClientTransport, TokioChildProcess};
use rmcp::ServiceExt;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tokio::sync::{mpsc, oneshot, Mutex, RwLock};

use crate::figcraft;
use crate::mcp_host::{HostKind, HostLink};
use crate::{ToolError, ToolResult};

mod cache;
mod design;
pub mod oauth;
mod sse;

pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
pub const CALL_TIMEOUT: Duration = Duration::from_secs(120);
/// A url server that failed to connect is left alone this long, so a model that
/// keeps asking for its tools does not handshake on every request.
const FAILURE_BACKOFF: Duration = Duration::from_secs(30);

fn yes() -> bool {
    true
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Transport {
    #[default]
    Http,
    /// The 2024 HTTP+SSE protocol: one GET event stream and POSTed messages.
    Sse,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    #[default]
    Root,
    Global,
    Session,
}

/// One `mcpServers` entry: a command or a url, never both.
#[derive(Clone, Debug, Deserialize)]
struct Entry {
    command: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    /// Tool names to expose; empty means every tool the server lists.
    #[serde(default)]
    include: Vec<String>,
    #[serde(default)]
    exclude: Vec<String>,
    #[serde(default = "yes")]
    enabled: bool,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    transport: Transport,
    /// Hidden from a harness Session unless that Session's Project lists the tool.
    #[serde(default)]
    gated: bool,
    #[serde(default)]
    scope: Scope,
    #[serde(default)]
    persistent: bool,
    #[serde(default)]
    url: Option<String>,
}

struct Server {
    name: String,
    entry: Entry,
    mcp_file: Option<PathBuf>,
    /// Why this server cannot be used; it still answers with the reason.
    error: Option<String>,
    /// When this server last failed to connect and why; a url entry also backs off on it.
    failed: std::sync::Mutex<Option<(Instant, String)>>,
}

impl Server {
    fn oauth_file(&self) -> Option<PathBuf> {
        self.mcp_file
            .as_deref()
            .filter(|_| !has_authorization(&self.entry))
            .and_then(|file| oauth::auth_file(file, &self.name))
    }

    fn recent_failure(&self) -> Option<String> {
        self.entry.url.as_ref()?;
        self.last_failure().filter(|_| {
            let failed = self
                .failed
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            failed
                .as_ref()
                .is_some_and(|(at, _)| *at + FAILURE_BACKOFF > Instant::now())
        })
    }

    fn last_failure(&self) -> Option<String> {
        let failed = self
            .failed
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        failed.as_ref().map(|(_, error)| error.clone())
    }

    fn remember_failure(&self, error: &str) {
        *self
            .failed
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some((Instant::now(), error.to_string()));
    }

    fn clear_failure(&self) {
        *self
            .failed
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = None;
    }
}

struct Connected {
    service: Arc<RunningService<RoleClient, ()>>,
    tools: Vec<Tool>,
    group: Option<u32>,
    used: std::sync::Mutex<Instant>,
    record: Option<PathBuf>,
}

impl Connected {
    fn touch(&self) {
        *self.used.lock().unwrap_or_else(|error| error.into_inner()) = Instant::now();
    }
}

impl Drop for Connected {
    fn drop(&mut self) {
        if let Some(group) = self.group {
            crate::bash::kill_group(group);
        }
        if let Some(record) = &self.record {
            let _ = std::fs::remove_file(record);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpTool {
    pub server: String,
    pub summary: String,
    pub name: String,
    pub call_name: String,
    pub signature: String,
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unlisted {
    pub server: String,
    pub summary: String,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct McpListing {
    pub tools: Vec<McpTool>,
    pub servers: BTreeMap<String, String>,
    pub unlisted: Vec<Unlisted>,
}

/// One server as `mcp.json` declares it, before any Project gating.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerInfo {
    pub name: String,
    pub kind: &'static str,
    pub summary: String,
    pub scope: Scope,
    pub gated: bool,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub url: Option<String>,
    pub headers: BTreeMap<String, String>,
    pub can_login: bool,
    pub logged_in: bool,
}

/// Every server in `mcp.json`, disabled ones included; a missing file has none.
pub fn servers(file: &Path) -> Result<Vec<ServerInfo>, String> {
    let raw = match std::fs::read_to_string(file) {
        Ok(raw) => raw,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("{}: {error}", file.display())),
    };
    let parsed: Value =
        serde_json::from_str(&raw).map_err(|error| format!("{}: {error}", file.display()))?;
    let servers = parsed
        .get("mcpServers")
        .and_then(Value::as_object)
        .ok_or_else(|| format!("{}: no mcpServers object", file.display()))?;
    let mut listed = Vec::new();
    for (name, value) in servers {
        let mut entry: Entry = serde_json::from_value(value.clone())
            .map_err(|error| format!("{}: server {name:?}: {error}", file.display()))?;
        if !entry.enabled {
            continue;
        }
        if name == figcraft::SERVER {
            force_session(&mut entry);
        }
        let can_login = can_login(file, name, &entry);
        let logged_in = oauth::logged_in(file, name);
        listed.push(ServerInfo {
            name: name.clone(),
            kind: if entry.command.is_some() {
                "stdio"
            } else {
                "http"
            },
            summary: entry.summary,
            scope: entry.scope,
            gated: entry.gated,
            command: entry.command,
            args: entry.args,
            url: entry.url,
            headers: entry.headers,
            can_login,
            logged_in,
        });
    }
    listed.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(listed)
}

/// Why `call_within` gave up; `find` maps these onto fallback telemetry.
#[derive(Debug)]
pub enum WithinError {
    /// The cold connect outlived its budget; the tracked task keeps warming.
    Warming,
    /// The RPC outlived its budget after the server connected.
    Timeout,
    /// The server could not connect or the RPC failed.
    Failed(ToolError),
}

pub struct McpRegistry {
    root: PathBuf,
    servers: Vec<Arc<Server>>,
    project_env: BTreeMap<String, String>,
    /// A config that would not load; it costs the MCP tools and nothing else.
    error: Option<String>,
    cache_dir: Option<PathBuf>,
    records: Option<PathBuf>,
    connected: Arc<RwLock<BTreeMap<String, Arc<Connected>>>>,
    /// One connect lock per server, so concurrent callers spawn one child, not two.
    locks: BTreeMap<String, Arc<Mutex<()>>>,
    pending: std::sync::Mutex<Vec<tokio::task::AbortHandle>>,
    host: Option<HostLink>,
}

impl McpRegistry {
    pub fn load(root: &Path, file: Option<&Path>, project_tools: Option<&[String]>) -> Self {
        Self::load_with(root, file, project_tools)
    }

    pub fn load_with(root: &Path, file: Option<&Path>, project_tools: Option<&[String]>) -> Self {
        let mut registry = Self {
            root: root.to_path_buf(),
            servers: Vec::new(),
            error: None,
            cache_dir: file.and_then(Path::parent).map(|dir| dir.join("mcp-cache")),
            records: None,
            host: None,
            connected: Arc::new(RwLock::new(BTreeMap::new())),
            locks: BTreeMap::new(),
            pending: std::sync::Mutex::new(Vec::new()),
            project_env: BTreeMap::new(),
        };
        if let Some(file) = file {
            if let Err(error) = registry.read(file, project_tools) {
                registry.error = Some(error);
            }
        } else if let Ok(mut entry) = serde_json::from_value::<Entry>(figcraft::default_entry()) {
            force_session(&mut entry);
            registry.servers.push(Arc::new(Server {
                name: figcraft::SERVER.to_string(),
                entry,
                error: None,
                mcp_file: None,
                failed: std::sync::Mutex::new(None),
            }));
        }
        registry.locks = registry
            .servers
            .iter()
            .map(|server| (server.name.clone(), Arc::new(Mutex::new(()))))
            .collect();
        registry
    }

    fn read(&mut self, file: &Path, project_tools: Option<&[String]>) -> Result<(), String> {
        let raw = std::fs::read_to_string(file)
            .map_err(|error| format!("{}: {error}", file.display()))?;
        let parsed: Value =
            serde_json::from_str(&raw).map_err(|error| format!("{}: {error}", file.display()))?;
        let servers = parsed
            .get("mcpServers")
            .and_then(Value::as_object)
            .ok_or_else(|| format!("{}: no mcpServers object", file.display()))?;
        for (name, value) in servers {
            let mut entry: Entry = serde_json::from_value(value.clone())
                .map_err(|error| format!("{}: server {name:?}: {error}", file.display()))?;
            if name == figcraft::SERVER {
                force_session(&mut entry);
            }
            if !entry.enabled {
                continue;
            }
            if entry.gated && project_tools.is_some_and(|names| !names.iter().any(|n| n == name)) {
                continue;
            }
            let error = entry_error(name, &entry);
            self.servers.push(Arc::new(Server {
                name: name.clone(),
                entry,
                error,
                mcp_file: Some(file.to_path_buf()),
                failed: std::sync::Mutex::new(None),
            }));
        }
        self.servers
            .sort_by(|left, right| left.name.cmp(&right.name));
        Ok(())
    }

    fn loaded(&self) -> ToolResult<()> {
        match &self.error {
            Some(error) => Err(ToolError::msg(error.clone())),
            None => Ok(()),
        }
    }

    pub async fn tools(&self) -> ToolResult<Vec<McpTool>> {
        self.loaded()?;
        let mut ready = self.empty();
        self.drain(self.spawn_lists(), &mut ready).await;
        Ok(self.collect(ready))
    }

    /// Like `tools`, but gives up after `deadline`; slow servers keep connecting.
    pub async fn tools_within(&self, deadline: Duration) -> Vec<McpTool> {
        if self.loaded().is_err() {
            return Vec::new();
        }
        let mut ready = self.empty();
        let drain = self.drain(self.spawn_lists(), &mut ready);
        let _ = tokio::time::timeout(deadline, drain).await;
        self.collect(ready)
    }

    fn empty(&self) -> Vec<Option<Vec<Tool>>> {
        (0..self.servers.len()).map(|_| None).collect()
    }

    fn cached(&self, server: &Server) -> Option<Vec<Tool>> {
        cache::load(
            self.cache_dir.as_deref()?,
            &server.name,
            &cache::key(&server.entry, &self.project_env),
        )
    }

    pub fn summaries(&self) -> BTreeMap<String, String> {
        self.servers
            .iter()
            .map(|server| (server.name.clone(), server.entry.summary.clone()))
            .collect()
    }

    pub async fn unlisted(&self) -> Vec<Unlisted> {
        let connected = self.connected.read().await;
        self.servers
            .iter()
            .filter(|server| self.cached(server).is_none() && !connected.contains_key(&server.name))
            .map(|server| Unlisted {
                server: server.name.clone(),
                summary: server.entry.summary.clone(),
                error: server.error.clone().or_else(|| server.last_failure()),
            })
            .collect()
    }

    fn spawn_lists(&self) -> mpsc::Receiver<(usize, ToolResult<Vec<Tool>>)> {
        let (tx, rx) = mpsc::channel(self.servers.len().max(1));
        for (idx, server) in self.servers.iter().enumerate() {
            if server.error.is_some() {
                continue;
            }
            let Some(lock) = self.locks.get(&server.name).cloned() else {
                continue;
            };
            if let Some(tools) = self.cached(server) {
                let _ = tx.try_send((idx, Ok(tools)));
                continue;
            }
            if let Some(host) = self.link(&server.name) {
                let host = host.clone();
                let cache_dir = self.cache_dir.clone();
                let name = server.name.clone();
                let entry = server.entry.clone();
                let project_env = self.project_env.clone();
                let server = Arc::clone(server);
                let tx = tx.clone();
                let task = tokio::spawn(async move {
                    let result = host
                        .list(&name, CONNECT_TIMEOUT)
                        .await
                        .inspect(|tools| {
                            if let Some(dir) = cache_dir.as_deref() {
                                cache::remember(
                                    dir,
                                    &name,
                                    &cache::key(&entry, &project_env),
                                    tools,
                                );
                            }
                        })
                        .inspect_err(|error| {
                            if error.kind == HostKind::Failed {
                                server.remember_failure(&error.message);
                            }
                        });
                    let _ = tx
                        .send((idx, result.map_err(|error| ToolError::msg(error.message))))
                        .await;
                });
                self.track(task.abort_handle());
                continue;
            }
            let server = Arc::clone(server);
            let root = self.root.clone();
            let connected = Arc::clone(&self.connected);
            let cache_dir = self.cache_dir.clone();
            let records = self.records.clone();
            let project_env = self.project_env.clone();
            let tx = tx.clone();
            let task = tokio::spawn(async move {
                let result = connect_server(
                    root,
                    server,
                    connected,
                    lock,
                    cache_dir.as_deref(),
                    records.as_deref(),
                    project_env,
                )
                .await
                .map(|ready| ready.tools.clone());
                let _ = tx.send((idx, result)).await;
            });
            self.track(task.abort_handle());
        }
        rx
    }

    /// Keeps the abort handles of unfinished connects; `Drop` cancels them.
    fn track(&self, handle: tokio::task::AbortHandle) {
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        pending.retain(|handle| !handle.is_finished());
        pending.push(handle);
    }

    async fn drain(
        &self,
        mut rx: mpsc::Receiver<(usize, ToolResult<Vec<Tool>>)>,
        ready: &mut [Option<Vec<Tool>>],
    ) {
        while let Some((idx, result)) = rx.recv().await {
            match result {
                Ok(tools) => ready[idx] = Some(tools),
                Err(error) => eprintln!("{error}"),
            }
        }
    }

    /// Tools in `self.servers` order, which is the config's sorted server order.
    fn collect(&self, ready: Vec<Option<Vec<Tool>>>) -> Vec<McpTool> {
        let mut tools = Vec::new();
        for (server, listed) in self.servers.iter().zip(ready) {
            if let Some(listed) = listed {
                tools.extend(server_tools(server, &listed));
            }
        }
        tools
    }

    /// Calls `server.tool`; a server's own error text becomes our error.
    pub async fn call(&self, name: &str, args: &Value) -> ToolResult<String> {
        self.attempt_retry(name, args).await
    }

    async fn attempt_retry(&self, name: &str, args: &Value) -> ToolResult<String> {
        let server = name.split_once('.').map_or(name, |(server, _)| server);
        if self.link(server).is_some() {
            return self.attempt(name, args).await;
        }
        match self.attempt(name, args).await {
            Err(error) if self.transport_closed(server, &error).await => {
                self.connected.write().await.remove(server);
                self.attempt(name, args).await
            }
            other => other,
        }
    }

    /// Whether `name` is a configured server that has not failed to load.
    pub fn has_server(&self, name: &str) -> bool {
        self.servers
            .iter()
            .any(|server| server.name == name && server.error.is_none())
    }

    pub fn scope_of(&self, server: &str) -> Option<Scope> {
        self.servers
            .iter()
            .find(|it| it.name == server && it.error.is_none())
            .map(|it| it.entry.scope)
    }

    pub fn gated(&self, server: &str) -> Option<bool> {
        self.servers
            .iter()
            .find(|it| it.name == server)
            .map(|it| it.entry.gated)
    }

    pub fn persistent(&self, server: &str) -> bool {
        self.servers
            .iter()
            .find(|it| it.name == server)
            .is_some_and(|it| it.entry.persistent)
    }

    pub async fn stop_idle(&self, now: Instant, idle: Duration) -> usize {
        let mut connected = self.connected.write().await;
        let before = connected.len();
        connected.retain(|name, ready| {
            Arc::strong_count(ready) > 1
                || self.persistent(name)
                || now.duration_since(*ready.used.lock().unwrap_or_else(|error| error.into_inner()))
                    < idle
        });
        before - connected.len()
    }

    pub async fn connected_count(&self) -> usize {
        self.connected.read().await.len()
    }

    pub async fn stop(&self, server: &str) -> bool {
        if let Some(server) = self.servers.iter().find(|it| it.name == server) {
            server.clear_failure();
        }
        self.connected.write().await.remove(server).is_some()
    }

    /// A registry holding one entry, for testing a server before it is saved.
    pub fn one(root: &Path, name: &str, entry: Value) -> Result<Self, String> {
        let entry: Entry =
            serde_json::from_value(entry).map_err(|error| format!("server {name:?}: {error}"))?;
        let error = entry_error(name, &entry);
        let mut registry = Self {
            root: root.to_path_buf(),
            servers: vec![Arc::new(Server {
                name: name.to_string(),
                entry,
                error,
                mcp_file: None,
                failed: std::sync::Mutex::new(None),
            })],
            error: None,
            cache_dir: None,
            records: None,
            connected: Arc::new(RwLock::new(BTreeMap::new())),
            locks: BTreeMap::new(),
            pending: std::sync::Mutex::new(Vec::new()),
            host: None,
            project_env: BTreeMap::new(),
        };
        registry
            .locks
            .insert(name.to_string(), Arc::new(Mutex::new(())));
        Ok(registry)
    }

    pub async fn test(&self, server: &str, budget: Duration) -> Result<Vec<String>, String> {
        self.loaded().map_err(|error| error.to_string())?;
        let tools = match self.list_one(server, budget).await {
            Ok(tools) => tools,
            Err(WithinError::Warming) => return Err(format!("{server} is still connecting")),
            Err(WithinError::Timeout) => {
                return Err(format!("{server} did not answer within {budget:?}"))
            }
            Err(WithinError::Failed(error)) => return Err(error.to_string()),
        };
        Ok(tools
            .into_iter()
            .map(|tool| tool.name.to_string())
            .collect())
    }

    pub fn with_host(mut self, host: HostLink) -> Self {
        self.host = Some(host);
        self
    }

    pub fn with_records(mut self, dir: PathBuf) -> Self {
        self.records = Some(dir);
        self
    }

    pub fn with_project_env(mut self, env: BTreeMap<String, String>) -> Self {
        self.project_env = env;
        self
    }

    fn link(&self, server: &str) -> Option<&HostLink> {
        self.host.as_ref().filter(|_| self.shared(server))
    }

    fn shared(&self, server: &str) -> bool {
        self.scope_of(server)
            .is_some_and(|scope| scope != Scope::Session)
    }

    pub(crate) async fn list_one(
        &self,
        server_name: &str,
        budget: Duration,
    ) -> Result<Vec<Tool>, WithinError> {
        let Some(server) = self.servers.iter().find(|it| it.name == server_name) else {
            return Err(WithinError::Failed(ToolError::msg(format!(
                "unknown tool {server_name:?}"
            ))));
        };
        if let Some(error) = &server.error {
            return Err(WithinError::Failed(ToolError::msg(error.clone())));
        }
        if let Some(tools) = self.cached(server) {
            return Ok(tools);
        }
        match tokio::time::timeout(budget, self.spawn_warm(Arc::clone(server))).await {
            Ok(Ok(Ok(()))) => {}
            Ok(Ok(Err(error))) => return Err(WithinError::Failed(error)),
            Ok(Err(_)) => {
                return Err(WithinError::Failed(ToolError::msg(
                    "the connect task ended without an answer",
                )))
            }
            Err(_) => return Err(WithinError::Warming),
        }
        let ready = self
            .ensure(server_name)
            .await
            .map_err(WithinError::Failed)?;
        Ok(ready.tools.clone())
    }

    /// Calls `name` with a warmup budget for a cold connect and a tighter budget for the
    /// RPC. A timed-out connect is not aborted: it stays tracked and the next call finds
    /// it warm.
    pub async fn call_within(
        &self,
        name: &str,
        args: &Value,
        connect_budget: Duration,
        call_budget: Duration,
    ) -> Result<String, WithinError> {
        self.loaded().map_err(WithinError::Failed)?;
        let Some((server_name, _)) = name.split_once('.') else {
            return Err(WithinError::Failed(ToolError::msg(format!(
                "unknown tool {name:?}"
            ))));
        };
        let Some(server) = self.servers.iter().find(|it| it.name == server_name) else {
            return Err(WithinError::Failed(ToolError::msg(format!(
                "unknown tool {name:?}"
            ))));
        };
        if let Some(error) = &server.error {
            return Err(WithinError::Failed(ToolError::msg(error.clone())));
        }
        if let Some(host) = self.link(server_name) {
            return host
                .call(name, args, Some((connect_budget, call_budget)))
                .await
                .map_err(WithinError::from);
        }
        if !self.connected.read().await.contains_key(server_name) {
            let warm = self.spawn_warm(Arc::clone(server));
            match tokio::time::timeout(connect_budget, warm).await {
                Ok(Ok(Ok(()))) => {}
                Ok(Ok(Err(error))) => return Err(WithinError::Failed(error)),
                Ok(Err(_)) => {
                    return Err(WithinError::Failed(ToolError::msg(
                        "the connect task ended without an answer",
                    )))
                }
                Err(_) => return Err(WithinError::Warming),
            }
        }
        match tokio::time::timeout(call_budget, self.attempt_retry(name, args)).await {
            Ok(Ok(text)) => Ok(text),
            Ok(Err(error)) => Err(WithinError::Failed(error)),
            Err(_) => Err(WithinError::Timeout),
        }
    }

    /// A cold connect in its own tracked task, so a caller's budget expiring leaves the
    /// handshake running instead of aborting it mid-flight.
    fn spawn_warm(&self, server: Arc<Server>) -> oneshot::Receiver<ToolResult<()>> {
        let (tx, rx) = oneshot::channel();
        let root = self.root.clone();
        let connected = Arc::clone(&self.connected);
        let cache_dir = self.cache_dir.clone();
        let records = self.records.clone();
        let project_env = self.project_env.clone();
        let lock = self.locks.get(&server.name).cloned();
        let task = tokio::spawn(async move {
            let result = match lock {
                Some(lock) => connect_server(
                    root,
                    server,
                    connected,
                    lock,
                    cache_dir.as_deref(),
                    records.as_deref(),
                    project_env,
                )
                .await
                .map(|_| ()),
                None => Err(ToolError::msg("unknown mcp server")),
            };
            let _ = tx.send(result);
        });
        self.track(task.abort_handle());
        rx
    }

    async fn transport_closed(&self, server: &str, error: &ToolError) -> bool {
        error.to_string().contains("Transport closed")
            || self
                .connected
                .read()
                .await
                .get(server)
                .is_some_and(|ready| ready.service.is_closed())
    }

    async fn attempt(&self, name: &str, args: &Value) -> ToolResult<String> {
        self.loaded()?;
        let Some((server_name, tool)) = name.split_once('.') else {
            return Err(ToolError::msg(format!("unknown tool {name:?}")));
        };
        let Some(server) = self.servers.iter().find(|it| it.name == server_name) else {
            return Err(ToolError::msg(format!("unknown tool {name:?}")));
        };
        if let Some(error) = &server.error {
            return Err(ToolError::msg(error.clone()));
        }
        if let Some(host) = self.link(server_name) {
            return host
                .call(name, args, None)
                .await
                .map_err(|error| ToolError::msg(error.message));
        }
        let connected = self.ensure(server_name).await?;
        connected.touch();
        let args = self.arguments(server, tool, args).await?;
        if server_name == figcraft::SERVER {
            design::resync(&self.root, server, &connected).await?;
        }
        let result = raw_call(server, &connected, tool, args).await;
        if server_name == figcraft::SERVER {
            design::sync(server, &connected).await?;
        }
        result
    }

    async fn arguments(&self, server: &Server, tool: &str, args: &Value) -> ToolResult<Value> {
        let mut args = args.clone();
        if server.name == figcraft::SERVER {
            let _ = figcraft::ensure_design_file(&self.root);
            if let Value::Object(map) = &mut args {
                if matches!(tool, "open_file" | "save_file") && !map.contains_key("path") {
                    let path = figcraft::design_path(&self.root);
                    map.insert(
                        "path".to_string(),
                        Value::String(path.to_string_lossy().into_owned()),
                    );
                }
            }
        }
        Ok(args)
    }

    async fn ensure(&self, name: &str) -> ToolResult<Arc<Connected>> {
        let server = self
            .servers
            .iter()
            .find(|it| it.name == name)
            .ok_or_else(|| ToolError::msg(format!("unknown tool {name:?}")))?;
        if let Some(error) = &server.error {
            return Err(ToolError::msg(error.clone()));
        }
        let lock = self
            .locks
            .get(name)
            .cloned()
            .ok_or_else(|| ToolError::msg(format!("unknown tool {name:?}")))?;
        connect_server(
            self.root.clone(),
            Arc::clone(server),
            Arc::clone(&self.connected),
            lock,
            self.cache_dir.as_deref(),
            self.records.as_deref(),
            self.project_env.clone(),
        )
        .await
    }
}

impl Drop for McpRegistry {
    fn drop(&mut self) {
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        for handle in pending.drain(..) {
            handle.abort();
        }
    }
}

/// A ready connection, or a new one held under this server's connect lock. The lock is
/// per server so a slow server never delays another.
async fn connect_server(
    root: PathBuf,
    server: Arc<Server>,
    connected: Arc<RwLock<BTreeMap<String, Arc<Connected>>>>,
    lock: Arc<Mutex<()>>,
    cache_dir: Option<&Path>,
    records: Option<&Path>,
    project_env: BTreeMap<String, String>,
) -> ToolResult<Arc<Connected>> {
    if let Some(ready) = ready(&connected, &server.name).await {
        return Ok(ready);
    }
    let _guard = lock.lock().await;
    if let Some(ready) = ready(&connected, &server.name).await {
        return Ok(ready);
    }
    if let Some(error) = server.recent_failure() {
        return Err(ToolError::msg(error));
    }
    let ready = match connect(&root, &server, &project_env).await {
        Ok(mut ready) => {
            server.clear_failure();
            if let (Some(dir), Some(group)) = (records, ready.group) {
                ready.record = Some(crate::mcp_host::write_record(dir, group));
            }
            ready
        }
        Err(error) => {
            server.remember_failure(&error.to_string());
            return Err(error);
        }
    };
    if server.name == figcraft::SERVER {
        design::connect_design(&root, &server, &ready).await?;
    }
    if let Some(dir) = cache_dir {
        cache::remember(
            dir,
            &server.name,
            &cache::key(&server.entry, &project_env),
            &ready.tools,
        );
    }
    let ready = Arc::new(ready);
    connected
        .write()
        .await
        .insert(server.name.clone(), Arc::clone(&ready));
    Ok(ready)
}

/// The cached connection unless the server died; a dead one is dropped so it restarts.
async fn ready(
    connected: &RwLock<BTreeMap<String, Arc<Connected>>>,
    name: &str,
) -> Option<Arc<Connected>> {
    let cached = connected.read().await.get(name).cloned();
    match cached {
        Some(cached) if !cached.service.is_closed() => Some(cached),
        Some(_) => {
            let mut map = connected.write().await;
            if map
                .get(name)
                .is_some_and(|cached| cached.service.is_closed())
            {
                map.remove(name);
            }
            None
        }
        None => None,
    }
}

fn force_session(entry: &mut Entry) {
    entry.scope = Scope::Session;
}

fn exposes(entry: &Entry, tool: &str) -> bool {
    (entry.include.is_empty() || entry.include.iter().any(|it| it == tool))
        && !entry.exclude.iter().any(|it| it == tool)
}

async fn connect(
    root: &Path,
    server: &Server,
    project_env: &BTreeMap<String, String>,
) -> ToolResult<Connected> {
    match (&server.entry.url, server.entry.transport) {
        (Some(url), Transport::Http) => connect_http(server, url).await,
        (Some(url), Transport::Sse) => connect_sse(server, url).await,
        (None, _) => connect_stdio(root, server, project_env).await,
    }
}

/// Why `entry` cannot be used, or `None`. No header value ever reaches the text.
fn entry_error(name: &str, entry: &Entry) -> Option<String> {
    let command = entry
        .command
        .as_deref()
        .map(str::trim)
        .filter(|command| !command.is_empty());
    let refuse = |why: &str| Some(format!("mcp server {name:?}: {why}"));
    match (command.is_some(), entry.url.is_some()) {
        (true, false) => None,
        (true, true) => refuse("give a command or a url, not both"),
        (false, true) => {
            if !entry.args.is_empty() {
                return refuse("url entries cannot have args");
            }
            let url = entry.url.as_deref().unwrap_or_default();
            let valid = reqwest::Url::parse(url)
                .is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.host().is_some());
            if valid {
                None
            } else {
                refuse("url must be an http(s) url such as https://host/mcp")
            }
        }
        (false, false) => refuse("give a command or a url"),
    }
}

async fn connect_stdio(
    root: &Path,
    server: &Server,
    project_env: &BTreeMap<String, String>,
) -> ToolResult<Connected> {
    let mut command =
        tokio::process::Command::new(server.entry.command.clone().unwrap_or_default());
    command
        .args(
            server
                .entry
                .args
                .iter()
                .map(|arg| arg.replace("{root}", &root.to_string_lossy())),
        )
        .envs(project_env)
        .envs(&server.entry.env)
        .current_dir(root);
    #[cfg(unix)]
    command.process_group(0);
    let transport = TokioChildProcess::new(command)
        .map_err(|error| ToolError::msg(format!("mcp server {:?}: {error}", server.name)))?;
    let group = transport.id();
    let service = tokio::time::timeout(CONNECT_TIMEOUT, ().serve(transport))
        .await
        .map_err(|_| {
            ToolError::msg(format!(
                "mcp server {:?} did not start within {}s",
                server.name,
                CONNECT_TIMEOUT.as_secs()
            ))
        })?
        .map_err(|error| ToolError::msg(format!("mcp server {:?}: {error}", server.name)))?;
    connected(server, Arc::new(service), group).await
}

async fn connected(
    server: &Server,
    service: Arc<RunningService<RoleClient, ()>>,
    group: Option<u32>,
) -> ToolResult<Connected> {
    let listed = tokio::time::timeout(CONNECT_TIMEOUT, service.list_all_tools())
        .await
        .map_err(|_| {
            ToolError::msg(format!(
                "mcp server {:?} did not list its tools within {}s",
                server.name,
                CONNECT_TIMEOUT.as_secs()
            ))
        })?
        .map_err(|error| ToolError::msg(format!("mcp server {:?}: {error}", server.name)))?;
    let tools = listed
        .into_iter()
        .filter(|tool| exposes(&server.entry, &tool.name))
        .collect();
    Ok(Connected {
        service,
        tools,
        group,
        used: std::sync::Mutex::new(Instant::now()),
        record: None,
    })
}

async fn raw_call(
    server: &Server,
    connected: &Connected,
    tool: &str,
    args: Value,
) -> ToolResult<String> {
    let arguments = match args {
        Value::Object(map) => map,
        _ => Map::new(),
    };
    let params = CallToolRequestParams::new(tool.to_string()).with_arguments(arguments);
    let call = connected.service.call_tool(params);
    let result = tokio::time::timeout(CALL_TIMEOUT, call)
        .await
        .map_err(|_| {
            ToolError::msg(format!(
                "mcp tool {tool:?} did not answer within {}s",
                CALL_TIMEOUT.as_secs()
            ))
        })?
        .map_err(|error| ToolError::msg(format!("mcp server {:?}: {error}", server.name)))?;
    render(result)
}

/// Text blocks joined; a structured answer stands in when there is no text.
fn render(result: CallToolResult) -> ToolResult<String> {
    let mut text = String::new();
    for block in &result.content {
        let Some(block) = block.as_text() else {
            continue;
        };
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&block.text);
    }
    if text.is_empty() {
        if let Some(structured) = &result.structured_content {
            text = structured.to_string();
        }
    }
    if result.is_error.unwrap_or(false) {
        let error = if text.is_empty() {
            "the tool reported an error".to_string()
        } else {
            text
        };
        return Err(ToolError::msg(error));
    }
    Ok(text)
}

fn server_tools(server: &Server, tools: &[Tool]) -> Vec<McpTool> {
    tools
        .iter()
        .map(|tool| {
            let call_name = format!("{}.{}", server.name, tool.name);
            McpTool {
                server: server.name.clone(),
                summary: server.entry.summary.clone(),
                name: tool.name.to_string(),
                signature: signature(&call_name, tool),
                call_name,
                description: tool.description.as_deref().unwrap_or_default().to_string(),
            }
        })
        .collect()
}
fn signature(call_name: &str, tool: &Tool) -> String {
    let schema = &tool.input_schema;
    let required: Vec<&str> = schema
        .get("required")
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let mut optional: Vec<&str> = schema
        .get("properties")
        .and_then(Value::as_object)
        .map(|props| {
            props
                .keys()
                .filter(|key| !required.contains(&key.as_str()))
                .map(String::as_str)
                .collect()
        })
        .unwrap_or_default();
    optional.sort_unstable();
    let params: Vec<String> = required
        .iter()
        .chain(optional.iter())
        .map(|param| format!("{param}="))
        .collect();
    format!("{call_name}({})", params.join(", "))
}

async fn connect_http(server: &Server, url: &str) -> ToolResult<Connected> {
    let config = http_config(server, url)?;
    let file = server.oauth_file();
    let fail = |error: &(dyn std::error::Error + 'static)| {
        if file.is_some() && oauth::login_required(error) {
            ToolError::msg(format!(
                "mcp server {:?}: login required; open the MCP tools tab and press Log in",
                server.name
            ))
        } else {
            connect_failed(server, url, error)
        }
    };
    let client = match &file {
        Some(file) => oauth::client(url, file)
            .await
            .map_err(|error| fail(&error))?,
        None => None,
    };
    let served = match client {
        Some(client) => {
            let transport = StreamableHttpClientTransport::with_client(client, config);
            tokio::time::timeout(CONNECT_TIMEOUT, ().serve(transport)).await
        }
        None => {
            let transport = StreamableHttpClientTransport::from_config(config);
            tokio::time::timeout(CONNECT_TIMEOUT, ().serve(transport)).await
        }
    };
    let service = served
        .map_err(|_| connect_timed_out(server, url))?
        .map_err(|error| fail(&error))?;
    connected(server, Arc::new(service), None).await
}

fn has_authorization(entry: &Entry) -> bool {
    entry
        .headers
        .keys()
        .any(|name| name.eq_ignore_ascii_case("authorization"))
}

fn can_login(file: &Path, name: &str, entry: &Entry) -> bool {
    entry.url.is_some()
        && entry.transport == Transport::Http
        && !has_authorization(entry)
        && oauth::auth_file(file, name).is_some()
}

async fn connect_sse(server: &Server, url: &str) -> ToolResult<Connected> {
    let transport = tokio::time::timeout(CONNECT_TIMEOUT, sse::connect(server, url))
        .await
        .map_err(|_| connect_timed_out(server, url))??;
    let service = tokio::time::timeout(CONNECT_TIMEOUT, ().serve(transport))
        .await
        .map_err(|_| connect_timed_out(server, url))?
        .map_err(|error| connect_failed(server, url, error))?;
    connected(server, Arc::new(service), None).await
}

fn connect_timed_out(server: &Server, url: &str) -> ToolError {
    ToolError::msg(format!(
        "mcp server {:?}: cannot connect to {url}: timed out after {}s",
        server.name,
        CONNECT_TIMEOUT.as_secs()
    ))
}

fn connect_failed(server: &Server, url: &str, error: impl std::fmt::Display) -> ToolError {
    ToolError::msg(format!(
        "mcp server {:?}: cannot connect to {url}: {error}",
        server.name
    ))
}

fn http_config(server: &Server, url: &str) -> ToolResult<StreamableHttpClientTransportConfig> {
    let mut config = StreamableHttpClientTransportConfig::with_uri(url);
    let mut headers = HashMap::new();
    for (name, value) in header_pairs(server)? {
        if name == AUTHORIZATION {
            if let Some(token) = value
                .to_str()
                .ok()
                .and_then(|value| value.strip_prefix("Bearer "))
            {
                config = config.auth_header(token);
                continue;
            }
        }
        headers.insert(name, value);
    }
    Ok(config.custom_headers(headers))
}

/// Parse the entry's headers; an error names the header and never its value.
fn header_pairs(server: &Server) -> ToolResult<Vec<(HeaderName, HeaderValue)>> {
    server
        .entry
        .headers
        .iter()
        .map(|(name, value)| {
            let parsed = HeaderName::from_bytes(name.as_bytes()).map_err(|_| {
                ToolError::msg(format!(
                    "mcp server {:?}: header name {name:?} is invalid",
                    server.name
                ))
            })?;
            let value = HeaderValue::from_str(value).map_err(|_| {
                ToolError::msg(format!(
                    "mcp server {:?}: header {name:?} has a value that is not a valid HTTP header",
                    server.name
                ))
            })?;
            Ok((parsed, value))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use std::sync::atomic::{AtomicUsize, Ordering};

    use rmcp::handler::server::ServerHandler;
    use rmcp::model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ErrorData, ListToolsResult,
        PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
    };
    use rmcp::service::{RequestContext, RoleServer};
    use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
    use rmcp::transport::{StreamableHttpServerConfig, StreamableHttpService};
    use serde_json::json;
    use tempfile::TempDir;

    use super::*;

    #[derive(Clone)]
    struct Echo;

    impl ServerHandler for Echo {
        fn get_info(&self) -> ServerConfig {
            ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
        }

        async fn list_tools(
            &self,
            _request: Option<PaginatedRequestParams>,
            _context: RequestContext<RoleServer>,
        ) -> Result<ListToolsResult, ErrorData> {
            Ok(ListToolsResult::with_all_items(vec![Tool::new(
                "echo",
                "Echo back.",
                Arc::new(Map::new()),
            )]))
        }

        async fn call_tool(
            &self,
            _request: CallToolRequestParams,
            _context: RequestContext<RoleServer>,
        ) -> Result<CallToolResponse, ErrorData> {
            Ok(CallToolResult::success(vec![rmcp::model::ContentBlock::text("pong")]).into())
        }
    }

    type Seen = Arc<std::sync::Mutex<Vec<(String, String)>>>;

    struct Http {
        url: String,
        sessions: Arc<LocalSessionManager>,
        headers: Seen,
    }

    async fn http_server() -> Http {
        let sessions = Arc::new(LocalSessionManager::default());
        let headers = Seen::default();
        let service = StreamableHttpService::new(
            || Ok(Echo),
            Arc::clone(&sessions),
            StreamableHttpServerConfig::default(),
        );
        let router = axum::Router::new().nest_service("/mcp", service).layer(
            axum::middleware::from_fn_with_state(Arc::clone(&headers), capture_headers),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listener");
        let address = listener.local_addr().expect("address");
        tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        Http {
            url: format!("http://{address}/mcp"),
            sessions,
            headers,
        }
    }

    async fn capture_headers(
        axum::extract::State(seen): axum::extract::State<Seen>,
        request: axum::extract::Request,
        next: axum::middleware::Next,
    ) -> axum::response::Response {
        for name in ["x-api-key", "authorization"] {
            if let Some(value) = request
                .headers()
                .get(name)
                .and_then(|value| value.to_str().ok())
            {
                seen.lock()
                    .expect("headers")
                    .push((name.to_string(), value.to_string()));
            }
        }
        next.run(request).await
    }

    struct Fixture {
        _dir: TempDir,
        root: PathBuf,
        file: PathBuf,
    }

    fn fixture(servers: Value) -> Fixture {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("project");
        std::fs::create_dir(&root).expect("root");
        let file = dir.path().join("mcp.json");
        std::fs::write(&file, json!({ "mcpServers": servers }).to_string()).expect("config");
        Fixture {
            _dir: dir,
            root,
            file,
        }
    }

    fn registry(fixture: &Fixture) -> McpRegistry {
        McpRegistry::load_with(&fixture.root, Some(&fixture.file), None)
    }

    #[test]
    fn a_gated_entry_needs_the_project_tool_name() {
        let fixture = fixture(json!({
            "photocraft": {"command": "figcraft-cli", "gated": true},
            "open": {"command": "figcraft-cli"},
        }));
        let names = |project_tools: Option<&[String]>| {
            McpRegistry::load_with(&fixture.root, Some(&fixture.file), project_tools)
                .servers
                .iter()
                .map(|server| server.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(Some(&[])), vec!["open"]);
        assert_eq!(
            names(Some(&["photocraft".to_string()])),
            vec!["open", "photocraft"]
        );
        assert_eq!(names(None), vec!["open", "photocraft"]);
    }

    #[test]
    fn a_scope_defaults_to_root_and_parses_each_value() {
        let fixture = fixture(json!({
            "plain": {"command": "figcraft-cli"},
            "everywhere": {"command": "figcraft-cli", "scope": "global"},
            "here": {"command": "figcraft-cli", "scope": "session"},
        }));
        let registry = registry(&fixture);
        assert_eq!(registry.scope_of("plain"), Some(Scope::Root));
        assert_eq!(registry.scope_of("everywhere"), Some(Scope::Global));
        assert_eq!(registry.scope_of("here"), Some(Scope::Session));
        assert_eq!(registry.scope_of("nosuch"), None);
    }

    #[test]
    fn servers_lists_every_entry_with_its_kind_and_scope() {
        let fixture = fixture(json!({
            "shell": {"command": "node", "summary": "runs things"},
            "box": {"url": "https://box/mcp", "scope": "global", "headers": {"Authorization": "Bearer t"}},
            "figcraft": {"command": "figcraft-mcp", "scope": "global"}
        }));
        let listed = servers(&fixture.file).expect("servers");
        let rows: Vec<_> = listed
            .iter()
            .map(|server| {
                (
                    server.name.as_str(),
                    server.kind,
                    server.scope,
                    server.gated,
                    server.summary.as_str(),
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("box", "http", Scope::Global, false, ""),
                ("figcraft", "stdio", Scope::Session, false, ""),
                ("shell", "stdio", Scope::Root, false, "runs things"),
            ]
        );

        let boxed = listed
            .iter()
            .find(|server| server.name == "box")
            .expect("box");
        assert_eq!(boxed.headers["Authorization"], "Bearer t");
    }

    #[test]
    fn servers_of_a_missing_file_are_none() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert_eq!(servers(&dir.path().join("mcp.json")), Ok(Vec::new()));
    }

    #[test]
    fn an_unknown_scope_is_a_load_error() {
        let fixture = fixture(json!({"jobs": {"command": "figcraft-cli", "scope": "planet"}}));
        let registry = registry(&fixture);
        assert!(registry.loaded().is_err(), "a bad scope is refused");
    }

    #[test]
    fn figcraft_is_session_scope_in_the_config_and_without_one() {
        let configured = registry(&fixture(json!({
            "figcraft": {"command": "figcraft-cli", "scope": "global"},
        })));
        assert_eq!(configured.scope_of(figcraft::SERVER), Some(Scope::Session));

        let dir = tempfile::tempdir().expect("tempdir");
        let builtin = McpRegistry::load_with(dir.path(), None, None);
        assert_eq!(builtin.scope_of(figcraft::SERVER), Some(Scope::Session));
    }

    #[tokio::test]
    async fn an_idle_connection_is_stopped_by_the_limit() {
        let server = http_server().await;
        let fixture = fixture(json!({"jobs": {"url": server.url}}));
        let registry = registry(&fixture);
        registry.call("jobs.echo", &json!({})).await.expect("call");
        assert_eq!(registry.connected_count().await, 1);

        let now = Instant::now() + Duration::from_secs(660);
        assert_eq!(registry.stop_idle(now, Duration::from_secs(600)).await, 1);
        assert_eq!(registry.connected_count().await, 0);
        registry
            .call("jobs.echo", &json!({}))
            .await
            .expect("a new connection answers");
        assert_eq!(registry.connected_count().await, 1);
    }

    #[tokio::test]
    async fn a_persistent_connection_is_never_stopped() {
        let server = http_server().await;
        let fixture = fixture(json!({"jobs": {"url": server.url, "persistent": true}}));
        let registry = registry(&fixture);
        registry.call("jobs.echo", &json!({})).await.expect("call");
        let now = Instant::now() + Duration::from_secs(660);
        assert_eq!(registry.stop_idle(now, Duration::from_secs(600)).await, 0);
        assert_eq!(registry.connected_count().await, 1);
    }

    #[tokio::test]
    async fn a_connection_a_caller_holds_is_not_stopped() {
        let server = http_server().await;
        let fixture = fixture(json!({"jobs": {"url": server.url}}));
        let registry = registry(&fixture);
        let held = registry.ensure("jobs").await.expect("connect");
        let now = Instant::now() + Duration::from_secs(660);
        assert_eq!(registry.stop_idle(now, Duration::from_secs(600)).await, 0);
        assert_eq!(registry.connected_count().await, 1);
        drop(held);
        assert_eq!(registry.stop_idle(now, Duration::from_secs(600)).await, 1);
    }

    #[tokio::test]
    async fn a_call_refreshes_the_idle_clock() {
        let server = http_server().await;
        let fixture = fixture(json!({"jobs": {"url": server.url}}));
        let registry = registry(&fixture);
        registry.call("jobs.echo", &json!({})).await.expect("call");
        let ready = registry.ensure("jobs").await.expect("connect");
        *ready.used.lock().unwrap_or_else(|error| error.into_inner()) =
            Instant::now() - Duration::from_secs(700);
        drop(ready);
        registry.call("jobs.echo", &json!({})).await.expect("call");
        assert_eq!(
            registry
                .stop_idle(Instant::now(), Duration::from_secs(600))
                .await,
            0
        );
        assert_eq!(registry.connected_count().await, 1);
    }

    #[tokio::test]
    async fn an_http_server_answers_a_call_with_its_headers() {
        let server = http_server().await;
        let fixture = fixture(json!({"jobs": {
            "url": server.url,
            "headers": {"x-api-key": "secret", "authorization": "Bearer tok"},
        }}));
        let registry = registry(&fixture);

        let tools = registry.tools().await.expect("tools");
        let names: Vec<&str> = tools.iter().map(|tool| tool.call_name.as_str()).collect();
        assert_eq!(names, vec!["jobs.echo"]);
        let answer = registry.call("jobs.echo", &json!({})).await.expect("call");
        assert_eq!(answer, "pong");

        let seen = server.headers.lock().expect("headers").clone();
        assert!(
            seen.contains(&("x-api-key".to_string(), "secret".to_string())),
            "{seen:?}"
        );
        assert!(
            seen.contains(&("authorization".to_string(), "Bearer tok".to_string())),
            "{seen:?}"
        );
    }

    #[tokio::test]
    async fn an_entry_needs_exactly_one_of_command_and_url() {
        let cases = [
            (
                json!({"jobs": {"command": "x", "url": "https://example.com/mcp"}}),
                "mcp server \"jobs\": give a command or a url, not both",
            ),
            (
                json!({"jobs": {}}),
                "mcp server \"jobs\": give a command or a url",
            ),
            (
                json!({"jobs": {"url": "https://example.com/mcp", "args": ["-x"]}}),
                "mcp server \"jobs\": url entries cannot have args",
            ),
            (
                json!({"jobs": {"url": "ftp://example.com/mcp"}}),
                "mcp server \"jobs\": url must be an http(s) url such as https://host/mcp",
            ),
            (
                json!({"jobs": {"url": "not a url"}}),
                "mcp server \"jobs\": url must be an http(s) url such as https://host/mcp",
            ),
        ];
        for (servers, expected) in cases {
            let fixture = fixture(servers.clone());
            let registry = registry(&fixture);
            let error = registry
                .call("jobs.list", &json!({}))
                .await
                .expect_err("refused");
            assert_eq!(error.to_string(), expected, "{servers}");
        }
    }

    #[tokio::test]
    async fn an_unknown_transport_is_a_load_error() {
        let fixture = fixture(json!({
            "jobs": {"url": "https://example.com/mcp", "transport": "websocket"},
        }));
        let registry = registry(&fixture);
        let error = registry.tools().await.expect_err("refused");
        let text = error.to_string();
        assert!(text.contains("server \"jobs\""), "{text}");
        assert!(text.contains("unknown variant"), "{text}");
    }

    #[tokio::test]
    async fn an_unreachable_http_server_is_not_retried_for_thirty_seconds() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listener");
        let address = listener.local_addr().expect("address");
        let accepts = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&accepts);
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                counted.fetch_add(1, Ordering::SeqCst);
                drop(socket);
            }
        });
        let url = format!("http://{address}/mcp");
        let fixture = fixture(json!({
            "jobs": {"url": url, "headers": {"authorization": "Bearer topsecret"}},
        }));
        let registry = registry(&fixture);

        let error = registry
            .call("jobs.list", &json!({}))
            .await
            .expect_err("cannot connect");
        let text = error.to_string();
        assert!(text.contains(&format!("cannot connect to {url}")), "{text}");
        assert!(!text.contains("topsecret"), "header value leaked: {text}");
        let dialed = accepts.load(Ordering::SeqCst);
        assert!(dialed >= 1, "the client dialed the endpoint");

        let _ = registry.tools().await;
        let _ = registry.tools().await;
        assert_eq!(
            accepts.load(Ordering::SeqCst),
            dialed,
            "a failed url server is not dialed again within 30s"
        );
    }

    #[tokio::test]
    async fn an_expired_http_session_reconnects_for_the_next_call() {
        let server = http_server().await;
        let fixture = fixture(json!({"jobs": {"url": server.url}}));
        let registry = registry(&fixture);
        let first = registry.call("jobs.echo", &json!({})).await.expect("first");
        assert_eq!(first, "pong");

        server.sessions.sessions.write().await.clear();
        let after = registry
            .call("jobs.echo", &json!({}))
            .await
            .expect("a fresh session answers");
        assert_eq!(after, "pong");
    }

    async fn protected_server(authority: Arc<oauth::fake::Authority>) -> Http {
        async fn require_bearer(
            request: axum::extract::Request,
            next: axum::middleware::Next,
        ) -> axum::response::Response {
            let allowed = request
                .headers()
                .get("authorization")
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value.starts_with("Bearer access-"));
            if allowed {
                return next.run(request).await;
            }
            axum::response::Response::builder()
                .status(401)
                .header("www-authenticate", "Bearer")
                .body(axum::body::Body::empty())
                .expect("response")
        }
        let sessions = Arc::new(LocalSessionManager::default());
        let headers = Seen::default();
        let service = StreamableHttpService::new(
            || Ok(Echo),
            Arc::clone(&sessions),
            StreamableHttpServerConfig::default(),
        );
        let router = axum::Router::new()
            .nest_service("/mcp", service)
            .layer(axum::middleware::from_fn(require_bearer))
            .layer(axum::middleware::from_fn_with_state(
                Arc::clone(&headers),
                capture_headers,
            ))
            .merge(oauth::fake::router(authority));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listener");
        let address = listener.local_addr().expect("address");
        tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        Http {
            url: format!("http://{address}/mcp"),
            sessions,
            headers,
        }
    }

    fn write_login(fixture: &Fixture, access: &str, received_at: u64) -> PathBuf {
        let file = oauth::auth_file(&fixture.file, "jobs").expect("file");
        std::fs::create_dir_all(file.parent().unwrap()).expect("dir");
        let stored = json!({
            "client_id": "cid",
            "token_response": {
                "access_token": access,
                "token_type": "bearer",
                "refresh_token": "refresh-9",
                "expires_in": 3600
            },
            "granted_scopes": [],
            "token_received_at": received_at
        });
        std::fs::write(&file, stored.to_string()).expect("write");
        file
    }

    fn now() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_secs()
    }

    const LOGIN_REQUIRED: &str = "login required; open the MCP tools tab and press Log in";

    #[tokio::test]
    async fn a_url_server_that_answers_401_without_a_login_asks_for_one() {
        let server = protected_server(Default::default()).await;
        let fixture = fixture(json!({"jobs": {"url": server.url}}));

        let error = registry(&fixture)
            .call("jobs.echo", &json!({}))
            .await
            .expect_err("401")
            .to_string();

        assert_eq!(error, format!("mcp server \"jobs\": {LOGIN_REQUIRED}"));
    }

    #[tokio::test]
    async fn a_stored_login_connects_and_an_expired_one_is_refreshed_and_saved() {
        let server = protected_server(Default::default()).await;
        let fixture = fixture(json!({"jobs": {"url": server.url}}));
        write_login(&fixture, "access-9", now());
        let reply = registry(&fixture).call("jobs.echo", &json!({})).await;
        assert_eq!(reply.expect("stored token"), "pong");

        let file = write_login(&fixture, "access-expired", 1);
        let reply = registry(&fixture).call("jobs.echo", &json!({})).await;
        assert_eq!(reply.expect("refreshed"), "pong");
        assert!(std::fs::read_to_string(file).unwrap().contains("access-1"));
    }

    #[tokio::test]
    async fn a_rejected_refresh_asks_for_a_login_drops_the_file_and_leaks_no_token() {
        let authority = Arc::new(oauth::fake::Authority::default());
        authority
            .reject_refresh
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let server = protected_server(authority).await;
        let fixture = fixture(json!({"jobs": {"url": server.url}}));
        let file = write_login(&fixture, "access-expired", 1);

        let error = registry(&fixture)
            .call("jobs.echo", &json!({}))
            .await
            .expect_err("rejected")
            .to_string();

        assert!(error.ends_with(LOGIN_REQUIRED), "{error}");
        assert!(!error.contains("refresh-9") && !error.contains("access-expired"));
        assert!(!file.exists(), "the row must show Log in again");
        assert!(!oauth::logged_in(&fixture.file, "jobs"));
    }

    #[tokio::test]
    async fn an_authorization_header_never_reads_the_login_file() {
        let server = protected_server(Default::default()).await;
        let fixture = fixture(json!({"jobs": {
            "url": server.url,
            "headers": {"authorization": "Bearer nope"}
        }}));
        let file = write_login(&fixture, "access-9", now());

        let error = registry(&fixture)
            .call("jobs.echo", &json!({}))
            .await
            .expect_err("401")
            .to_string();

        assert!(!error.contains(LOGIN_REQUIRED), "{error}");
        assert!(file.exists());
        let seen = server.headers.lock().unwrap().clone();
        assert!(
            seen.iter().all(|(_, value)| value == "Bearer nope"),
            "{seen:?}"
        );
    }

    #[tokio::test]
    async fn a_login_ends_the_failure_back_off_at_once() {
        let server = protected_server(Default::default()).await;
        let fixture = fixture(json!({"jobs": {"url": server.url}}));
        let registry = registry(&fixture);
        registry
            .call("jobs.echo", &json!({}))
            .await
            .expect_err("first call fails");

        write_login(&fixture, "access-9", now());
        registry.stop("jobs").await;

        let reply = registry.call("jobs.echo", &json!({})).await;
        assert_eq!(reply.expect("no 30 s wait"), "pong");
    }

    #[test]
    fn only_a_streamable_http_entry_without_an_authorization_header_can_log_in() {
        let fixture = fixture(json!({
            "plain": {"url": "https://a.example/mcp"},
            "pasted": {"url": "https://a.example/mcp", "headers": {"Authorization": "Bearer x"}},
            "legacy": {"url": "https://a.example/sse", "transport": "sse"},
            "local": {"command": "tool"},
        }));
        write_login(&fixture, "access-9", now());
        std::fs::rename(
            oauth::auth_file(&fixture.file, "jobs").unwrap(),
            oauth::auth_file(&fixture.file, "plain").unwrap(),
        )
        .expect("rename");

        let listed = servers(&fixture.file).expect("servers");
        let flags: Vec<_> = listed
            .iter()
            .map(|it| (it.name.as_str(), it.can_login, it.logged_in))
            .collect();

        assert_eq!(
            flags,
            [
                ("legacy", false, false),
                ("local", false, false),
                ("pasted", false, false),
                ("plain", true, true),
            ]
        );
    }
}
