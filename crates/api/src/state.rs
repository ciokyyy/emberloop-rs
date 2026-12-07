use crate::driver::{NoopDriver, SessionDriver};
use crate::models::ModelCatalogue;
use crate::providers::ProviderLogin;
use emberloop_core::events::EventBus;
use emberloop_core::steer::SteerQueues;
use prompts::PromptStore;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use store::{DataRoot, EventLog, ProjectsStore, SessionsStore};
use tokio::sync::RwLock;
use tools::mcp_host::McpHost;
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Settings {
    pub title_generation: bool,
    pub title_model: String,
    pub spec_reviewer: FallbackLadder,
    pub standards_reviewer: FallbackLadder,
    pub subagent_tiers: SubagentTiers,
    /// A goldfish's per-tier ladders; an empty tier ladder inherits `subagent_tiers`.
    pub goldfish_tiers: SubagentTiers,
    pub default_model: String,
    pub proxy_compression: bool,
    pub ponytail_default_level: String,
    pub todo_reminders: bool,
    pub todo_reminders_max: u32,
    pub todo_auto_expand: bool,
    pub todo_hide_when_done: bool,
    /// Reference `compress.maxContextLimit`, a percent of the window.
    pub max_context_limit: u32,
    /// Reference `compress.minPressureBenefitTokens`; 0 means `max(5000, window / 100)`.
    pub min_pressure_benefit_tokens: u32,
    /// Reference `compress.emergencyThresholdPercent`.
    pub emergency_threshold_percent: u32,
    /// Reference `compress.preserveRecentMessages`.
    pub preserve_recent_messages: u32,
    /// Reference `compress.protectedTools`; results of these tools never fold.
    pub protected_tools: Vec<String>,
    /// Reference `compress.injectTool`.
    pub inject_tool: bool,
    /// Reference `compress.injectNudge`.
    pub inject_nudge: bool,
    /// Reference `compress.tiers.tier2Trigger`.
    pub tier2_trigger: u32,
    /// Reference `compress.tiers.tier3Trigger`.
    pub tier3_trigger: u32,
    /// Whether oversized tool output spills to `ctx:` handles and CCR replacement runs.
    pub ctx_spill_enabled: bool,
    /// Origin a browser reaches the daemon at; empty means unset.
    pub base_url: String,
    pub allowed_roots: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            title_generation: true,
            title_model: "openrouter/openrouter/free".into(),
            default_model: "gemini-3.8-flash".into(),
            spec_reviewer: FallbackLadder::default(),
            standards_reviewer: FallbackLadder::default(),
            subagent_tiers: SubagentTiers::default(),
            goldfish_tiers: SubagentTiers::empty(),
            proxy_compression: true,
            ponytail_default_level: "full".to_string(),
            todo_reminders: true,
            todo_reminders_max: 3,
            todo_auto_expand: true,
            todo_hide_when_done: true,
            max_context_limit: 20,
            min_pressure_benefit_tokens: 0,
            emergency_threshold_percent: 25,
            preserve_recent_messages: 4,
            protected_tools: Vec::new(),
            inject_tool: true,
            inject_nudge: true,
            tier2_trigger: 1000,
            tier3_trigger: 2000,
            ctx_spill_enabled: false,
            base_url: String::new(),
            allowed_roots: vec!["~/projects".into(), "/srv".into()],
        }
    }
}

/// Accepts only a bare http(s) origin; empty is the caller's "unset".
pub fn normalize_base_url(value: &str) -> Result<String, String> {
    let invalid = || "base_url must be an http(s) origin like https://host[:port]".to_string();
    let url = reqwest::Url::parse(value).map_err(|_| invalid())?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !matches!(url.path(), "" | "/")
    {
        return Err(invalid());
    }
    Ok(url.origin().ascii_serialization())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct ModelRung {
    pub model: String,
    pub reasoning_effort: Option<String>,
}

impl Default for ModelRung {
    fn default() -> Self {
        Self {
            model: "gemini-3.8-flash".into(),
            reasoning_effort: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(transparent)]
#[schema(value_type = Vec<ModelRung>)]
pub struct FallbackLadder(pub Vec<ModelRung>);

impl Default for FallbackLadder {
    fn default() -> Self {
        Self(vec![ModelRung::default()])
    }
}

impl FallbackLadder {
    pub fn single(model: impl Into<String>, reasoning_effort: Option<String>) -> Self {
        Self(vec![ModelRung {
            model: model.into(),
            reasoning_effort,
        }])
    }

    pub fn rungs(&self) -> &[ModelRung] {
        &self.0
    }

    pub fn primary(&self) -> Option<&ModelRung> {
        self.0.first()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl<'de> Deserialize<'de> for FallbackLadder {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Wire {
            Rungs(Vec<ModelRung>),
            Single(ModelRung),
        }
        match Wire::deserialize(deserializer)? {
            Wire::Rungs(rungs) => Ok(Self(rungs)),
            Wire::Single(rung) => Ok(Self(vec![rung])),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct SubagentTiers {
    pub smol: FallbackLadder,
    pub mid: FallbackLadder,
    pub top: FallbackLadder,
}

impl SubagentTiers {
    /// Every ladder empty: the owner (a goldfish) inherits `subagent_tiers` tier by tier.
    pub fn empty() -> Self {
        Self {
            smol: FallbackLadder(Vec::new()),
            mid: FallbackLadder(Vec::new()),
            top: FallbackLadder(Vec::new()),
        }
    }
}

/// `settings.json` at the data root: an update to the daemon keeps every choice.
pub fn save_settings(root: &Path, settings: &Settings) -> Result<(), String> {
    let file = settings_file(root);
    let body = serde_json::to_vec_pretty(settings).map_err(|error| error.to_string())?;
    let temp = file.with_extension("json.tmp");
    std::fs::write(&temp, body)
        .and_then(|()| std::fs::rename(&temp, &file))
        .map_err(|error| format!("cannot save {}: {error}", file.display()))
}

fn settings_file(root: &Path) -> PathBuf {
    root.join("settings.json")
}

/// A `settings.json` written by any daemon version: the keys it holds, merged over `Settings::default()`.
struct SettingsFile(serde_json::Value);

impl SettingsFile {
    fn read(path: &Path) -> Option<Self> {
        serde_json::from_slice(&std::fs::read(path).ok()?)
            .ok()
            .map(Self)
    }

    fn merged_into(self, defaults: &Settings) -> Option<Settings> {
        let mut merged = serde_json::to_value(defaults).ok()?;
        overlay(&mut merged, self.0);
        serde_json::from_value(merged).ok()
    }
}

/// Overlays `stored` on `base` key by key, so a retired key is dropped and a partial object keeps defaults.
fn overlay(base: &mut serde_json::Value, stored: serde_json::Value) {
    match (base, stored) {
        (serde_json::Value::Object(base), serde_json::Value::Object(stored)) => {
            for (key, value) in stored {
                if let Some(slot) = base.get_mut(&key) {
                    overlay(slot, value);
                }
            }
        }
        (base, stored) => *base = stored,
    }
}

fn load_settings(root: &Path) -> Settings {
    SettingsFile::read(&settings_file(root))
        .and_then(|file| file.merged_into(&Settings::default()))
        .unwrap_or_default()
}

#[derive(Clone)]
pub struct AppState {
    pub data_root: DataRoot,
    pub projects: ProjectsStore,
    pub sessions: SessionsStore,
    pub event_bus: Arc<EventBus>,
    pub prompts: Arc<PromptStore>,
    pub settings: Arc<RwLock<Settings>>,
    pub event_logs: Arc<RwLock<HashMap<String, EventLog>>>,
    /// Groq key file and transcription URL for `/api/transcribe`; `None` answers 409.
    pub groq: Option<(PathBuf, String)>,
    pub models: Arc<ModelCatalogue>,
    pub steers: SteerQueues,
    pub driver: Arc<dyn SessionDriver>,
    pub provider_login: Option<Arc<dyn ProviderLogin>>,
    /// The file Settings writes tool keys into; `None` disables that screen.
    pub tool_keys_file: Option<PathBuf>,
    pub config_root: Option<PathBuf>,
    /// The global skills root the skill pages read; `None` lists no global skills.
    pub global_skills: Option<PathBuf>,
    /// The daemon's external binary checker; `None` answers 503 on `/api/status/binaries`.
    pub binaries: Option<Arc<dyn crate::status::BinaryChecker>>,
    pub designs: Arc<crate::design::Designs>,
    /// Subagent supervision: runs, submit obligations, the ladder backoffs and the one watcher.
    pub supervisor: crate::supervision::Supervisor,
    /// Web Push: the VAPID keypair and the browsers that subscribed.
    pub push: Arc<crate::push::Push>,
    pub mcp_host: Arc<McpHost>,
}

impl AppState {
    pub fn new(
        data_root: DataRoot,
        projects: ProjectsStore,
        sessions: SessionsStore,
        event_bus: Arc<EventBus>,
    ) -> Self {
        let prompts = Arc::new(PromptStore::new(data_root.root().join("prompts")));
        Self::with_prompts(data_root, projects, sessions, event_bus, prompts)
    }

    pub fn with_prompts(
        data_root: DataRoot,
        projects: ProjectsStore,
        sessions: SessionsStore,
        event_bus: Arc<EventBus>,
        prompts: Arc<PromptStore>,
    ) -> Self {
        let models = Arc::new(ModelCatalogue::new(
            data_root.model_catalogue_file(),
            Vec::new(),
        ));
        let steers = SteerQueues::with_dir(data_root.sessions_dir());
        let settings = load_settings(data_root.root());
        let push = Arc::new(crate::push::Push::load(data_root.root()));
        let mcp_host = Arc::new(McpHost::new(
            None,
            data_root.root().to_path_buf(),
            data_root.root().to_path_buf(),
        ));
        Self {
            data_root,
            projects,
            sessions,
            event_bus,
            prompts,
            settings: Arc::new(RwLock::new(settings)),
            event_logs: Arc::new(RwLock::new(HashMap::new())),
            models,
            steers,
            driver: Arc::new(NoopDriver),
            provider_login: None,
            tool_keys_file: None,
            config_root: None,
            global_skills: None,
            binaries: None,
            groq: None,
            designs: Arc::new(crate::design::Designs::default()),
            supervisor: crate::supervision::Supervisor::new(),
            push,
            mcp_host,
        }
    }

    pub fn with_figcraft(mut self, config: PathBuf) -> Self {
        self.designs = Arc::new(crate::design::Designs::new(config));
        self
    }

    pub fn with_global_skills(mut self, root: impl Into<PathBuf>) -> Self {
        self.global_skills = Some(root.into());
        self
    }

    pub fn with_groq_keys(mut self, keys_file: impl Into<PathBuf>, url: impl Into<String>) -> Self {
        self.groq = Some((keys_file.into(), url.into()));
        self
    }

    pub fn with_tool_keys_file(mut self, tool_keys_file: impl Into<PathBuf>) -> Self {
        self.tool_keys_file = Some(tool_keys_file.into());
        self
    }

    pub fn with_config_root(mut self, config_root: impl Into<PathBuf>) -> Self {
        self.config_root = Some(config_root.into());
        self
    }

    pub fn with_driver(mut self, driver: Arc<dyn SessionDriver>) -> Self {
        self.driver = driver;
        self
    }

    pub fn with_steers(mut self, steers: SteerQueues) -> Self {
        self.steers = steers;
        self
    }

    pub fn with_provider_login(mut self, login: Arc<dyn ProviderLogin>) -> Self {
        self.provider_login = Some(login);
        self
    }

    pub fn with_models(mut self, models: Arc<ModelCatalogue>) -> Self {
        self.models = models;
        self
    }

    pub fn with_binaries(mut self, checker: Arc<dyn crate::status::BinaryChecker>) -> Self {
        self.binaries = Some(checker);
        self
    }

    pub fn with_supervisor(mut self, supervisor: crate::supervision::Supervisor) -> Self {
        self.supervisor = supervisor;
        self
    }

    pub fn with_mcp_host(mut self, mcp_host: Arc<McpHost>) -> Self {
        self.mcp_host = mcp_host;
        self
    }

    async fn is_archived_with_archive(&self, session_id: &str) -> bool {
        self.sessions
            .get(session_id)
            .await
            .is_some_and(|meta| meta.state == store::SessionState::Archived)
            && self.data_root.session_archive_file(session_id).exists()
    }

    async fn restore_archived(&self, session_id: &str) -> Result<(), std::io::Error> {
        store::archive::ArchivalSweeper::new(
            self.data_root.clone(),
            self.sessions.clone(),
            store::archive::ArchivalConfig::default(),
        )
        .restore_session(session_id)
        .await
        .map_err(|err| std::io::Error::other(err.to_string()))
    }

    pub async fn get_event_log(&self, session_id: &str) -> Result<EventLog, std::io::Error> {
        if !self.is_archived_with_archive(session_id).await {
            let map = self.event_logs.read().await;
            if let Some(log) = map.get(session_id) {
                return Ok(log.clone());
            }
        }
        let mut map = self.event_logs.write().await;
        if self.is_archived_with_archive(session_id).await {
            self.restore_archived(session_id).await?;
            map.remove(session_id);
        } else if let Some(log) = map.get(session_id) {
            return Ok(log.clone());
        }
        let path = self.data_root.session_events_dir(session_id);
        let log = EventLog::open(&path).await.map_err(|e| match e {
            store::event_log::EventLogError::Io(io_err) => io_err,
            store::event_log::EventLogError::Serde(s) => {
                std::io::Error::new(std::io::ErrorKind::InvalidData, s)
            }
        })?;
        map.insert(session_id.to_string(), log.clone());
        Ok(log)
    }
}
