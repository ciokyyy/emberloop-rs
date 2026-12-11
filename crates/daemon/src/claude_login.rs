use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use api::providers::{AccountView, LoginError, LoginView, ProviderView};
use harness_claude::ACCOUNT_HOME;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::Mutex;

const LOGIN_LIFETIME_SECS: u64 = 10 * 60;
const OUTPUT_MAX: usize = 8 * 1024;
const RAW_MAX: usize = 64 * 1024;
const CREDENTIALS: &str = ".credentials.json";
const SIGN_IN: &str = "oauth/authorize";

struct Active {
    view: Mutex<LoginView>,
    stdin: Mutex<Option<ChildStdin>>,
    child: Mutex<Option<Child>>,
    before: Option<SystemTime>,
}

pub struct ClaudeLogin {
    bin: PathBuf,
    homes: PathBuf,
    active: Mutex<Option<Arc<Active>>>,
}

impl Clone for ClaudeLogin {
    fn clone(&self) -> Self {
        Self::new(self.bin.clone(), self.homes.clone())
    }
}

impl ClaudeLogin {
    pub fn new(bin: impl Into<PathBuf>, homes: impl Into<PathBuf>) -> Self {
        Self {
            bin: bin.into(),
            homes: homes.into(),
            active: Mutex::new(None),
        }
    }

    pub fn home(&self) -> PathBuf {
        self.homes.join(ACCOUNT_HOME)
    }

    pub fn credentials(&self) -> PathBuf {
        self.home().join(CREDENTIALS)
    }

    pub fn signed_in(&self) -> bool {
        access_token(&self.credentials()).is_some()
    }

    pub async fn provider(&self) -> ProviderView {
        let signed_in = self.signed_in();
        let email = account_email(&self.home().join(".claude.json"));
        let tier = subscription(&self.credentials()).unwrap_or_default();
        ProviderView {
            id: "claude".into(),
            name: "Claude".into(),
            signed_in,
            auth: "login".into(),
            accounts: signed_in
                .then(|| AccountView {
                    id: "claude".into(),
                    label: if email.is_empty() {
                        "Claude subscription".into()
                    } else {
                        email
                    },
                    tier,
                    signed_in,
                    last_login: 0,
                })
                .into_iter()
                .collect(),
        }
    }

    pub async fn start(&self, _label: &str) -> Result<LoginView, LoginError> {
        if let Some(login) = self.active.lock().await.as_ref().map(Arc::clone) {
            let view = login.view.lock().await.clone();
            if view.state == "running" && !expired(&view) {
                return Ok(view);
            }
        }
        std::fs::create_dir_all(self.home()).map_err(LoginError::server)?;
        let before = modified(&self.credentials());
        let mut child = Command::new("script")
            .args([
                "-qfc",
                "stty cols 500; exec \"$CLAUDE_BIN\" auth login",
                "/dev/null",
            ])
            .env("CLAUDE_BIN", &self.bin)
            .env("CLAUDE_CONFIG_DIR", self.home())
            .env("HOME", self.home())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| {
                LoginError::unavailable(format!("the claude CLI cannot start: {error}"))
            })?;
        let stdin = child.stdin.take();
        let view = LoginView {
            id: format!("claudelogin_{}", now_ms()),
            state: "running".into(),
            expires_at: Some(now_ms() + LOGIN_LIFETIME_SECS * 1000),
            ..LoginView::default()
        };
        let login = Arc::new(Active {
            view: Mutex::new(view.clone()),
            stdin: Mutex::new(stdin),
            child: Mutex::new(Some(child)),
            before,
        });
        *self.active.lock().await = Some(Arc::clone(&login));
        tokio::spawn(supervise(login, self.home()));
        Ok(view)
    }

    pub async fn status(&self, id: &str) -> Option<LoginView> {
        let login = self.active.lock().await.as_ref().map(Arc::clone)?;
        let view = login.view.lock().await.clone();
        (view.id == id).then_some(view)
    }

    pub async fn cancel(&self, id: &str) -> Result<(), LoginError> {
        let login = self.active.lock().await.as_ref().map(Arc::clone);
        let Some(login) = login else {
            return Err(LoginError::not_found("the Claude login is not running"));
        };
        let mut view = login.view.lock().await;
        if view.id != id {
            return Err(LoginError::not_found("the Claude login is not running"));
        }
        if view.state == "running" {
            if let Some(child) = login.child.lock().await.as_mut() {
                let _ = child.start_kill();
            }
            view.state = "canceled".into();
        }
        Ok(())
    }

    pub async fn complete(&self, id: &str, code: &str) -> Result<LoginView, LoginError> {
        let login = self.active.lock().await.as_ref().map(Arc::clone);
        let Some(login) = login else {
            return Err(LoginError::not_found("the Claude login is not running"));
        };
        {
            let view = login.view.lock().await;
            if view.id != id {
                return Err(LoginError::not_found("the Claude login is not running"));
            }
            if view.state != "running" {
                return Err(LoginError::conflict("the Claude login is not running"));
            }
        }
        if !code
            .trim()
            .split_once('#')
            .is_some_and(|(prefix, suffix)| !prefix.is_empty() && !suffix.is_empty())
        {
            return Err(LoginError::conflict(
                "the code is incomplete: copy all of it, including the # in the middle",
            ));
        }
        {
            let mut stdin = login.stdin.lock().await;
            let stdin = stdin.as_mut().ok_or_else(|| {
                LoginError::conflict("the Claude login is not waiting for a code")
            })?;
            let written = async {
                stdin
                    .write_all(format!("{}\r", code.trim()).as_bytes())
                    .await?;
                stdin.flush().await
            };
            written.await.map_err(|error| {
                LoginError::server(format!("the claude CLI refused the code: {error}"))
            })?;
        }
        self.status(id)
            .await
            .ok_or_else(|| LoginError::not_found("the Claude login is not running"))
    }

    pub async fn sign_out(&self) -> Result<(), LoginError> {
        for path in [self.credentials(), self.home().join("oauth-token")] {
            match std::fs::remove_file(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(LoginError::server(error)),
            }
        }
        Ok(())
    }
}

/// Reads the pty until the CLI exits or writes its credential file, then reports the outcome.
async fn supervise(login: Arc<Active>, home: PathBuf) {
    let (stdout, stderr) = match login.child.lock().await.as_mut() {
        Some(child) => (child.stdout.take(), child.stderr.take()),
        None => (None, None),
    };
    if let Some(stderr) = stderr {
        tokio::spawn(pump_stderr(Arc::clone(&login), stderr));
    }
    let written = match stdout {
        Some(stdout) => tokio::select! {
            written = read_output(&login, stdout, &home) => written,
            () = watch_credentials(&login, &home) => true,
        },
        None => false,
    };
    stop(&login, written).await;
    let mut view = login.view.lock().await;
    if view.state != "running" {
        return;
    }
    (view.state, view.error) = if credentials_ready(&login, &home) {
        ("succeeded".into(), String::new())
    } else if !view.error.is_empty() {
        ("failed".into(), view.error.clone())
    } else {
        (
            "failed".into(),
            "The claude CLI did not finish signing in. Try again.".to_string(),
        )
    };
}

async fn pump_stderr(login: Arc<Active>, mut stderr: tokio::process::ChildStderr) {
    let mut chunk = [0u8; 4096];
    while let Ok(n @ 1..) = stderr.read(&mut chunk).await {
        push(&login, &String::from_utf8_lossy(&chunk[..n])).await;
    }
}

/// Collects the sign-in URL by its path, since the OAuth host has moved once already.
async fn read_output(login: &Active, mut stdout: tokio::process::ChildStdout, home: &Path) -> bool {
    let (mut raw, mut chunk) = (Vec::new(), [0u8; 4096]);
    while let Ok(n @ 1..) = stdout.read(&mut chunk).await {
        raw.extend_from_slice(&chunk[..n]);
        if raw.len() > RAW_MAX {
            raw.drain(..raw.len() - RAW_MAX);
        }
        let text = String::from_utf8_lossy(&raw).into_owned();
        let mut view = login.view.lock().await;
        if view.url.is_empty() {
            view.url = sign_in_url(&text).unwrap_or_default();
        }
        drop(view);
        let fresh = strip_ansi(&String::from_utf8_lossy(&chunk[..n]));
        if !fresh.contains("sk-ant-") {
            push(login, &fresh).await;
        }
        if credentials_ready(login, home) {
            return true;
        }
        let clean = strip_ansi(&text);
        let rejected = ["OAuth error:", "Couldn't log in:"]
            .iter()
            .filter_map(|marker| clean.find(marker))
            .min();
        if let Some(at) = rejected {
            let message = clean[at..].split("Press Enter").next().unwrap_or_default();
            login.view.lock().await.error =
                message.split_whitespace().collect::<Vec<_>>().join(" ");
            if let Some(child) = login.child.lock().await.as_mut() {
                let _ = child.start_kill();
            }
            return false;
        }
    }
    false
}

fn sign_in_url(text: &str) -> Option<String> {
    let at = text.find(SIGN_IN)?;
    let start = text[..at].rfind("https://")?;
    let rest = &text[start..];
    let end = rest
        .find(|c: char| c.is_whitespace() || c.is_control())
        .unwrap_or(rest.len());
    Some(rest[..end].to_string())
}

/// Terminal escape sequences become spaces, so text they split stays split.
fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        out.push(' ');
        match chars.next() {
            Some('[') => {
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
            Some(']') => {
                while let Some(c) = chars.next() {
                    if c == '\u{7}' {
                        break;
                    }
                    if c == '\u{1b}' {
                        chars.next();
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    out
}

async fn stop(login: &Active, kill: bool) {
    let mut child = login.child.lock().await;
    match child.as_mut() {
        Some(child) if kill => {
            let _ = child.start_kill();
        }
        Some(child) => {
            let _ = child.wait().await;
        }
        None => {}
    }
}

#[allow(clippy::disallowed_methods)] // real-time poll of a live CLI; no clock to inject
async fn watch_credentials(login: &Active, home: &Path) {
    while !credentials_ready(login, home) {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
}

fn credentials_ready(login: &Active, home: &Path) -> bool {
    let file = home.join(CREDENTIALS);
    modified(&file) != login.before && access_token(&file).is_some()
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
}

fn expired(view: &LoginView) -> bool {
    view.expires_at.is_some_and(|at| at <= now_ms())
}

async fn push(login: &Active, text: &str) {
    let mut view = login.view.lock().await;
    view.output.push_str(&strip_ansi(text));
    if view.output.len() > OUTPUT_MAX {
        let mut cut = view.output.len() - OUTPUT_MAX;
        while !view.output.is_char_boundary(cut) {
            cut += 1;
        }
        view.output = view.output[cut..].to_string();
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or_default()
}

fn read_json(path: &Path) -> Value {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or(Value::Null)
}

fn access_token(path: &Path) -> Option<String> {
    oauth(path)
        .get("accessToken")
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
}

fn subscription(path: &Path) -> Option<String> {
    oauth(path)
        .get("subscriptionType")
        .and_then(Value::as_str)
        .filter(|tier| !tier.is_empty())
        .map(str::to_owned)
}

fn oauth(path: &Path) -> Value {
    let data = read_json(path);
    let oauth = data.get("claudeAiOauth").cloned().unwrap_or(data);
    if oauth.is_object() {
        oauth
    } else {
        Value::Null
    }
}

fn account_email(path: &Path) -> String {
    read_json(path)
        .get("oauthAccount")
        .and_then(|account| account.get("emailAddress"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}
