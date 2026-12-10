#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]
pub mod catalogue;
use agent_client_protocol::v1::schema::McpServer;
use agent_client_protocol::AcpAgentConfig;
use async_trait::async_trait;
use emberloop_core::providers::{key_provider, KEY_PROVIDERS, OAUTH_PROVIDERS};
use harness::{Harness, HarnessError, HarnessSession, HarnessWiring};
use harness_acp::{start, AcpLaunch, AcpSession};
use std::collections::BTreeMap;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

const OPENCODE_GO: &str = "opencode-go";

pub struct PiHarness {
    bin: PathBuf,
    homes: PathBuf,
    keys: PathBuf,
    auth: Option<PathBuf>,
    extra: Option<PathBuf>,
}

impl PiHarness {
    pub fn new(
        bin: impl Into<PathBuf>,
        homes: impl Into<PathBuf>,
        keys_file: impl Into<PathBuf>,
    ) -> Self {
        Self {
            bin: bin.into(),
            homes: homes.into(),
            keys: keys_file.into(),
            auth: None,
            extra: None,
        }
    }

    pub fn with_auth(mut self, auth_file: impl Into<PathBuf>) -> Self {
        self.auth = Some(auth_file.into());
        self
    }

    pub fn with_extra_models(mut self, file: impl Into<PathBuf>) -> Self {
        self.extra = Some(file.into());
        self
    }

    fn keys(&self) -> Result<BTreeMap<String, String>, HarnessError> {
        let Ok(text) = std::fs::read_to_string(&self.keys) else {
            return Ok(BTreeMap::new());
        };
        let saved: BTreeMap<String, serde_json::Value> = serde_json::from_str(&text)?;
        Ok(saved
            .into_iter()
            .filter(|(id, _)| id == OPENCODE_GO || key_provider(id).is_some())
            .filter_map(|(id, key)| {
                Some((id, key.as_str().filter(|key| !key.is_empty())?.to_string()))
            })
            .collect())
    }

    pub fn provider_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.keys().unwrap_or_default().into_keys().collect();
        ids.extend(
            OAUTH_PROVIDERS
                .iter()
                .map(|provider| provider.id.to_string()),
        );
        ids
    }

    fn extra_models(&self) -> serde_json::Map<String, serde_json::Value> {
        self.extra
            .as_ref()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn config(&self, home: &Path) -> AcpAgentConfig {
        let path = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_string());
        AcpAgentConfig::new("env").args([
            "-i".to_string(),
            format!("HOME={}", home.display()),
            format!("PATH={path}"),
            self.bin.display().to_string(),
            "--mode".into(),
            "acp".into(),
            "--no-builtin-tools".into(),
            "--offline".into(),
        ])
    }
}

impl PiHarness {
    async fn open(
        &self,
        session_id: &str,
        wiring: HarnessWiring,
        required: Option<&str>,
    ) -> Result<AcpSession, HarnessError> {
        let keys = self.keys()?;
        if let Some(provider) = required.filter(|provider| !keys.contains_key(*provider)) {
            return Err(HarnessError::Process(format!(
                "no {provider} key in {}",
                self.keys.display()
            )));
        }
        let home = self.homes.join(session_id);
        let cwd = wiring.workdir.clone().unwrap_or_else(|| home.join("work"));
        write_session_files(
            &home,
            &cwd,
            &wiring,
            &keys,
            self.auth.as_deref(),
            &self.extra_models(),
        )?;
        let launch = AcpLaunch {
            config: self.config(&home),
            cwd,
            mcp_servers: Vec::<McpServer>::new(),
            meta: None,
            model: wiring.model.filter(|model| !model.is_empty()),
            thought_level: wiring.thought_level.filter(|level| !level.is_empty()),
            client_name: "emberloop",
            label: "pi",
            forward_thoughts: false,
            resume: wiring.resume_token,
        };
        start(launch, session_id).await
    }
}

#[async_trait]
impl Harness for PiHarness {
    async fn spawn(
        &self,
        session_id: &str,
        wiring: HarnessWiring,
    ) -> Result<Box<dyn HarnessSession>, HarnessError> {
        let required = match wiring.model.as_deref() {
            None => Some(OPENCODE_GO.to_string()),
            Some(model) => model
                .split_once('/')
                .map(|(provider, _)| provider)
                .filter(|provider| *provider == OPENCODE_GO || key_provider(provider).is_some())
                .map(str::to_string),
        };
        let session = self.open(session_id, wiring, required.as_deref()).await?;
        Ok(Box::new(session))
    }
}

fn write_session_files(
    home: &Path,
    cwd: &Path,
    wiring: &HarnessWiring,
    keys: &BTreeMap<String, String>,
    auth: Option<&Path>,
    extra: &serde_json::Map<String, serde_json::Value>,
) -> std::io::Result<()> {
    let agent = home.join(".pi/agent");
    std::fs::create_dir_all(&agent)?;
    std::fs::create_dir_all(cwd)?;
    let models_path = agent.join("models.json");
    write_private(
        &models_path,
        &models_config(wiring, keys, extra).to_string(),
    )?;
    let settings_path = agent.join("settings.json");
    let mut settings: serde_json::Value = std::fs::read(&settings_path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}));
    settings["transport"] = serde_json::json!("sse");
    write_private(&settings_path, &settings.to_string())?;
    if let Some(auth) = auth {
        match std::fs::read(auth) {
            Ok(bytes) => write_private_bytes(&agent.join("auth.json"), &bytes)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let _ = std::fs::remove_file(agent.join("auth.json"));
            }
            Err(error) => return Err(error),
        }
    }
    write_private(&agent.join("mcp.json"), &mcp_config(wiring).to_string())
}

fn models_config(
    wiring: &HarnessWiring,
    keys: &BTreeMap<String, String>,
    extra: &serde_json::Map<String, serde_json::Value>,
) -> serde_json::Value {
    let proxy = wiring.proxy_url.trim_end_matches('/');
    let mut providers: serde_json::Map<_, _> = keys
        .iter()
        .map(|(id, key)| {
            let base_url = match KEY_PROVIDERS.iter().find(|provider| provider.id == id) {
                Some(provider) => provider.proxied_base_url(proxy),
                None => format!("{proxy}/v1"),
            };
            let mut provider = serde_json::json!({"baseUrl": base_url, "apiKey": key});
            if let Some(models) = extra.get(id).filter(|models| models.is_array()) {
                provider["models"] = models.clone();
            }
            (id.clone(), provider)
        })
        .collect();
    for provider in OAUTH_PROVIDERS {
        let mut entry = serde_json::json!({"baseUrl": provider.proxied_base_url(proxy)});
        if let Some(models) = extra.get(provider.id).filter(|models| models.is_array()) {
            entry["models"] = models.clone();
        }
        providers.insert(provider.id.to_string(), entry);
    }
    serde_json::json!({ "providers": providers })
}

fn mcp_config(wiring: &HarnessWiring) -> serde_json::Value {
    const TIMEOUT_SECONDS: u64 = 600;
    let Some(command) = wiring.mcp_command.as_ref().filter(|c| !c.is_empty()) else {
        return serde_json::json!({"mcpServers": {}});
    };
    let server = serde_json::json!({
        "command": command[0],
        "args": &command[1..],
        "exposure": "direct",
        "timeout": TIMEOUT_SECONDS,
        "env": wiring.env.iter().cloned().collect::<BTreeMap<_, _>>(),
    });
    serde_json::json!({"mcpServers": {"el": server}})
}

fn write_private(path: &Path, contents: &str) -> std::io::Result<()> {
    write_private_bytes(path, contents.as_bytes())
}

fn write_private_bytes(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    file.write_all(contents)
}
