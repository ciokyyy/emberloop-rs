use std::borrow::Cow;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::time::Duration;

use api::state::Settings;
use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, Method, Response, StatusCode, Uri};
use axum::routing::{any, get};
use axum::Router;
use emberloop_core::events::{EventBus, EventKind, SessionEvent};
use emberloop_core::steer::{delivered_event, SteerEntry, SteerQueue, SteerQueues};
use futures::{Stream, StreamExt};
use prompts::{
    render_text, PinnedPrompts, PromptError, PromptStore, PromptVars, ACP_STATUS_REPORT,
};
use serde_json::{json, Value};
use store::{DataRoot, ProjectsStore, SessionsStore};
use tokio::time::timeout;

use crate::compressor::{
    compressible_end, foldable_runs, run_label, summary_runs, CompressCall, CompressPolicy,
    DecompressCall,
};
use crate::history::{GoldfishPersona, History, Prepare, PrepareOutcome};
use crate::marker;
use crate::meter;
use crate::submit;
use crate::token::{TokenError, TokenSigner};
use crate::tokens::turns_tokens;
use crate::turnkeys;
use crate::wire::{
    anthropic_model_turn, extract_core_contents, extract_proxy_call_from_payload,
    write_core_contents, AnthropicBlocks, WireKind,
};
pub const DEFAULT_UPSTREAM: &str = "https://daily-cloudcode-pa.googleapis.com";
pub const DEFAULT_OPENCODE_UPSTREAM: &str = "https://opencode.ai/inference/go";
pub const DEFAULT_CLAUDE_UPSTREAM: &str = "https://api.anthropic.com";
const DEFAULT_ROUND_TIMEOUT: Duration = Duration::from_secs(120);
/// The kernel's limit on unacknowledged data, tied to the round timeout because a quiet stream may
/// stay silent for a whole round. reqwest's own 30 s default outran the 10 s keepalive's backoff and
/// killed healthy quiet streams at ~40 s.
#[cfg(any(target_os = "linux", target_os = "android", target_os = "fuchsia"))]
const UPSTREAM_TCP_USER_TIMEOUT: Duration = DEFAULT_ROUND_TIMEOUT;
/// Extra tries after a connect failure or a gateway status, each waiting one more step.
const SEND_RETRIES: u32 = 2;
const DEFAULT_RETRY_BACKOFF: Duration = Duration::from_millis(500);
const MAX_TOOL_ROUNDS: usize = 8;
const MAX_BODY_BYTES: usize = 128 * 1024 * 1024;

type ByteStream = std::pin::Pin<Box<dyn Stream<Item = Result<Bytes, reqwest::Error>> + Send>>;

#[derive(Clone, Debug)]
pub struct ProxyConfig {
    /// Absolute upstream origin, e.g. the Cloud Code CCPA endpoint.
    pub upstream_base: String,
    /// HMAC key for Session tokens. The daemon generates one per run.
    pub token_secret: Vec<u8>,
    /// OpenCode Go origin the pi wires (chat, responses, messages) stream to.
    pub opencode_upstream: String,
    /// Origin the `claude/<path>` route forwards to; tests point it at a fake.
    pub claude_upstream: String,
    /// Replaces every key provider's origin on `x/<id>/…` routes; tests point it at a fake.
    pub provider_origin: Option<String>,
    /// The global skills root: with the Project root it locates a goldfish's persona.
    pub global_skills: Option<std::path::PathBuf>,
    /// The daemon's config root: Global Rules are read from its `RULES.md` every turn.
    pub config_root: Option<std::path::PathBuf>,
    /// How long one upstream round may take to answer or to produce its next chunk.
    pub round_timeout: Duration,
    /// The wait before the first retry of a failed send; the next waits twice as long.
    pub retry_backoff: Duration,
}

impl ProxyConfig {
    pub fn new(token_secret: impl Into<Vec<u8>>) -> Self {
        Self {
            upstream_base: DEFAULT_UPSTREAM.to_string(),
            token_secret: token_secret.into(),
            opencode_upstream: DEFAULT_OPENCODE_UPSTREAM.to_string(),
            claude_upstream: DEFAULT_CLAUDE_UPSTREAM.to_string(),
            provider_origin: None,
            global_skills: None,
            config_root: None,
            round_timeout: DEFAULT_ROUND_TIMEOUT,
            retry_backoff: DEFAULT_RETRY_BACKOFF,
        }
    }

    pub fn with_upstream(mut self, upstream_base: impl Into<String>) -> Self {
        self.upstream_base = upstream_base.into();
        self
    }
}

impl ProxyConfig {
    pub fn with_opencode_upstream(mut self, upstream_base: impl Into<String>) -> Self {
        self.opencode_upstream = upstream_base.into();
        self
    }
}

impl ProxyConfig {
    pub fn with_claude_upstream(mut self, origin: impl Into<String>) -> Self {
        self.claude_upstream = origin.into();
        self
    }

    pub fn with_provider_origin(mut self, origin: impl Into<String>) -> Self {
        self.provider_origin = Some(origin.into());
        self
    }
    pub fn with_global_skills(mut self, global_skills: Option<std::path::PathBuf>) -> Self {
        self.global_skills = global_skills;
        self
    }

    pub fn with_config_root(mut self, config_root: Option<std::path::PathBuf>) -> Self {
        self.config_root = config_root;
        self
    }

    pub fn with_round_timeout(mut self, round_timeout: Duration) -> Self {
        self.round_timeout = round_timeout;
        self
    }

    pub fn with_retry_backoff(mut self, retry_backoff: Duration) -> Self {
        self.retry_backoff = retry_backoff;
        self
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ProxyError {
    #[error("unknown provider {0}")]
    UnknownProvider(String),
    #[error("invalid session token")]
    Token(#[from] TokenError),
    #[error("unknown session")]
    UnknownSession,
    #[error("prompt error: {0}")]
    Prompt(#[from] PromptError),
    #[error("invalid request body: {0}")]
    Json(#[from] serde_json::Error),
    #[error("upstream error: {0}")]
    Upstream(#[from] reqwest::Error),
    #[error("upstream answered {0}")]
    UpstreamStatus(String),
    #[error("{0}")]
    Encoding(#[from] crate::encoding::Error),
    #[error("request body too large")]
    BodyTooLarge,
    #[error("request has no conversation contents")]
    NoContents,
    #[error("proxy tool round limit reached")]
    ToolRoundLimit,
    #[error("upstream round timed out")]
    Timeout,
    #[error("splice store: {0}")]
    Splice(#[from] std::io::Error),
    #[error("compression store: {0}")]
    Compression(String),
    #[error("lock poisoned")]
    Lock,
    #[error("persona {0} not found")]
    Persona(String),
}

#[derive(Clone)]
pub struct ProxyState {
    inner: Arc<ProxyInner>,
}

struct ProxyInner {
    config: ProxyConfig,
    signer: TokenSigner,
    sessions: SessionsStore,
    projects: ProjectsStore,
    data_root: DataRoot,
    prompts: Arc<PromptStore>,
    models: Arc<api::models::ModelCatalogue>,
    events: Arc<EventBus>,
    steers: SteerQueues,
    client: reqwest::Client,
    settings: Arc<tokio::sync::RwLock<Settings>>,
    runtimes: RwLock<HashMap<String, Arc<SessionRuntime>>>,
}

struct SessionRuntime {
    pins: PinnedPrompts,
    /// Frozen skill catalog and pinned reviewer instructions, read once per Session runtime.
    catalog: String,
    subagent_role: Option<String>,
    goldfish: Option<GoldfishPersona>,
    project_root: Option<std::path::PathBuf>,
    config_root: Option<std::path::PathBuf>,
    /// Every history guard, behind the one lock so a request, a fold and a steer cannot interleave.
    history: Mutex<History>,
    /// Set by an emergency nudge; while set, every outgoing request truncates its older large
    /// results, so the truncated prefix stays byte-identical. Cleared by a fold or a reset.
    /// In memory only: a restarted proxy starts clear.
    emergency_truncated: AtomicBool,
    /// Written by the streaming usage capture, read by the nudge: outside the lock so neither waits.
    last_input_tokens: AtomicU64,
}

impl SessionRuntime {
    fn new(
        pins: PinnedPrompts,
        spill_dir: std::path::PathBuf,
        splices_file: std::path::PathBuf,
    ) -> Result<Self, ProxyError> {
        let catalog = std::fs::read_to_string(splices_file.with_file_name("skill-catalog.md"))
            .unwrap_or_default();
        Ok(Self {
            pins,
            catalog,
            subagent_role: None,
            goldfish: None,
            project_root: None,
            config_root: None,
            history: Mutex::new(History::open(&spill_dir, &splices_file)?),
            emergency_truncated: AtomicBool::new(false),
            last_input_tokens: AtomicU64::new(0),
        })
    }

    fn history(&self) -> Result<MutexGuard<'_, History>, ProxyError> {
        self.history.lock().map_err(|_| ProxyError::Lock)
    }
}

impl ProxyState {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        config: ProxyConfig,
        sessions: SessionsStore,
        projects: ProjectsStore,
        data_root: DataRoot,
        prompts: Arc<PromptStore>,
        models: Arc<api::models::ModelCatalogue>,
        events: Arc<EventBus>,
        steers: SteerQueues,
        settings: Arc<tokio::sync::RwLock<Settings>>,
    ) -> Self {
        let signer = TokenSigner::new(config.token_secret.clone());
        Self {
            inner: Arc::new(ProxyInner {
                config,
                signer,
                sessions,
                projects,
                data_root,
                prompts,
                models,
                events,
                steers,
                client: upstream_client(),
                settings,
                runtimes: RwLock::new(HashMap::new()),
            }),
        }
    }

    pub fn prompts(&self) -> Arc<PromptStore> {
        Arc::clone(&self.inner.prompts)
    }

    /// The context window of the Session's model, `None` when the catalogue does not know it.
    pub async fn context_window(&self, session_id: &str) -> Option<usize> {
        let meta = self.inner.sessions.get(session_id).await?;
        self.inner.models.window(&meta.model).await
    }

    pub fn token_for(&self, session_id: &str) -> String {
        self.inner.signer.sign(session_id)
    }

    /// The Session's harness conversation started over, so the splices and
    /// compressed blocks stored for the old one no longer fit its history.
    pub async fn reset_history(&self, session_id: &str) -> Result<(), ProxyError> {
        let runtime = self.runtime(session_id).await?;
        runtime.emergency_truncated.store(false, Ordering::Relaxed);
        let mut history = runtime.history()?;
        history.reset()
    }

    async fn runtime(&self, session_id: &str) -> Result<Arc<SessionRuntime>, ProxyError> {
        if let Some(runtime) = self.cached_runtime(session_id)? {
            return Ok(runtime);
        }

        let meta = self
            .inner
            .sessions
            .get(session_id)
            .await
            .ok_or(ProxyError::UnknownSession)?;
        let project = self.inner.projects.get(&meta.project_id).await;
        let level = self
            .inner
            .settings
            .read()
            .await
            .ponytail_default_level
            .clone();
        let vars = PromptVars {
            project_name: project.as_ref().map(|p| p.name.clone()).unwrap_or_default(),
            project_root: project
                .as_ref()
                .map(|p| p.root.to_string_lossy().to_string())
                .unwrap_or_default(),
            level,
            date: String::new(),
            session_id: session_id.to_string(),
            ..Default::default()
        };
        let pins = PinnedPrompts::pin(&self.inner.prompts, &vars)?;
        let hashes = pins.hashes();
        if meta.prompt_hashes != hashes {
            // A resumed Session cannot recover text pinned by a previous
            // process, so it records the text it pins now.
            let _ = self
                .inner
                .sessions
                .set_prompt_hashes(session_id, hashes)
                .await;
        }
        let spill = self.inner.data_root.session_spill_dir(session_id);
        let splices = self.inner.data_root.session_splices_file(session_id);
        let mut runtime = SessionRuntime::new(pins, spill, splices)?;
        runtime.project_root = project.as_ref().map(|p| p.root.clone());
        runtime.config_root = self.inner.config.config_root.clone();
        if let Some(reviewer) = &meta.reviewer {
            runtime.subagent_role = Some(reviewer.role.clone());
            if let (true, Some(persona)) = (reviewer.role == "goldfish", &reviewer.persona) {
                runtime.goldfish = Some(GoldfishPersona {
                    id: persona.clone(),
                    global_skills: self.inner.config.global_skills.clone(),
                    project_root: project.as_ref().map(|p| p.root.clone()).unwrap_or_default(),
                });
            }
            if reviewer.is_reviewer() {
                let id = match reviewer.role.as_str() {
                    "spec" => prompts::REVIEWER_SPEC,
                    "design" => prompts::REVIEWER_DESIGN,
                    _ => prompts::REVIEWER_STANDARDS,
                };
                runtime.catalog.push_str("\n\n");
                runtime
                    .catalog
                    .push_str(runtime.pins.text(id).unwrap_or_default());
            }
        }
        let runtime = Arc::new(runtime);

        let mut runtimes = self.inner.runtimes.write().map_err(|_| ProxyError::Lock)?;
        Ok(runtimes
            .entry(session_id.to_string())
            .or_insert(runtime)
            .clone())
    }

    fn cached_runtime(&self, session_id: &str) -> Result<Option<Arc<SessionRuntime>>, ProxyError> {
        Ok(self
            .inner
            .runtimes
            .read()
            .map_err(|_| ProxyError::Lock)?
            .get(session_id)
            .cloned())
    }
}

pub fn router(state: ProxyState) -> Router {
    Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/proxy/{token}/{*rest}", any(handler))
        .with_state(state)
}

async fn handler(
    State(state): State<ProxyState>,
    Path((token, rest)): Path<(String, String)>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> Response<Body> {
    match dispatch(state, token, rest, method, uri, headers, body).await {
        Ok(response) => response,
        Err(error) => error_response(&error),
    }
}

async fn dispatch(
    state: ProxyState,
    token: String,
    rest: String,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> Result<Response<Body>, ProxyError> {
    let session_id = state.inner.signer.verify(&token)?;
    let body = axum::body::to_bytes(body, MAX_BODY_BYTES)
        .await
        .map_err(|_| ProxyError::BodyTooLarge)?;

    let config = &state.inner.config;
    let (base, path, wire) = if let Some(path) = rest.strip_prefix("claude/") {
        // The Claude CLI's own credential passes through; only the generation path is a wire.
        let wire = (path == "v1/messages").then_some(WireKind::Anthropic);
        (config.claude_upstream.clone(), path.to_string(), wire)
    } else {
        match provider_route(config, &rest)? {
            Some((origin, path)) => {
                let wire = WireKind::from_rest(&path).map(|(wire, _)| wire);
                (origin, path, wire)
            }
            None => match WireKind::from_rest(&rest) {
                Some((wire, Some(pi_path))) => {
                    (config.opencode_upstream.clone(), pi_path, Some(wire))
                }
                Some((wire, None)) => (config.upstream_base.clone(), rest, Some(wire)),
                None => (config.upstream_base.clone(), rest, None),
            },
        }
    };
    let Some(wire) = wire else {
        return forward_plain(&state, &method, &base, &path, uri.query(), &headers, body).await;
    };
    let encoding = headers
        .get(header::CONTENT_ENCODING)
        .and_then(|value| value.to_str().ok());
    let body = crate::encoding::decode(encoding, body, MAX_BODY_BYTES)?;
    handle_generation(
        &state,
        &session_id,
        wire,
        &base,
        &path,
        uri.query(),
        &headers,
        body,
    )
    .await
}

/// `x/<provider>/<path>` -> the provider's origin and `<path>`; `None` for any other route.
fn provider_route(
    config: &ProxyConfig,
    rest: &str,
) -> Result<Option<(String, String)>, ProxyError> {
    let Some(tail) = rest.strip_prefix("x/") else {
        return Ok(None);
    };
    let (id, path) = tail.split_once('/').unwrap_or((tail, ""));
    let provider = emberloop_core::providers::proxy_provider(id)
        .ok_or_else(|| ProxyError::UnknownProvider(id.to_string()))?;
    let origin = config
        .provider_origin
        .clone()
        .unwrap_or_else(|| provider.split().0.to_string());
    Ok(Some((origin, path.to_string())))
}

/// The OpenCode Go path for a pi wire, by the request path suffix pi appends
/// to its base URL; `None` for everything else (Cloud Code, plain forwards).
#[cfg(test)]
fn pi_upstream_path(rest: &str) -> Option<String> {
    if rest.ends_with("/chat/completions") {
        Some("openai/v1/chat/completions".to_string())
    } else if rest.ends_with("/responses") {
        Some("openai/v1/responses".to_string())
    } else if rest.ends_with("/messages") {
        Some("anthropic/v1/messages".to_string())
    } else {
        rest.strip_prefix("v1/models/")
            .map(|model| format!("google/v1beta/models/{model}"))
    }
}

async fn forward_plain(
    state: &ProxyState,
    method: &Method,
    base: &str,
    path: &str,
    query: Option<&str>,
    headers: &HeaderMap,
    body: Bytes,
) -> Result<Response<Body>, ProxyError> {
    let url = upstream_url(base, path, query);
    let mut request = state.inner.client.request(method.clone(), url);
    for (name, value) in headers {
        if is_hop_by_hop(name.as_str()) {
            continue;
        }
        request = request.header(name.as_str(), value.as_bytes());
    }
    let response = request.body(body).send().await?;
    let status = axum_status(response.status());
    let content_type = header_value(response.headers(), header::CONTENT_TYPE.as_str());
    let bytes = response.bytes().await?;
    Ok(response_with(status, content_type.as_deref(), bytes))
}

#[allow(clippy::too_many_arguments)]
async fn handle_generation(
    state: &ProxyState,
    session_id: &str,
    wire: WireKind,
    base: &str,
    path: &str,
    query: Option<&str>,
    headers: &HeaderMap,
    body: Bytes,
) -> Result<Response<Body>, ProxyError> {
    let runtime = state.runtime(session_id).await?;
    let mut request: Value = serde_json::from_slice(&body)?;
    // A subagent that already delivered its report waits for the parent's steer: an accepted
    // submit ends the turn instead of starting a model round the harness never asked for.
    if runtime.subagent_role.is_some() && submit::accepted(wire, &request) {
        dump_request(session_id, "in", &request);
        let (content_type, answer) = submit::answer(wire, &request, path, query);
        return Ok(response_with(
            StatusCode::OK,
            Some(content_type),
            Bytes::from(answer),
        ));
    }
    let queue = state.inner.steers.queue(session_id);
    queue.begin_request().await;
    dump_request(session_id, "in", &request);
    let injected = inject_steer(&runtime, wire, &mut request, &queue).await;
    let window = context_window(state, session_id).await;
    let settings = state.inner.settings.read().await.clone();
    let global_rules = with_base_url_line(
        &settings.base_url,
        read_rules(runtime.config_root.as_deref()),
    );
    let rules = read_rules(runtime.project_root.as_deref());
    let step = Prepare {
        wire,
        settings: &settings,
        window,
        pins: &runtime.pins,
        catalog: &runtime.catalog,
        rules: &rules,
        global_rules: &global_rules,
        role: runtime.subagent_role.as_deref(),
        goldfish: runtime.goldfish.as_ref(),
        last_input_tokens: runtime.last_input_tokens.load(Ordering::Relaxed),
    };
    let outcome = runtime.history()?.prepare(step, &mut request)?;
    if let Some(emergency) = outcome.emergency {
        runtime
            .emergency_truncated
            .store(emergency, Ordering::Relaxed);
    }
    let observed_gate = outcome.gate.clone();
    publish_prepare_events(&state.inner.events, session_id, outcome);
    dump_request(session_id, "out", &request);
    let url = upstream_url(base, path, query);
    let sent = outgoing_body(&runtime, wire, &request);
    dump_request(session_id, "wire", &sent);
    let call_started = std::time::Instant::now();
    let response = match send_stream(
        &state.inner.client,
        &url,
        headers,
        &sent,
        &state.inner.config,
    )
    .await
    {
        Ok(response) => response,
        Err(error) => {
            settle_steer(&queue, &injected, None, &state.inner.events, session_id).await;
            return Err(error);
        }
    };
    let status = axum_status(response.status());
    settle_steer(
        &queue,
        &injected,
        Some(status.as_u16()),
        &state.inner.events,
        session_id,
    )
    .await;
    if let Some(gate) = observed_gate.filter(|_| status.is_success()) {
        runtime.history()?.commit_gate(gate)?;
    }
    let content_type = header_value(response.headers(), header::CONTENT_TYPE.as_str());
    if !status.is_success() {
        let bytes = response.bytes().await?;
        return Ok(response_with(status, content_type.as_deref(), bytes));
    }
    if content_type
        .as_deref()
        .is_some_and(|value| value.contains("text/event-stream"))
    {
        let sse = SseState::new(
            state.clone(),
            runtime,
            session_id.to_string(),
            wire,
            url,
            headers.clone(),
            request,
            response,
            settings,
            window,
            call_started,
        );
        return Ok(streaming_response(sse));
    }
    let first_bytes = read_body_with_replay(
        &state.inner.client,
        &state.inner.config,
        &url,
        headers,
        &request,
        response,
    )
    .await?;
    buffered_generation(
        state,
        runtime,
        session_id,
        wire,
        url,
        headers,
        request,
        (status, content_type, first_bytes),
        settings,
        window,
        call_started,
    )
    .await
}

fn publish_prepare_events(events: &EventBus, session_id: &str, outcome: PrepareOutcome) {
    if let Some(report) = outcome.nudge {
        events.publish(SessionEvent::new(
            session_id,
            0,
            EventKind::Compression,
            json!({
                "action": "nudge",
                "text": format!("nudge: {}", report.kind),
                "kind": report.kind,
                "tokens": report.tokens,
                "sinceLast": report.since_last,
            }),
        ));
    }
    if let Some(text) = outcome.preflight {
        events.publish(SessionEvent::new(
            session_id,
            0,
            EventKind::Compression,
            json!({ "action": "preflight", "text": text }),
        ));
    }
    if let Some(text) = outcome.unmatched {
        events.publish(SessionEvent::new(
            session_id,
            0,
            EventKind::Compression,
            json!({ "action": "fold-miss", "text": text }),
        ));
    }
}

#[allow(clippy::too_many_arguments)]
async fn buffered_generation(
    state: &ProxyState,
    runtime: Arc<SessionRuntime>,
    session_id: &str,
    wire: WireKind,
    url: String,
    headers: &HeaderMap,
    mut request: Value,
    first: (StatusCode, Option<String>, Bytes),
    settings: Settings,
    window: usize,
    mut round_started: std::time::Instant,
) -> Result<Response<Body>, ProxyError> {
    let aliases = crate::wire::tool_aliases(&request);
    let mut final_response = None;
    let mut current = Some(first);
    let mut compress_guard = CompressGuard::default();
    for _ in 0..MAX_TOOL_ROUNDS {
        let (status, content_type, bytes) = match current.take() {
            Some(response) => response,
            None => {
                round_started = std::time::Instant::now();
                let sent = outgoing_body(&runtime, wire, &request);
                send_generation(
                    &state.inner.client,
                    &url,
                    headers,
                    &sent,
                    &state.inner.config,
                )
                .await?
            }
        };
        if !status.is_success() {
            return Ok(response_with(status, content_type.as_deref(), bytes));
        }
        let Some(call) = extract_proxy_call(&bytes) else {
            final_response = Some((status, content_type, bytes));
            break;
        };
        let assistant = response_content(wire, &bytes);
        let (turns, after) = run_proxy_tool(
            state,
            session_id,
            &runtime,
            wire,
            &mut request,
            call,
            &assistant,
            &settings,
            window,
            &mut compress_guard,
        )?;
        store_proxy_splice(&runtime, &turns, after)?;
    }

    let Some((status, content_type, mut bytes)) = final_response else {
        return Err(ProxyError::ToolRoundLimit);
    };
    if !aliases.is_empty() {
        if let Ok(mut payload) = serde_json::from_slice::<Value>(&bytes) {
            if crate::wire::rewrite_response_tool_names(wire, &mut payload, &aliases) {
                bytes = Bytes::from(serde_json::to_vec(&payload).map_err(ProxyError::Json)?);
            }
            if tracing::enabled!(tracing::Level::DEBUG) {
                let declared: HashSet<String> = crate::wire::declared_tool_names(&request)
                    .into_iter()
                    .map(str::to_string)
                    .collect();
                crate::wire::note_unknown_tool_names(wire, &mut payload, &declared, &aliases);
            }
        }
    }
    let sent = outgoing_body(&runtime, wire, &request);
    let duration_ms = round_started.elapsed().as_millis() as u64;
    publish_usage(
        state,
        session_id,
        &runtime,
        &bytes,
        wire,
        &sent,
        Some(duration_ms),
    )
    .await;
    Ok(response_with(status, content_type.as_deref(), bytes))
}

/// The content blocks of a buffered Anthropic response; the other wires keep none.
fn response_content(wire: WireKind, bytes: &Bytes) -> Vec<Value> {
    if wire != WireKind::Anthropic {
        return Vec::new();
    }
    serde_json::from_slice::<Value>(bytes)
        .ok()
        .and_then(|payload| payload.get("content").and_then(Value::as_array).cloned())
        .unwrap_or_default()
}

/// One scripted step of a golden corpus case. Test-only: production reaches these paths through
/// the request handler, and the corpus in `tests/golden_prepare.rs` pins what each one sends.
#[doc(hidden)]
#[derive(Debug, Clone)]
pub enum PrepareStep {
    /// One harness request: the body it sent, prepared exactly as `History::prepare` does, with the
    /// nudge gate committed as a successful upstream would.
    Request(Value),
    /// The harness conversation started over, as a harness switch does.
    Reset,
    /// A model `compress` round: the fold runs and its pair is stored, as `buffered_generation`
    /// does after `run_proxy_tool`.
    Fold {
        start: usize,
        end: usize,
        summary: String,
    },
}

/// A corpus case's pinned outputs: the prepared request and the two files it left behind.
#[doc(hidden)]
#[derive(Debug, Clone)]
pub struct PreparedCorpus {
    pub request: Value,
    pub splices: Vec<u8>,
    pub nudge: Vec<u8>,
}

/// Drives one golden corpus case through production's own preparation.
#[doc(hidden)]
pub async fn prepare_for_test(
    state: &ProxyState,
    session_id: &str,
    wire: WireKind,
    window: usize,
    settings: &Settings,
    steps: &[PrepareStep],
) -> Result<PreparedCorpus, ProxyError> {
    let runtime = state.runtime(session_id).await?;
    let mut request = Value::Null;
    let mut compress_guard = CompressGuard::default();
    for step in steps {
        match step {
            PrepareStep::Request(body) => {
                let mut body = body.clone();
                let step = Prepare {
                    wire,
                    settings,
                    window,
                    pins: &runtime.pins,
                    catalog: &runtime.catalog,
                    rules: "",
                    global_rules: "",
                    role: runtime.subagent_role.as_deref(),
                    goldfish: runtime.goldfish.as_ref(),
                    last_input_tokens: runtime.last_input_tokens.load(Ordering::Relaxed),
                };
                let outcome = runtime.history()?.prepare(step, &mut body)?;
                if let Some(emergency) = outcome.emergency {
                    runtime
                        .emergency_truncated
                        .store(emergency, Ordering::Relaxed);
                }
                if let Some(gate) = outcome.gate {
                    runtime.history()?.commit_gate(gate)?;
                }
                request = body;
            }
            PrepareStep::Reset => state.reset_history(session_id).await?,
            PrepareStep::Fold {
                start,
                end,
                summary,
            } => {
                let call = ProxyCall {
                    name: "compress".to_string(),
                    id: "call_fold".to_string(),
                    part: Value::Null,
                    args: json!({"start": start, "end": end, "summary": summary, "topic": "corpus"}),
                };
                let (turns, after) = run_proxy_tool(
                    state,
                    session_id,
                    &runtime,
                    wire,
                    &mut request,
                    call,
                    &[],
                    settings,
                    window,
                    &mut compress_guard,
                )?;
                store_proxy_splice(&runtime, &turns, after)?;
            }
        }
    }
    let splices = state.inner.data_root.session_splices_file(session_id);
    Ok(PreparedCorpus {
        request,
        splices: corpus_file(&splices),
        nudge: corpus_file(&splices.with_file_name("nudge.json")),
    })
}

fn corpus_file(path: &std::path::Path) -> Vec<u8> {
    std::fs::read(path).unwrap_or_default()
}

pub(crate) fn compress_policy(settings: &Settings) -> CompressPolicy {
    CompressPolicy {
        preserve_recent_messages: settings.preserve_recent_messages as usize,
        protected_tools: settings.protected_tools.clone(),
    }
}

pub(crate) fn strip_forged_markers(contents: &mut [Value]) {
    for turn in contents.iter_mut() {
        let role = turn.get("role").and_then(Value::as_str).unwrap_or_default();
        if role != "model" && role != "assistant" {
            continue;
        }
        let mut cleaned = false;
        let Some(parts) = turn.get_mut("parts").and_then(Value::as_array_mut) else {
            continue;
        };
        for part in parts {
            let Some(text) = part.get("text").and_then(Value::as_str) else {
                continue;
            };
            if !marker::is_tool_text(text) {
                continue;
            }
            let kept = text
                .lines()
                .filter(|line| !marker::is_tool_text(line))
                .collect::<Vec<_>>()
                .join("\n");
            part["text"] = json!(kept.trim());
            cleaned = true;
        }
        if cleaned {
            if let Some(raw) = turn.get_mut(turnkeys::RAW) {
                strip_raw_markers(raw);
            }
        }
    }
}

fn strip_raw_markers(raw: &mut Value) {
    if let Some(content) = raw.get("content").and_then(Value::as_str) {
        let kept = content
            .lines()
            .filter(|line| !marker::is_tool_text(line))
            .collect::<Vec<_>>()
            .join("\n");
        raw["content"] = json!(kept.trim());
    }
    if let Some(blocks) = raw.get_mut("content").and_then(Value::as_array_mut) {
        for block in blocks {
            let Some(text) = block.get("text").and_then(Value::as_str) else {
                continue;
            };
            if !marker::is_tool_text(text) {
                continue;
            }
            block["text"] = json!(text
                .lines()
                .filter(|line| { !marker::is_tool_text(line) })
                .collect::<Vec<_>>()
                .join("\n")
                .trim());
        }
    }
}

/// The body as it goes upstream. While an emergency holds, older results are cut short on this
/// copy only: the stored request keeps every result, so a compress or decompress run in it works
/// on the full text.
fn outgoing_body<'a>(
    runtime: &SessionRuntime,
    wire: WireKind,
    request: &'a Value,
) -> Cow<'a, Value> {
    crate::history::outgoing_body(
        runtime.emergency_truncated.load(Ordering::Relaxed),
        wire,
        request,
    )
}

async fn context_window(state: &ProxyState, session_id: &str) -> usize {
    match state.inner.sessions.get(session_id).await {
        Some(meta) => state.inner.models.window(&meta.model).await.unwrap_or(0),
        None => 0,
    }
}

fn with_base_url_line(base_url: &str, rules: String) -> String {
    let base_url = base_url.trim().trim_end_matches('/');
    if base_url.is_empty() {
        return rules;
    }
    let line = format!(
        "Emberloop is served at {base_url}. Use it for every callback, redirect or link the user must open."
    );
    if rules.is_empty() {
        line
    } else {
        format!("{line}\n\n{rules}")
    }
}

fn read_rules(root: Option<&std::path::Path>) -> String {
    match root {
        Some(root) => api::rules::read(root).unwrap_or_else(|error| {
            tracing::warn!(%error, "cannot read Rules; sending none");
            String::new()
        }),
        None => String::new(),
    }
}

pub(crate) fn kilo(tokens: u64) -> String {
    format!("{:.1}K", tokens as f64 / 1000.0)
}

pub(crate) struct CompressibleView {
    pub(crate) tokens: u64,
    pub(crate) unoffered: u64,
    pub(crate) breakdown: String,
    pub(crate) ranges: String,
}

/// The compressible view: only the foldable runs inside `1..end` count, so protected turns
/// (system reminders) add neither tokens nor a range to the nudge.
pub(crate) fn compressible_view(
    turns: &[Value],
    preserve_recent_messages: usize,
) -> CompressibleView {
    let end = compressible_end(turns, preserve_recent_messages);
    let runs = foldable_runs(turns, end);
    let tokens: u64 = runs
        .iter()
        .map(|run| turns_tokens(&turns[run.clone()]))
        .sum();
    let ranges = if runs.is_empty() {
        "Compressible ranges (0, oldest first): none".to_string()
    } else {
        let mut lines = vec![format!(
            "Compressible ranges ({}, oldest first):",
            runs.len()
        )];
        for run in &runs {
            // The compress arguments verbatim: `end` is exclusive there.
            lines.push(format!(
                "  {}  {} turns  {} tokens",
                run_label(run),
                run.len(),
                kilo(turns_tokens(&turns[run.clone()]))
            ));
        }
        lines.push(
            concat!(
                "Each line is one range. Never span two lines in one range: ",
                "the turns between lines never fold (protected content or a block summary)."
            )
            .to_string(),
        );
        lines.join("\n")
    };
    CompressibleView {
        tokens,
        unoffered: turns_tokens(turns).saturating_sub(tokens),
        breakdown: format!(
            "Context breakdown: {} tool | {} text",
            kilo(tokens),
            turns.len() - end
        ),
        ranges,
    }
}
pub(crate) fn summary_view(turns: &[Value], preserve_recent_messages: usize) -> (u64, String) {
    let runs = summary_runs(turns, compressible_end(turns, preserve_recent_messages));
    let tokens = runs
        .iter()
        .map(|run| turns_tokens(&turns[run.clone()]))
        .sum();
    let mut lines = vec![format!(
        "Block summaries to distill ({}, oldest first):",
        runs.len()
    )];
    lines.extend(runs.iter().map(|run| {
        format!(
            "  {}  {} blocks  {} tokens",
            run_label(run),
            run.len(),
            kilo(turns_tokens(&turns[run.clone()]))
        )
    }));
    (tokens, lines.join("\n"))
}

async fn inject_steer(
    runtime: &SessionRuntime,
    wire: WireKind,
    request: &mut Value,
    queue: &SteerQueue,
) -> Vec<SteerEntry> {
    let entries = queue.drain_pending().await;
    if entries.is_empty() {
        return entries;
    }
    let ids: Vec<String> = entries.iter().map(|entry| entry.id.clone()).collect();
    let Some(turn_id) = extract_core_contents(wire, request_body_mut(request))
        .and_then(|contents| last_tool_result_id(&contents))
    else {
        queue.requeue(&ids).await;
        return Vec::new();
    };
    // Images ride as inlineData parts in core format; the text part is left out when empty.
    let mut parts: Vec<Value> = entries
        .iter()
        .flat_map(|entry| entry.images.iter())
        .map(|image| json!({ "inlineData": { "mimeType": image.mime_type, "data": image.data_base64 } }))
        .collect();
    let text = entries
        .iter()
        .map(|entry| entry.text.as_str())
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    if !text.is_empty() {
        parts.insert(0, json!({ "text": text }));
    }
    if let Ok(mut history) = runtime.history() {
        history.record_steer(
            &turn_id,
            ids.join("-"),
            json!({ "role": "user", "parts": parts }),
        );
    }
    entries
}

fn last_tool_result_id(contents: &[Value]) -> Option<String> {
    contents.iter().rev().find_map(|turn| {
        turn.get("parts")
            .and_then(Value::as_array)?
            .iter()
            .find_map(|part| {
                part.get("functionResponse")
                    .and_then(|response| response.get("id"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
    })
}

/// A 2xx head means the model saw the entries; a failure before the head puts
/// them back for the next request or the idle wake.
async fn settle_steer(
    queue: &SteerQueue,
    entries: &[SteerEntry],
    status: Option<u16>,
    events: &EventBus,
    session_id: &str,
) {
    if !entries.is_empty() {
        let ids: Vec<String> = entries.iter().map(|entry| entry.id.clone()).collect();
        match status {
            Some(status) if (200..300).contains(&status) => {
                queue.mark_delivered(&ids, "injected").await;
                for entry in entries {
                    events.publish(delivered_event(session_id, entry, "injected"));
                }
            }
            _ => queue.requeue(&ids).await,
        }
    }
    queue.end_request().await;
}

pub(crate) fn request_body_mut(root: &mut Value) -> &mut Value {
    if root.get("request").is_some_and(Value::is_object) {
        &mut root["request"]
    } else {
        root
    }
}

#[derive(Debug, Clone)]
pub struct ProxyCall {
    pub name: String,
    pub id: String,
    pub part: Value,
    pub args: Value,
}

fn extract_proxy_call(bytes: &Bytes) -> Option<ProxyCall> {
    let text = String::from_utf8_lossy(bytes);
    for payload in meter::payloads(&text) {
        if let Some(call) = proxy_call_in(&payload) {
            return Some(call);
        }
    }
    None
}

fn proxy_call_in(payload: &Value) -> Option<ProxyCall> {
    if let Some(call) = extract_proxy_call_from_payload(payload) {
        return Some(call);
    }
    let candidates = payload
        .get("response")
        .and_then(|response| response.get("candidates"))
        .or_else(|| payload.get("candidates"))
        .and_then(Value::as_array)?;
    for candidate in candidates {
        let Some(parts) = candidate
            .get("content")
            .and_then(|content| content.get("parts"))
            .and_then(Value::as_array)
        else {
            continue;
        };
        for part in parts {
            if let Some(call) = proxy_call_from_part(part) {
                return Some(call);
            }
        }
    }
    None
}

fn proxy_call_from_part(part: &Value) -> Option<ProxyCall> {
    let call = part.get("functionCall")?;
    let name = call.get("name").and_then(Value::as_str).unwrap_or_default();
    if !emberloop_core::toolset::is_proxy(name) {
        return None;
    }
    Some(ProxyCall {
        name: name.to_string(),
        id: call
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("call_1")
            .to_string(),
        part: part.clone(),
        args: call_arguments(call),
    })
}

fn call_arguments(call: &Value) -> Value {
    if let Some(args) = call.get("args") {
        return args.clone();
    }
    if let Some(arguments) = call.get("arguments") {
        if let Some(text) = arguments.as_str() {
            return serde_json::from_str(text).unwrap_or_else(|_| json!({}));
        }
        return arguments.clone();
    }
    json!({})
}

fn hide_folded_summaries(runtime: &SessionRuntime, mut call: ProxyCall, text: &str) -> ProxyCall {
    if call.name != "compress" || !text.starts_with(marker::TOOL_OK) {
        return call;
    }
    let Ok(history) = runtime.history() else {
        return call;
    };
    let hidden = history.hide_stored_summaries(&call.args);
    if let Some(function) = call.part.get_mut("functionCall") {
        let sent_as_text = function.get("arguments").is_some_and(Value::is_string);
        if sent_as_text {
            function["arguments"] = Value::String(hidden.to_string());
        } else if function.get("arguments").is_some() {
            function["arguments"] = hidden.clone();
        } else {
            function["args"] = hidden.clone();
        }
    }
    call.args = hidden;
    call
}

/// Run the tool and append its model+user pair to the request. Returns the
/// stored pair so the caller can persist it.
#[allow(clippy::too_many_arguments)]
fn run_proxy_tool(
    state: &ProxyState,
    session_id: &str,
    runtime: &SessionRuntime,
    wire: WireKind,
    request: &mut Value,
    call: ProxyCall,
    assistant: &[Value],
    settings: &Settings,
    window: usize,
    compress_guard: &mut CompressGuard,
) -> Result<(Vec<Value>, Option<String>), ProxyError> {
    let request = request_body_mut(request);
    let mut contents = extract_core_contents(wire, request).ok_or(ProxyError::NoContents)?;
    // Read before the tool runs: a `compress` in this call rewrites the contents it would be read from.
    let after = History::anchor(&contents);
    let text = execute_by_name(
        state,
        session_id,
        runtime,
        &mut contents,
        &call,
        settings,
        window,
        compress_guard,
    );
    let call = hide_folded_summaries(runtime, call, &text);
    let turns = proxy_turns(
        wire,
        assistant,
        &[(&call, text.as_str())],
        &turnkeys::splice_marker(&call.id),
    );
    contents.extend(turns.clone());
    write_core_contents(wire, request, &contents);
    Ok((turns, after))
}

#[derive(Default)]
struct CompressGuard {
    failures: usize,
    last_error: Option<String>,
}

impl CompressGuard {
    fn observe(&mut self, name: &str, result: Result<String, String>) -> Result<String, String> {
        if name != "compress" {
            return result;
        }
        match result {
            Ok(text) => {
                self.failures = 0;
                self.last_error = None;
                Ok(text)
            }
            Err(error) => {
                self.failures += 1;
                let repeated = self.last_error.as_deref() == Some(error.as_str());
                self.last_error = Some(error.clone());
                if repeated {
                    Err(format!(
                        "compress failed again ({}x) with the same error: {error}. Stop retrying these arguments and continue your task.",
                        self.failures
                    ))
                } else if self.failures >= 2 {
                    Err(format!(
                        "{error} (compress failed {}x this turn; stop calling compress and continue your task if ranges cannot fold)",
                        self.failures
                    ))
                } else {
                    Err(error)
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn execute_by_name(
    state: &ProxyState,
    session_id: &str,
    runtime: &SessionRuntime,
    contents: &mut Vec<Value>,
    call: &ProxyCall,
    settings: &Settings,
    window: usize,
    compress_guard: &mut CompressGuard,
) -> String {
    let result = compress_guard.observe(
        &call.name,
        execute_tool(runtime, contents, call, settings, window),
    );
    match result {
        Ok(text) => {
            if matches!(call.name.as_str(), "compress" | "decompress") {
                publish_compression_event(
                    &state.inner.events,
                    session_id,
                    runtime,
                    call,
                    &call.name,
                    &text,
                );
            }
            marker::tool_result(&call.name, &text)
        }
        Err(error) => {
            if call.name == "compress" {
                publish_compression_event(
                    &state.inner.events,
                    session_id,
                    runtime,
                    call,
                    "compress-refused",
                    &error,
                );
            }
            marker::tool_failure(&call.name, error)
        }
    }
}

fn publish_compression_event(
    events: &EventBus,
    session_id: &str,
    runtime: &SessionRuntime,
    call: &ProxyCall,
    action: &str,
    result_text: &str,
) {
    let status = runtime.history().ok().map(|history| history.status());
    events.publish(SessionEvent::new(
        session_id,
        0,
        EventKind::Compression,
        json!({
            "action": action,
            "args": call.args,
            "result": result_text,
            "activeBlocks": status.as_ref().map(|s| s.active_blocks).unwrap_or(0),
            "spilledTurns": status.as_ref().map(|s| s.spilled_turns).unwrap_or(0),
        }),
    ));
}

fn proxy_result_part(call: &ProxyCall, text: &str, marker: &str) -> Value {
    json!({
        "functionResponse": {
            "name": call.name,
            "id": call.id,
            "response": { "result": text, "splice": marker }
        }
    })
}

fn proxy_pair(call: &ProxyCall, text: &str, marker: &str) -> Vec<Value> {
    vec![
        json!({ "role": "model", "parts": [call.part.clone()] }),
        json!({ "role": "user", "parts": [proxy_result_part(call, text, marker)] }),
    ]
}

/// The turns a round of proxy calls adds to the request. Anthropic gets one model turn holding the
/// response's own blocks and one user turn with every result, as the Messages API requires; the
/// other wires get a model/user pair per call.
fn proxy_turns(
    wire: WireKind,
    assistant: &[Value],
    completed: &[(&ProxyCall, &str)],
    marker: &str,
) -> Vec<Value> {
    if wire != WireKind::Anthropic {
        return completed
            .iter()
            .flat_map(|(call, text)| proxy_pair(call, text, marker))
            .collect();
    }
    let calls: Vec<&ProxyCall> = completed.iter().map(|(call, _)| *call).collect();
    let results: Vec<Value> = completed
        .iter()
        .map(|(call, text)| proxy_result_part(call, text, marker))
        .collect();
    vec![
        anthropic_model_turn(assistant, &calls),
        json!({ "role": "user", "parts": results }),
    ]
}

fn store_proxy_splice(
    runtime: &SessionRuntime,
    turns: &[Value],
    after: Option<String>,
) -> Result<(), ProxyError> {
    let anchor = turns
        .iter()
        .filter_map(|turn| turn.get("parts")?.as_array())
        .flatten()
        .find_map(|part| part.get("functionResponse")?.get("id")?.as_str())
        .unwrap_or_default();
    runtime
        .history()?
        .record_pair(anchor, turns.to_vec(), after)
}

fn execute_tool(
    runtime: &SessionRuntime,
    contents: &mut Vec<Value>,
    call: &ProxyCall,
    settings: &Settings,
    window: usize,
) -> Result<String, String> {
    match call.name.as_str() {
        "compress" => {
            let calls = parse_compress_calls(&call.args)?;
            refuse_cache_costly_folds(contents, &calls)?;
            let folded = runtime.history().map_err(|error| error.to_string())?.fold(
                contents,
                calls,
                &compress_policy(settings),
            )?;
            // The next nudge must judge the folded history, not the usage from before the fold.
            runtime
                .last_input_tokens
                .store(0, std::sync::atomic::Ordering::Relaxed);
            runtime.emergency_truncated.store(false, Ordering::Relaxed);
            Ok(folded)
        }
        "decompress" => {
            let call = parse_decompress_call(&call.args)?;
            runtime
                .history()
                .map_err(|error| error.to_string())?
                .decompress(contents, call)
        }
        "search_context" => {
            let query = string_arg(&call.args, "query")?;
            let limit = call.args.get("limit").and_then(Value::as_u64).unwrap_or(5) as usize;
            let report = runtime
                .history()
                .map_err(|error| error.to_string())?
                .search(&query, limit)?;
            Ok(report.render())
        }
        "acp_status" => {
            let status = runtime
                .history()
                .map_err(|error| error.to_string())?
                .status();
            let template = runtime.pins.text(ACP_STATUS_REPORT).unwrap_or_default();
            acp_status_text(template, contents, window, &status, settings)
                .map_err(|error| error.to_string())
        }
        other => Err(format!("not a proxy tool: {other}")),
    }
}

fn acp_status_text(
    template: &str,
    contents: &[Value],
    window: usize,
    status: &crate::compressor::CompressorStatus,
    settings: &Settings,
) -> Result<String, PromptError> {
    let view = compressible_view(contents, settings.preserve_recent_messages as usize);
    format_acp_status(
        template,
        turns_tokens(contents),
        window,
        status.active_blocks,
        status.blocks,
        status.spilled_turns,
        status.tokens_compressed,
        status.restored_blocks,
        view.unoffered,
        &view.ranges,
    )
}

/// The `acp_status` report, filled into the Session's pinned `acp_status.report` template.
#[allow(clippy::too_many_arguments)]
fn format_acp_status(
    template: &str,
    tokens: u64,
    window: usize,
    active_blocks: usize,
    total_blocks: usize,
    stored_messages: usize,
    tokens_compressed: u64,
    restored: usize,
    unoffered: u64,
    ranges: &str,
) -> Result<String, PromptError> {
    let percent = if window == 0 {
        0
    } else {
        tokens.saturating_mul(100) / u64::try_from(window).unwrap_or(u64::MAX)
    };
    let vars = PromptVars {
        status_tokens: kilo(tokens),
        status_window: kilo(u64::try_from(window).unwrap_or(u64::MAX)),
        status_percent: percent.to_string(),
        status_active: active_blocks.to_string(),
        status_total: total_blocks.to_string(),
        status_stored: stored_messages.to_string(),
        status_compressed: kilo(tokens_compressed),
        status_restored: restored.to_string(),
        status_unoffered: kilo(unoffered),
        status_ranges: ranges.to_string(),
        ..PromptVars::default()
    };
    render_text(ACP_STATUS_REPORT, template, &vars)
}

/// A fold rewrites the history from its first turn on, so the provider re-reads everything after
/// it uncached. A small fold early in a big history costs far more than it frees: refuse it.
fn refuse_cache_costly_folds(contents: &[Value], calls: &[CompressCall]) -> Result<(), String> {
    let Some(first) = calls.iter().map(|call| call.start).min() else {
        return Ok(());
    };
    let Some(tail) = contents.get(first..) else {
        return Ok(());
    };
    let after = turns_tokens(tail);
    let freed: u64 = calls
        .iter()
        .filter_map(|call| contents.get(call.start..call.end))
        .map(turns_tokens)
        .sum();
    if after > 20_000 && freed * 4 < after {
        return Err(format!(
            "fold frees about {freed} tokens but rewrites {after}: the provider cache restarts at turn {first}. Fold a bigger or later range (the nudge lists them), or do not fold yet"
        ));
    }
    Ok(())
}

fn parse_compress_calls(args: &Value) -> Result<Vec<CompressCall>, String> {
    if args.as_object().is_some_and(serde_json::Map::is_empty) {
        return Err(
            "compress arguments were empty (the upstream stream may have been cut); re-issue compress with ranges"
                .into(),
        );
    }
    let calls = match args.get("ranges") {
        None => vec![parse_compress_range(args)?],
        Some(ranges) => {
            let ranges = ranges
                .as_array()
                .ok_or_else(|| "ranges must be an array".to_string())?;
            if ranges.is_empty() {
                return Err("ranges must not be empty".into());
            }
            ranges
                .iter()
                .enumerate()
                .map(|(index, range)| {
                    parse_compress_range(range)
                        .map_err(|error| format!("range {}: {error}", index + 1))
                })
                .collect::<Result<Vec<_>, _>>()?
        }
    };
    let total_turns: usize = calls.iter().map(|c| c.end.saturating_sub(c.start)).sum();
    let total_summary_len: usize = calls.iter().map(|c| c.summary.trim().len()).sum();
    // A tiny summary over a big range loses the work; the model then re-reads.
    if total_turns > 6 && total_summary_len < 300 {
        return Err(format!(
            "summary too short for {total_turns} turns: write at least 300 characters with paths, commands, decisions and open items"
        ));
    }
    Ok(calls)
}

fn parse_compress_range(args: &Value) -> Result<CompressCall, String> {
    let (start, end) = (number_arg(args, "start")?, number_arg(args, "end")?);
    let summary = string_arg(args, "summary")?;
    Ok(CompressCall {
        start,
        end,
        summary,
        topic: args
            .get("topic")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

fn parse_decompress_call(args: &Value) -> Result<DecompressCall, String> {
    Ok(DecompressCall {
        block_id: string_arg(args, "blockId")?,
        to_file: args
            .get("toFile")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

fn string_arg(args: &Value, key: &str) -> Result<String, String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("{key} must be a string"))
}

fn number_arg(args: &Value, key: &str) -> Result<usize, String> {
    args.get(key)
        .and_then(Value::as_u64)
        .map(|value| value as usize)
        .ok_or_else(|| format!("{key} must be a non-negative integer"))
}

/// The shared upstream client. A keepalive plus a short idle timeout keeps a pooled connection
/// through a provider's quiet gap without pinning a dead one.
fn upstream_client() -> reqwest::Client {
    let builder = reqwest::Client::builder()
        .tcp_keepalive(Some(Duration::from_secs(10)))
        .pool_idle_timeout(Some(Duration::from_secs(20)));
    #[cfg(any(target_os = "linux", target_os = "android", target_os = "fuchsia"))]
    let builder = builder.tcp_user_timeout(Some(UPSTREAM_TCP_USER_TIMEOUT));
    builder.build().unwrap_or_else(|error| {
        tracing::warn!(%error, "upstream client keepalives rejected; using defaults");
        reqwest::Client::new()
    })
}

/// The wait between two sends of a retried request: product behaviour, zero in tests.
#[allow(clippy::disallowed_methods)]
async fn backoff(wait: Duration) {
    if !wait.is_zero() {
        tokio::time::sleep(wait).await;
    }
}

/// Sends one generation request, trying again after a connect failure or a gateway status
/// (502/503/504): nothing has reached the harness yet, so a retry is invisible to it.
async fn send_stream(
    client: &reqwest::Client,
    url: &str,
    headers: &HeaderMap,
    body: &Value,
    config: &ProxyConfig,
) -> Result<reqwest::Response, ProxyError> {
    let bytes = serde_json::to_vec(body)?;
    let encoding = headers
        .get(header::CONTENT_ENCODING)
        .and_then(|value| value.to_str().ok());
    let bytes = crate::encoding::encode(encoding, bytes)?;
    let mut attempt = 0;
    loop {
        let mut request = client.post(url);
        request = with_headers(request, headers);
        let request = request.header(header::CONTENT_TYPE, "application/json");
        let sent = timeout(config.round_timeout, request.body(bytes.clone()).send())
            .await
            .map_err(|_| ProxyError::Timeout)
            .and_then(|result| result.map_err(ProxyError::Upstream));
        let retryable = match &sent {
            Ok(response) => matches!(response.status().as_u16(), 502..=504),
            Err(ProxyError::Upstream(error)) => error.is_connect() || error.is_request(),
            Err(_) => false,
        };
        if !retryable || attempt >= SEND_RETRIES {
            return sent;
        }
        backoff(config.retry_backoff * 2u32.pow(attempt)).await;
        attempt += 1;
    }
}

async fn send_generation(
    client: &reqwest::Client,
    url: &str,
    headers: &HeaderMap,
    body: &Value,
    config: &ProxyConfig,
) -> Result<(StatusCode, Option<String>, Bytes), ProxyError> {
    let started = std::time::Instant::now();
    let mut attempt = 0;
    loop {
        match send_generation_once(client, url, headers, body, config).await {
            Err(error) if is_interrupted(&error) && attempt < SEND_RETRIES => {
                // The body broke before it ended, so nothing reached the harness yet.
                warn_upstream_drop(url, &error, started.elapsed(), true);
                backoff(config.retry_backoff * 2u32.pow(attempt)).await;
                attempt += 1;
            }
            Err(error) => {
                warn_upstream_drop(url, &error, started.elapsed(), false);
                return Err(error);
            }
            Ok(response) => return Ok(response),
        }
    }
}

async fn send_generation_once(
    client: &reqwest::Client,
    url: &str,
    headers: &HeaderMap,
    body: &Value,
    config: &ProxyConfig,
) -> Result<(StatusCode, Option<String>, Bytes), ProxyError> {
    let response = send_stream(client, url, headers, body, config).await?;
    let status = axum_status(response.status());
    let content_type = header_value(response.headers(), header::CONTENT_TYPE.as_str());
    let bytes = timeout(config.round_timeout, response.bytes())
        .await
        .map_err(|_| ProxyError::Timeout)??;
    Ok((status, content_type, bytes))
}

/// Reads a whole non-streamed body, replaying the request while the connection breaks before the
/// body ends: no byte has reached the harness yet, so the replay is invisible to it.
async fn read_body_with_replay(
    client: &reqwest::Client,
    config: &ProxyConfig,
    url: &str,
    headers: &HeaderMap,
    sent: &Value,
    mut response: reqwest::Response,
) -> Result<Bytes, ProxyError> {
    let started = std::time::Instant::now();
    let mut attempt = 0;
    loop {
        match response.bytes().await {
            Ok(bytes) => return Ok(bytes),
            Err(error) if is_truncated(&error) && attempt < SEND_RETRIES => {
                warn_upstream_drop(url, &ProxyError::Upstream(error), started.elapsed(), true);
                backoff(config.retry_backoff * 2u32.pow(attempt)).await;
                attempt += 1;
                response = send_stream(client, url, headers, sent, config).await?;
            }
            Err(error) => {
                let error = ProxyError::Upstream(error);
                warn_upstream_drop(url, &error, started.elapsed(), false);
                return Err(error);
            }
        }
    }
}

/// Copy the client headers onto a generation request, minus the ones the proxy
/// sets itself: `send_stream` owns `content-type` and a second copy makes
/// upstream answer `Unsupported content type`.
fn with_headers(
    mut request: reqwest::RequestBuilder,
    headers: &HeaderMap,
) -> reqwest::RequestBuilder {
    for (name, value) in headers {
        if is_hop_by_hop(name.as_str()) || *name == header::CONTENT_TYPE {
            continue;
        }
        request = request.header(name.as_str(), value.as_bytes());
    }
    request
}

async fn publish_usage(
    state: &ProxyState,
    session_id: &str,
    runtime: &SessionRuntime,
    bytes: &Bytes,
    wire: WireKind,
    request: &Value,
    duration_ms: Option<u64>,
) {
    let Some(usage) = meter::extract_usage(bytes) else {
        return;
    };
    runtime
        .last_input_tokens
        .store(usage.input_tokens, Ordering::Relaxed);
    publish_usage_event(
        state,
        session_id,
        usage,
        crate::context::ContextBreakdown::from_request(wire, request),
        duration_ms,
    )
    .await;
}

/// The meter reads the window from the live catalogue, so a refreshed window
/// reaches the UI with the next response instead of a stale model snapshot.
async fn publish_usage_event(
    state: &ProxyState,
    session_id: &str,
    usage: meter::Usage,
    breakdown: crate::context::ContextBreakdown,
    duration_ms: Option<u64>,
) {
    let window = state.context_window(session_id).await;
    let mut data = json!({
        "inputTokens": usage.input_tokens,
        "outputTokens": usage.output_tokens,
        "cachedTokens": usage.cached_tokens,
        "cacheCreationTokens": usage.cache_creation_tokens,
        "breakdown": breakdown
    });
    if let Some(window) = window {
        data["contextWindow"] = json!(window);
    }
    if let Some(ms) = duration_ms {
        data["durationMs"] = json!(ms);
    }
    state
        .inner
        .events
        .publish(SessionEvent::new(session_id, 0, EventKind::Usage, data));
}

fn publish_error(events: &EventBus, session_id: &str, message: String) {
    events.publish(SessionEvent::new(
        session_id,
        0,
        EventKind::Error,
        json!({ "message": message }),
    ));
}

fn upstream_url(base: &str, rest: &str, query: Option<&str>) -> String {
    let mut url = format!(
        "{}/{}",
        base.trim_end_matches('/'),
        rest.trim_start_matches('/')
    );
    if let Some(query) = query.filter(|query| !query.is_empty()) {
        url.push('?');
        url.push_str(query);
    }
    url
}

fn is_hop_by_hop(name: &str) -> bool {
    ["host", "content-length", "accept-encoding"]
        .iter()
        .any(|hop| name.eq_ignore_ascii_case(hop))
}

fn axum_status(status: reqwest::StatusCode) -> StatusCode {
    StatusCode::from_u16(status.as_u16()).unwrap_or(StatusCode::BAD_GATEWAY)
}

fn header_value(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}

fn response_with(status: StatusCode, content_type: Option<&str>, bytes: Bytes) -> Response<Body> {
    let mut builder = Response::builder().status(status);
    if let Some(content_type) = content_type {
        builder = builder.header(header::CONTENT_TYPE, content_type);
    }
    builder
        .body(Body::from(bytes))
        .unwrap_or_else(|_| Response::new(Body::empty()))
}

fn error_response(error: &ProxyError) -> Response<Body> {
    let status = match error {
        ProxyError::Token(_) | ProxyError::UnknownSession => StatusCode::UNAUTHORIZED,
        ProxyError::Json(_) | ProxyError::NoContents => StatusCode::BAD_REQUEST,
        ProxyError::BodyTooLarge | ProxyError::Encoding(crate::encoding::Error::TooLarge) => {
            StatusCode::PAYLOAD_TOO_LARGE
        }
        ProxyError::Encoding(_) => StatusCode::BAD_REQUEST,
        ProxyError::UnknownProvider(_) => StatusCode::NOT_FOUND,
        ProxyError::Prompt(_)
        | ProxyError::ToolRoundLimit
        | ProxyError::Timeout
        | ProxyError::Splice(_)
        | ProxyError::Compression(_)
        | ProxyError::Persona(_)
        | ProxyError::Lock => StatusCode::BAD_GATEWAY,
        ProxyError::Upstream(_) | ProxyError::UpstreamStatus(_) => StatusCode::BAD_GATEWAY,
    };
    response_with(
        status,
        Some("text/plain; charset=utf-8"),
        Bytes::from(error_text(error)),
    )
}

#[derive(Debug)]
struct CompletedCall {
    call: ProxyCall,
    text: String,
}

struct SseState {
    proxy: ProxyState,
    runtime: Arc<SessionRuntime>,
    session_id: String,
    wire: WireKind,
    /// Bare tool names this request's declared tools make unambiguous, per design D7.
    tool_aliases: HashMap<String, String>,
    declared_tools: HashSet<String>,
    url: String,
    headers: HeaderMap,
    request: Value,
    stream: Option<ByteStream>,
    pending: Vec<u8>,
    forward: VecDeque<Bytes>,
    rounds: usize,
    stream_retries: u32,
    /// Whether any byte of the current round went downstream; only a round that sent none retries.
    round_emitted: bool,
    done: bool,
    harness_call_id: Option<String>,
    completed: Vec<CompletedCall>,
    /// A Google reading waiting for the stream end; see `capture_usage`.
    held: Option<meter::Usage>,
    /// The usage last published for this stream, so a chunk and its events do not publish twice.
    published: Option<meter::Usage>,
    /// The signature of the step being streamed: the model signs its first call.
    step_signature: Option<Value>,
    stream_calls: Vec<StreamCall>,
    stream_events: Vec<Bytes>,
    stream_finish: Vec<Bytes>,
    proxy_round: bool,
    /// The response's content blocks as streamed, kept for an Anthropic follow-up.
    anthropic: AnthropicBlocks,
    settings: Settings,
    window: usize,
    compress_guard: CompressGuard,
    call_started: std::time::Instant,
    last_chunk: std::time::Instant,
    forwarded: usize,
}

#[derive(Debug, Default)]
struct StreamCall {
    index: usize,
    id: String,
    name: String,
    args: String,
}

impl SseState {
    #[allow(clippy::too_many_arguments)]
    fn new(
        proxy: ProxyState,
        runtime: Arc<SessionRuntime>,
        session_id: String,
        wire: WireKind,
        url: String,
        headers: HeaderMap,
        request: Value,
        response: reqwest::Response,
        settings: Settings,
        window: usize,
        call_started: std::time::Instant,
    ) -> Self {
        let tool_aliases = crate::wire::tool_aliases(&request);
        let declared_tools: HashSet<String> = crate::wire::declared_tool_names(&request)
            .into_iter()
            .map(str::to_string)
            .collect();
        Self {
            proxy,
            runtime,
            session_id,
            wire,
            url,
            headers,
            request,
            tool_aliases,
            stream: Some(response.bytes_stream().boxed()),
            declared_tools,
            pending: Vec::new(),
            forward: VecDeque::new(),
            rounds: 1,
            stream_retries: 0,
            round_emitted: false,
            done: false,
            harness_call_id: None,
            completed: Vec::new(),
            published: None,
            held: None,
            step_signature: None,
            stream_calls: Vec::new(),
            stream_events: Vec::new(),
            stream_finish: Vec::new(),
            proxy_round: false,
            anthropic: AnthropicBlocks::default(),
            settings,
            window,
            compress_guard: CompressGuard::default(),
            call_started,
            last_chunk: call_started,
            forwarded: 0,
        }
    }

    /// Publish usage as soon as its bytes arrive: a harness may stop reading the stream
    /// right after the answer, and then a publish deferred to the stream end never runs.
    /// Google streams repeat usage per chunk and an early reading lacks the cache fields, so
    /// there the newest reading is held and published once at the stream end.
    async fn capture_usage(&mut self, bytes: &[u8]) {
        let Some(usage) = meter::extract_usage(bytes) else {
            return;
        };
        if self.published.is_some_and(|last| last.same_context(&usage)) {
            return;
        }
        self.published = Some(usage);
        self.runtime
            .last_input_tokens
            .store(usage.input_tokens, Ordering::Relaxed);
        self.held = Some(usage);
        if self.wire != WireKind::Google {
            self.flush_usage().await;
        }
    }

    async fn flush_usage(&mut self) {
        let Some(usage) = self.held.take() else {
            return;
        };
        publish_usage_event(
            &self.proxy,
            &self.session_id,
            usage,
            crate::context::ContextBreakdown::from_request(
                self.wire,
                &outgoing_body(&self.runtime, self.wire, &self.request),
            ),
            Some(self.call_started.elapsed().as_millis() as u64),
        )
        .await;
    }

    /// Opens the stream for the round's current request body, after `send_stream` retried a
    /// connect failure or a gateway status.
    async fn reopen_stream(&mut self) -> Result<(), ProxyError> {
        let sent = outgoing_body(&self.runtime, self.wire, &self.request);
        self.call_started = std::time::Instant::now();
        self.last_chunk = self.call_started;
        let response = send_stream(
            &self.proxy.inner.client,
            &self.url,
            &self.headers,
            &sent,
            &self.proxy.inner.config,
        )
        .await?;
        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            let body: String = body.chars().take(500).collect();
            return Err(ProxyError::UpstreamStatus(format!("{status}: {body}")));
        }
        self.stream = Some(response.bytes_stream().boxed());
        Ok(())
    }

    async fn follow_up(&mut self) -> Result<(), ProxyError> {
        self.reopen_stream().await?;
        self.published = None;
        self.step_signature = None;
        self.proxy_round = false;
        self.anthropic = AnthropicBlocks::default();
        self.stream_calls.clear();
        self.stream_retries = 0;
        self.round_emitted = false;
        self.rounds += 1;
        Ok(())
    }

    /// Re-sends the round whose body dropped before any of it reached the harness, clearing the
    /// lost attempt's parser state so the retry reads as the round's first send.
    async fn retry_round(&mut self) -> Result<(), ProxyError> {
        self.reopen_stream().await?;
        self.pending.clear();
        self.forward.clear();
        self.completed.clear();
        self.stream_calls.clear();
        self.stream_events.clear();
        self.stream_finish.clear();
        self.anthropic = AnthropicBlocks::default();
        self.step_signature = None;
        self.proxy_round = false;
        self.round_emitted = false;
        Ok(())
    }

    /// Hides a dropped connection when nothing of the round reached the harness yet: returns the
    /// error only when the stream must end instead.
    async fn retry_after_drop(&mut self, error: ProxyError) -> Option<ProxyError> {
        let replay = is_interrupted(&error)
            && !self.round_emitted
            && self.completed.is_empty()
            && self.stream_retries < SEND_RETRIES;
        self.log_drop(&error, replay);
        if !replay {
            return Some(error);
        }
        let wait = self.proxy.inner.config.retry_backoff * 2u32.pow(self.stream_retries);
        self.stream_retries += 1;
        backoff(wait).await;
        self.retry_round().await.err()
    }

    /// reqwest's own text for a dropped body is "error decoding response body", which names no
    /// cause: the log carries the chain, the host, how long the round ran and stayed silent, how
    /// much the harness already saw and whether the proxy replays instead of ending the stream.
    fn log_drop(&self, error: &ProxyError, replay: bool) {
        let kind = if chain_has_timeout(error) {
            "timeout"
        } else {
            "upstream"
        };
        let elapsed_ms = self.call_started.elapsed().as_millis() as u64;
        let silent_ms = self.last_chunk.elapsed().as_millis() as u64;
        tracing::warn!(
            session_id = %self.session_id,
            host = %upstream_host(&self.url),
            wire = ?self.wire,
            kind,
            round = self.rounds,
            elapsed_ms,
            silent_ms,
            forwarded = self.forwarded,
            emitted = self.round_emitted,
            retries = self.stream_retries,
            replay,
            chain = %error_chain(error),
            "upstream stream dropped"
        );
    }

    fn finish_round(&mut self) -> Result<(), ProxyError> {
        if self.completed.is_empty() {
            self.done = true;
            return Ok(());
        }
        let first_id = self.completed[0].call.id.clone();
        let marker = turnkeys::splice_marker(&first_id);
        let calls: Vec<(&ProxyCall, &str)> = self
            .completed
            .iter()
            .map(|completed| (&completed.call, completed.text.as_str()))
            .collect();
        let turns = proxy_turns(self.wire, &self.anthropic.content(), &calls, &marker);

        if let Some(anchor) = self.harness_call_id.clone() {
            self.runtime.history()?.record_pair(&anchor, turns, None)?;
            self.done = true;
            return Ok(());
        }

        let anchor = self
            .completed
            .first()
            .map(|completed| completed.call.id.clone())
            .unwrap_or_default();
        let req_body = request_body_mut(&mut self.request);
        let contents = extract_core_contents(self.wire, req_body);
        let after = contents.as_deref().and_then(History::anchor);
        self.runtime
            .history()?
            .record_pair(&anchor, turns.clone(), after)?;
        if let Some(mut contents) = contents {
            contents.extend(turns);
            write_core_contents(self.wire, req_body, &contents);
        }
        if self.rounds >= MAX_TOOL_ROUNDS {
            return Err(ProxyError::ToolRoundLimit);
        }
        self.completed.clear();
        Ok(())
    }

    async fn process_event(&mut self, event: &[u8]) -> Result<Option<Bytes>, ProxyError> {
        let mut raw = delimited(event);
        let text = String::from_utf8_lossy(event);
        let Some(data) = sse_data(&text) else {
            return Ok(Some(raw));
        };
        let Ok(mut payload) = serde_json::from_str::<Value>(&data) else {
            return Ok((!self.proxy_round || data.trim() != "[DONE]").then_some(raw));
        };
        if crate::wire::rewrite_response_tool_names(self.wire, &mut payload, &self.tool_aliases) {
            raw = replace_sse_data(event, &payload)?;
        }
        if tracing::enabled!(tracing::Level::DEBUG) {
            crate::wire::note_unknown_tool_names(
                self.wire,
                &mut payload,
                &self.declared_tools,
                &self.tool_aliases,
            );
        }
        if self.wire == WireKind::Anthropic {
            self.anthropic.observe(&payload);
        }
        self.capture_usage(event).await;
        if !self.proxy_round && self.wire != WireKind::Google {
            if let Some(text) = meter::thinking_delta(&payload) {
                self.proxy.inner.events.publish(SessionEvent::new(
                    &self.session_id,
                    0,
                    EventKind::ThinkingChunk,
                    json!({ "text": text }),
                ));
            }
        }
        if self.proxy_round && is_stream_end(&payload) {
            return Ok(None);
        }
        if self.pi_stream_event(&mut payload, raw.clone())?.is_some() {
            return Ok(None);
        }
        let outcome = rewrite_payload(&mut payload, self)?;
        if !outcome.changed {
            return Ok(Some(raw));
        }
        if outcome.empty {
            return Ok(None);
        }
        let body = serde_json::to_vec(&payload).map_err(ProxyError::Json)?;
        Ok(Some(Bytes::from(format!(
            "data: {}\n\n",
            String::from_utf8_lossy(&body)
        ))))
    }

    /// A pi wire's fragmented tool call: buffer it, then run a proxy tool and
    /// follow up, or hand the exact same events to the harness.
    fn pi_stream_event(
        &mut self,
        payload: &mut Value,
        raw: Bytes,
    ) -> Result<Option<RewriteOutcome>, ProxyError> {
        match self.wire {
            WireKind::OpenAiChat => self.openai_stream_event(payload, raw),
            WireKind::Anthropic => self.anthropic_stream_event(payload, raw),
            WireKind::OpenAiResponses => self.responses_stream_event(payload, raw),
            WireKind::Google => Ok(None),
        }
    }

    fn openai_stream_event(
        &mut self,
        payload: &mut Value,
        raw: Bytes,
    ) -> Result<Option<RewriteOutcome>, ProxyError> {
        let (saw_tool, finished) = collect_openai_calls(payload, &mut self.stream_calls);
        if !saw_tool && !(finished && !self.stream_calls.is_empty()) {
            return Ok(None);
        }
        if saw_tool && !finished {
            self.stream_events.push(raw);
        } else {
            self.stream_finish.push(raw);
        }
        if finished {
            self.decide_stream_calls()?;
        }
        Ok(Some(RewriteOutcome {
            changed: true,
            empty: true,
        }))
    }

    fn anthropic_stream_event(
        &mut self,
        payload: &mut Value,
        raw: Bytes,
    ) -> Result<Option<RewriteOutcome>, ProxyError> {
        let kind = payload.get("type").and_then(Value::as_str).unwrap_or("");
        match kind {
            "content_block_start" => {
                if payload
                    .pointer("/content_block/type")
                    .and_then(Value::as_str)
                    != Some("tool_use")
                {
                    return Ok(None);
                }
                push_stream_call(payload, &mut self.stream_calls, false);
                self.stream_events.push(raw);
                Ok(Some(suppressed_outcome()))
            }
            "content_block_delta" => {
                if payload.pointer("/delta/type").and_then(Value::as_str)
                    != Some("input_json_delta")
                {
                    return Ok(None);
                }
                push_stream_call(payload, &mut self.stream_calls, true);
                self.stream_events.push(raw);
                Ok(Some(suppressed_outcome()))
            }
            "content_block_stop" => {
                let index = stream_index(payload);
                if !self.stream_calls.iter().any(|call| call.index == index) {
                    return Ok(None);
                }
                self.stream_events.push(raw);
                Ok(Some(suppressed_outcome()))
            }
            "message_delta" => {
                if self.stream_calls.is_empty() {
                    return Ok(None);
                }
                self.stream_finish.push(raw);
                Ok(Some(suppressed_outcome()))
            }
            "message_stop" => {
                if self.stream_calls.is_empty() {
                    return Ok(None);
                }
                self.stream_finish.push(raw);
                self.decide_stream_calls()?;
                Ok(Some(suppressed_outcome()))
            }
            _ => Ok(None),
        }
    }

    fn responses_stream_event(
        &mut self,
        payload: &mut Value,
        raw: Bytes,
    ) -> Result<Option<RewriteOutcome>, ProxyError> {
        let kind = payload.get("type").and_then(Value::as_str).unwrap_or("");
        match kind {
            "response.output_item.added" => {
                if payload.pointer("/item/type").and_then(Value::as_str) != Some("function_call") {
                    return Ok(None);
                }
                push_responses_call(payload, &mut self.stream_calls, false);
                self.stream_events.push(raw);
                Ok(Some(suppressed_outcome()))
            }
            "response.function_call_arguments.delta" => {
                push_responses_call(payload, &mut self.stream_calls, true);
                self.stream_events.push(raw);
                Ok(Some(suppressed_outcome()))
            }
            "response.output_item.done" => {
                if payload.pointer("/item/type").and_then(Value::as_str) != Some("function_call") {
                    return Ok(None);
                }
                self.stream_events.push(raw);
                Ok(Some(suppressed_outcome()))
            }
            "response.completed" => {
                if self.stream_calls.is_empty() {
                    return Ok(None);
                }
                self.stream_finish.push(raw);
                self.decide_stream_calls()?;
                Ok(Some(suppressed_outcome()))
            }
            _ => Ok(None),
        }
    }

    fn decide_stream_calls(&mut self) -> Result<(), ProxyError> {
        if self.stream_calls.is_empty() {
            return Ok(());
        }
        let proxy = self
            .stream_calls
            .iter()
            .any(|call| emberloop_core::toolset::is_proxy(&call.name));
        // A nameless fragment is no harness call: there is nothing the harness could run, and a
        // gateway sometimes streams an empty entry beside the real call. Treating it as one handed
        // the whole stream, proxy calls included, to the harness, which answered "Tool not found".
        let harness = self
            .stream_calls
            .iter()
            .any(|call| !call.name.is_empty() && !emberloop_core::toolset::is_proxy(&call.name));
        if !proxy || harness {
            self.forward.extend(self.stream_events.drain(..));
            self.forward.extend(self.stream_finish.drain(..));
            self.stream_calls.clear();
            return Ok(());
        }
        for call in std::mem::take(&mut self.stream_calls) {
            self.record_call(proxy_call(call));
        }
        self.stream_events.clear();
        self.stream_finish.clear();
        self.proxy_round = true;
        Ok(())
    }

    fn record_call(&mut self, call: ProxyCall) {
        let req_body = request_body_mut(&mut self.request);
        let Some(mut contents) = extract_core_contents(self.wire, req_body) else {
            return;
        };
        let text = execute_by_name(
            &self.proxy,
            &self.session_id,
            &self.runtime,
            &mut contents,
            &call,
            &self.settings,
            self.window,
            &mut self.compress_guard,
        );
        write_core_contents(self.wire, req_body, &contents);
        let call = hide_folded_summaries(&self.runtime, call, &text);
        self.completed.push(CompletedCall { call, text });
    }
}

fn suppressed_outcome() -> RewriteOutcome {
    RewriteOutcome {
        changed: true,
        empty: true,
    }
}

fn is_stream_end(payload: &Value) -> bool {
    matches!(
        payload.get("type").and_then(Value::as_str),
        Some("message_stop" | "response.completed")
    )
}

fn stream_index(payload: &Value) -> usize {
    payload
        .get("index")
        .or_else(|| payload.get("output_index"))
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize
}

fn stream_call_mut(calls: &mut Vec<StreamCall>, index: usize) -> &mut StreamCall {
    if let Some(position) = calls.iter().position(|call| call.index == index) {
        return &mut calls[position];
    }
    let position = calls.len();
    calls.push(StreamCall {
        index,
        ..StreamCall::default()
    });
    &mut calls[position]
}

fn arguments_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(value) if !value.is_null() => value.to_string(),
        _ => String::new(),
    }
}

fn collect_openai_calls(payload: &mut Value, calls: &mut Vec<StreamCall>) -> (bool, bool) {
    let mut saw_tool = false;
    let mut finished = false;
    let Some(choices) = payload.get_mut("choices").and_then(Value::as_array_mut) else {
        return (false, false);
    };
    for choice in choices {
        if let Some(delta) = choice.get_mut("delta").and_then(Value::as_object_mut) {
            if let Some(Value::Array(items)) = delta.remove("tool_calls") {
                saw_tool = true;
                for item in items {
                    collect_openai_call(&item, calls);
                }
            }
        }
        if choice
            .get("finish_reason")
            .is_some_and(|value| !value.is_null())
        {
            finished = true;
        }
    }
    (saw_tool, finished)
}

fn collect_openai_call(item: &Value, calls: &mut Vec<StreamCall>) {
    let index = item
        .get("index")
        .and_then(Value::as_u64)
        .unwrap_or(calls.len() as u64) as usize;
    let call = stream_call_mut(calls, index);
    if let Some(id) = item
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
    {
        call.id = id.to_string();
    }
    let Some(function) = item.get("function") else {
        return;
    };
    if let Some(name) = function
        .get("name")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
    {
        call.name = name.to_string();
    }
    call.args
        .push_str(&arguments_text(function.get("arguments")));
}

fn push_stream_call(payload: &Value, calls: &mut Vec<StreamCall>, append_args: bool) {
    let block = payload.get("content_block");
    let index = stream_index(payload);
    let call = stream_call_mut(calls, index);
    if let Some(id) = block
        .and_then(|block| block.get("id"))
        .and_then(Value::as_str)
    {
        call.id = id.to_string();
    }
    if let Some(name) = block
        .and_then(|block| block.get("name"))
        .and_then(Value::as_str)
    {
        call.name = name.to_string();
    }
    if append_args {
        let fragment = arguments_text(payload.get("delta").and_then(|d| d.get("partial_json")));
        if call.args == "{}" {
            call.args.clear();
        }
        call.args.push_str(&fragment);
    } else if let Some(input) = block.and_then(|block| block.get("input")) {
        if !input.as_object().is_some_and(serde_json::Map::is_empty) {
            call.args = arguments_text(Some(input));
        }
    }
}

fn push_responses_call(payload: &Value, calls: &mut Vec<StreamCall>, append_args: bool) {
    let index = stream_index(payload);
    let call = stream_call_mut(calls, index);
    if let Some(item) = payload.get("item") {
        if let Some(id) = item.get("call_id").and_then(Value::as_str) {
            call.id = id.to_string();
        }
        if let Some(name) = item.get("name").and_then(Value::as_str) {
            call.name = name.to_string();
        }
        if !append_args {
            call.args = arguments_text(item.get("arguments"));
        }
    }
    if append_args {
        call.args.push_str(&arguments_text(payload.get("delta")));
    }
}

fn proxy_call(call: StreamCall) -> ProxyCall {
    let args = serde_json::from_str(&call.args).unwrap_or_else(|_| json!({}));
    let part = json!({
        "functionCall": {
            "id": call.id,
            "name": call.name,
            "args": args
        }
    });
    ProxyCall {
        name: call.name,
        id: call.id,
        part,
        args,
    }
}
struct RewriteOutcome {
    changed: bool,
    empty: bool,
}

/// Remove every proxy call from one SSE payload. A remaining non-proxy call is
/// a harness call, so this turn ends after the proxy calls are recorded.
fn rewrite_payload(
    payload: &mut Value,
    state: &mut SseState,
) -> Result<RewriteOutcome, ProxyError> {
    let Some(candidates) = candidates_mut(payload) else {
        return Ok(RewriteOutcome {
            changed: false,
            empty: false,
        });
    };
    let mut changed = false;
    let mut empty = true;
    let mut calls = Vec::new();
    let mut harness_id = None;
    for candidate in candidates.iter_mut() {
        let Some(parts) = candidate
            .get_mut("content")
            .and_then(|content| content.get_mut("parts"))
            .and_then(Value::as_array_mut)
        else {
            continue;
        };
        let mut kept = Vec::with_capacity(parts.len());
        let mut swallowed_signature = None;
        for mut part in parts.drain(..) {
            remember_or_apply_step_signature(&mut part, &mut state.step_signature);
            if let Some(call) = proxy_call_from_part(&part) {
                swallowed_signature =
                    swallowed_signature.or_else(|| part.get(turnkeys::THOUGHT_SIGNATURE).cloned());
                calls.push(call);
                changed = true;
                continue;
            }
            if harness_id.is_none() {
                harness_id = function_call_id(&part);
            }
            kept.push(part);
        }
        hand_over_signature(&mut kept, swallowed_signature);
        *parts = kept;
        if !parts.is_empty() {
            empty = false;
        }
    }
    if let Some(harness_id) = harness_id {
        state.harness_call_id = Some(harness_id);
    }
    for call in calls {
        state.record_call(call);
    }
    Ok(RewriteOutcome { changed, empty })
}

/// A signed part sets the step's signature; a swallowed call without one
/// takes it, because the store replays that call as a turn of its own.
fn remember_or_apply_step_signature(part: &mut Value, step_signature: &mut Option<Value>) {
    if let Some(signature) = part.get(turnkeys::THOUGHT_SIGNATURE) {
        *step_signature = Some(signature.clone());
        return;
    }
    if proxy_call_from_part(part).is_some() {
        if let Some(signature) = step_signature.clone() {
            part[turnkeys::THOUGHT_SIGNATURE] = signature;
        }
    }
}

/// The model signs the first call of a step. If the proxy swallowed that call,
/// the first kept function call inherits the signature.
fn hand_over_signature(kept: &mut [Value], signature: Option<Value>) {
    let Some(signature) = signature else {
        return;
    };
    let first_call = kept
        .iter_mut()
        .find(|part| part.get("functionCall").is_some());
    if let Some(part) = first_call {
        if part.get(turnkeys::THOUGHT_SIGNATURE).is_none() {
            part[turnkeys::THOUGHT_SIGNATURE] = signature;
        }
    }
}

fn candidates_mut(payload: &mut Value) -> Option<&mut Vec<Value>> {
    let nested = payload
        .get("response")
        .and_then(|response| response.get("candidates"))
        .is_some();
    if nested {
        return payload
            .get_mut("response")
            .and_then(|response| response.get_mut("candidates"))
            .and_then(Value::as_array_mut);
    }
    payload.get_mut("candidates").and_then(Value::as_array_mut)
}
fn function_call_id(part: &Value) -> Option<String> {
    part.get("functionCall")
        .filter(|call| {
            call.get("name")
                .and_then(Value::as_str)
                .is_some_and(|name| !emberloop_core::toolset::is_proxy(name))
        })
        .and_then(|call| call.get("id"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn sse_data(text: &str) -> Option<String> {
    let mut data = Vec::new();
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("data:") {
            data.push(value.trim_start());
        }
    }
    if data.is_empty() {
        None
    } else {
        Some(data.join("\n"))
    }
}

fn streaming_response(state: SseState) -> Response<Body> {
    let body = Body::from_stream(futures::stream::unfold(state, next_chunk));
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/event-stream")
        .body(body)
        .unwrap_or_else(|_| Response::new(Body::empty()))
}

async fn next_chunk(mut state: SseState) -> Option<(Result<Bytes, std::io::Error>, SseState)> {
    loop {
        if let Some(bytes) = state.forward.pop_front() {
            state.round_emitted = true;
            state.forwarded += bytes.len();
            return Some((Ok(bytes), state));
        }
        if state.done {
            return None;
        }
        if let Some(result) = next_buffered(&mut state).await {
            match result {
                Ok(Some(bytes)) => {
                    state.round_emitted = true;
                    state.forwarded += bytes.len();
                    return Some((Ok(bytes), state));
                }
                Ok(None) => continue,
                Err(error) => {
                    state.done = true;
                    return Some((Ok(error_event(&error)), state));
                }
            }
        }
        let polled = match state.stream.as_mut() {
            Some(stream) => timeout(state.proxy.inner.config.round_timeout, stream.next()).await,
            None => Ok(None),
        };
        match polled {
            Ok(Some(Ok(chunk))) => {
                state.capture_usage(&chunk).await;
                state.last_chunk = std::time::Instant::now();
                state.pending.extend_from_slice(&chunk);
            }
            Ok(Some(Err(error))) => {
                let error = ProxyError::Upstream(error);
                // Nothing of the lost attempt reached the harness, so a fresh send is invisible.
                let Some(error) = state.retry_after_drop(error).await else {
                    continue;
                };
                state.done = true;
                // The same wording the wire carries: the subagent supervisor classifies this
                // event, and an unprefixed decode error reads as a hard failure.
                publish_error(
                    &state.proxy.inner.events,
                    &state.session_id,
                    error_text(&error),
                );
                return Some((Ok(error_event(&error)), state));
            }
            Ok(None) => {
                state.stream = None;
                if !state.pending.is_empty() {
                    state.pending.extend_from_slice(b"\n\n");
                    continue;
                }
                state.flush_usage().await;
                if let Err(error) = state.finish_round() {
                    state.done = true;
                    let message = format!("{error}");
                    publish_error(
                        &state.proxy.inner.events,
                        &state.session_id,
                        message.clone(),
                    );
                    return Some((Ok(Bytes::from(sse_error(&message))), state));
                }
                if !state.done {
                    if let Err(error) = state.follow_up().await {
                        state.done = true;
                        let message = format!("{error}");
                        publish_error(
                            &state.proxy.inner.events,
                            &state.session_id,
                            message.clone(),
                        );
                        return Some((Ok(Bytes::from(sse_error(&message))), state));
                    }
                }
            }
            Err(_) => {
                state.done = true;
                let message = "upstream round timed out".to_string();
                publish_error(
                    &state.proxy.inner.events,
                    &state.session_id,
                    message.clone(),
                );
                return Some((Ok(Bytes::from(sse_error(&message))), state));
            }
        }
    }
}

fn delimited(event: &[u8]) -> Bytes {
    let mut bytes = Vec::with_capacity(event.len() + 2);
    bytes.extend_from_slice(event);
    bytes.extend_from_slice(b"\n\n");
    Bytes::from(bytes)
}

/// One SSE event with its `data:` payload replaced: every other line, and the delimiters, stay
/// byte-identical so `event:`, `id:` and `retry:` reach the harness as the provider sent them. A
/// multi-line `data:` field is joined by `sse_data`, so the payload lands once, on its first line.
fn replace_sse_data(event: &[u8], payload: &Value) -> Result<Bytes, ProxyError> {
    let text = String::from_utf8_lossy(event);
    let body = serde_json::to_string(payload).map_err(ProxyError::Json)?;
    let mut out = String::with_capacity(text.len() + body.len());
    let mut replaced = false;
    for line in text.split_inclusive('\n') {
        let content = line.strip_suffix('\n').unwrap_or(line);
        if content.starts_with("data:") {
            if !replaced {
                out.push_str("data: ");
                out.push_str(&body);
                if line.ends_with('\n') {
                    out.push('\n');
                }
                replaced = true;
            }
            continue;
        }
        out.push_str(line);
    }
    Ok(delimited(out.as_bytes()))
}

/// The next buffered event, processed; `Ok(None)` swallows it, `None` means
/// nothing complete is buffered.
async fn next_buffered(state: &mut SseState) -> Option<Result<Option<Bytes>, ProxyError>> {
    let event = take_event(&mut state.pending)?;
    Some(state.process_event(&event).await)
}

fn take_event(pending: &mut Vec<u8>) -> Option<Vec<u8>> {
    let (index, delimiter) = find_delimiter(pending)?;
    let event = pending[..index].to_vec();
    pending.drain(..index + delimiter);
    Some(event)
}

fn find_delimiter(pending: &[u8]) -> Option<(usize, usize)> {
    let mut index = 0;
    while index < pending.len() {
        if pending[index..].starts_with(b"\n\n") {
            return Some((index, 2));
        }
        if pending[index..].starts_with(b"\r\n\r\n") {
            return Some((index, 4));
        }
        index += 1;
    }
    None
}

fn sse_error(message: &str) -> String {
    format!("data: {}\n\n", json!({ "error": { "message": message } }))
}

/// A dropped connection mid-reply: nothing the provider answered can be trusted, and a harness
/// retry policy may try again.
fn is_interrupted(error: &ProxyError) -> bool {
    matches!(error, ProxyError::Upstream(err) if is_truncated(err))
}

fn is_truncated(error: &reqwest::Error) -> bool {
    error.is_decode() || error.is_body()
}

/// Decode and body failures say "stream was interrupted" so harness retry policies retry them.
fn error_text(error: &ProxyError) -> String {
    if is_interrupted(error) {
        format!("stream was interrupted: {error}")
    } else {
        error.to_string()
    }
}

fn error_event(error: &ProxyError) -> Bytes {
    Bytes::from(sse_error(&error_text(error)))
}

/// The whole source chain of an upstream error, outermost first: reqwest's `Display` stops at
/// "error decoding response body" and never names what the socket or the provider did.
fn error_chain(error: &(dyn std::error::Error + 'static)) -> String {
    let mut parts = vec![error.to_string()];
    let mut source = error.source();
    while let Some(next) = source {
        parts.push(next.to_string());
        source = next.source();
    }
    parts.join(": ")
}

/// Whether the chain names a timeout rather than a dropped connection: the two point at different
/// limits, so the log tells them apart.
fn chain_has_timeout(error: &(dyn std::error::Error + 'static)) -> bool {
    let mut current = Some(error);
    while let Some(error) = current {
        if error
            .downcast_ref::<std::io::Error>()
            .is_some_and(|error| error.kind() == std::io::ErrorKind::TimedOut)
        {
            return true;
        }
        current = error.source();
    }
    false
}

/// The upstream origin for a log line: no query and no credentials, so no key can reach the log.
fn upstream_host(url: &str) -> String {
    reqwest::Url::parse(url)
        .map(|url| url.origin().ascii_serialization())
        .unwrap_or_else(|_| "<unparsable>".into())
}

/// One warn line per dropped buffered body, which the harness never saw: whether the proxy replays
/// it or ends the request, the chain names the cause and the host stays free of keys.
fn warn_upstream_drop(url: &str, error: &ProxyError, elapsed: Duration, replay: bool) {
    let kind = if chain_has_timeout(error) {
        "timeout"
    } else {
        "upstream"
    };
    let elapsed_ms = elapsed.as_millis() as u64;
    tracing::warn!(
        host = %upstream_host(url),
        kind,
        elapsed_ms,
        replay,
        chain = %error_chain(error),
        "upstream body dropped"
    );
}

/// Numbers the rotating dump copies. Each Session counts its own writes, so `<NNN>` in
/// `<session>.<stage>.<NNN>.json` is that Session's write index even when other Sessions share
/// the directory.
fn next_dump_seq(session_id: &str) -> Option<u64> {
    use std::collections::BTreeMap;
    use std::sync::{Mutex, OnceLock};
    static SEQS: OnceLock<Mutex<BTreeMap<String, u64>>> = OnceLock::new();
    let seqs = SEQS.get_or_init(|| Mutex::new(BTreeMap::new()));
    let mut seqs = seqs.lock().ok()?;
    let next = seqs.entry(session_id.to_string()).or_insert(0);
    let seq = *next;
    *next += 1;
    Some(seq)
}

fn dump_request(session_id: &str, stage: &str, request: &Value) {
    let Some(dir) = std::env::var_os("EMBERLOOP_PROXY_DUMP") else {
        return;
    };
    dump_request_to(std::path::Path::new(&dir), session_id, stage, request);
}

fn dump_request_to(dir: &std::path::Path, session_id: &str, stage: &str, request: &Value) {
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let body = request.to_string();
    let _ = std::fs::write(dir.join(format!("{session_id}.{stage}.json")), &body);
    // A rotating copy per request: a fold that matched once and then stopped needs both bodies.
    let Some(seq) = next_dump_seq(session_id) else {
        return;
    };
    let _ = std::fs::write(
        dir.join(format!("{session_id}.{stage}.{seq:03}.json")),
        &body,
    );
    if seq % 20 == 19 && stage == "in" {
        prune_dumps(dir, session_id, seq);
    }
}

fn prune_dumps(dir: &std::path::Path, session_id: &str, seq: u64) {
    let cutoff = seq.saturating_sub(60);
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(rest) = name.strip_prefix(&format!("{session_id}.")) else {
            continue;
        };
        let Some(number) = rest.trim_end_matches(".json").rsplit('.').next() else {
            continue;
        };
        let Ok(number) = number.parse::<u64>() else {
            continue;
        };
        if number < cutoff {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod error_chain_tests {
    use super::*;

    /// The shape reqwest gives a dropped body: its `Display` names no cause at all.
    #[derive(Debug)]
    struct DecodeError(std::io::Error);

    impl std::fmt::Display for DecodeError {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("error decoding response body")
        }
    }

    impl std::error::Error for DecodeError {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(&self.0)
        }
    }

    fn timed_out() -> DecodeError {
        DecodeError(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "connection timed out",
        ))
    }

    #[test]
    fn the_chain_names_the_cause_the_display_hides() {
        assert_eq!(
            error_chain(&timed_out()),
            "error decoding response body: connection timed out"
        );
    }

    #[test]
    fn a_timeout_in_the_chain_is_told_apart_from_a_drop() {
        assert!(chain_has_timeout(&timed_out()));
        let dropped = DecodeError(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "unexpected EOF during chunk size line",
        ));
        assert!(!chain_has_timeout(&dropped));
    }

    #[test]
    fn the_logged_host_carries_no_key_and_no_query() {
        assert_eq!(
            upstream_host("https://user:secret@api.example.com/v1/messages?key=sk-live"),
            "https://api.example.com"
        );
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
