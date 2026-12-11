use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use rmcp::service::ClientInitializeError;
use rmcp::transport::auth::{
    AuthClient, AuthError, AuthorizationManager, AuthorizationRequest, CredentialRefreshGuard,
    CredentialStore, OAuthState, StoredCredentials,
};
use rmcp::transport::streamable_http_client::StreamableHttpError;

const LOGIN_TTL: Duration = Duration::from_secs(600);
const MAX_PENDING: usize = 16;

static LOCKS: LazyLock<std::sync::Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>> =
    LazyLock::new(Default::default);

fn lock_for(file: &Path) -> Arc<tokio::sync::Mutex<()>> {
    let mut locks = LOCKS.lock().unwrap_or_else(|error| error.into_inner());
    Arc::clone(locks.entry(file.to_path_buf()).or_default())
}

pub fn auth_file(mcp_file: &Path, server: &str) -> Option<PathBuf> {
    let plain = !matches!(server, "" | "." | "..")
        && server
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'));
    plain.then(|| {
        mcp_file
            .parent()
            .unwrap_or(Path::new(""))
            .join("mcp-auth")
            .join(format!("{server}.json"))
    })
}

pub fn logged_in(mcp_file: &Path, server: &str) -> bool {
    auth_file(mcp_file, server).is_some_and(|file| file.exists())
}

pub async fn logout(file: &Path) -> std::io::Result<()> {
    let lock = lock_for(file);
    let _guard = lock.lock().await;
    remove(file)
}

fn remove(file: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(file) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

struct FileCredentialStore {
    file: PathBuf,
}

fn store_error(error: impl std::fmt::Display) -> AuthError {
    AuthError::InternalError(format!("credentials file: {error}"))
}

#[async_trait::async_trait]
impl CredentialStore for FileCredentialStore {
    async fn load(&self) -> Result<Option<StoredCredentials>, AuthError> {
        match std::fs::read(&self.file) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(store_error),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(store_error(error)),
        }
    }

    async fn save(&self, credentials: StoredCredentials) -> Result<(), AuthError> {
        write_private(
            &self.file,
            &serde_json::to_vec(&credentials).map_err(store_error)?,
        )
        .map_err(store_error)
    }

    async fn clear(&self) -> Result<(), AuthError> {
        remove(&self.file).map_err(store_error)
    }

    async fn on_refresh_token_rejected(&self, _: &StoredCredentials) -> Result<(), AuthError> {
        remove(&self.file).map_err(store_error)
    }

    async fn acquire_refresh_guard(&self) -> Result<Option<CredentialRefreshGuard>, AuthError> {
        Ok(Some(CredentialRefreshGuard::new(
            lock_for(&self.file).lock_owned().await,
        )))
    }
}

fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    #[cfg(unix)]
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    if let Some(dir) = path.parent() {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        builder.mode(0o700);
        builder.create(dir)?;
    }
    let temp = path.with_extension("json.tmp");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options.open(&temp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    std::fs::rename(&temp, path)
}

pub(crate) async fn client(
    url: &str,
    file: &Path,
) -> Result<Option<AuthClient<reqwest::Client>>, AuthError> {
    if !file.exists() {
        return Ok(None);
    }
    let mut manager = AuthorizationManager::new(url).await?;
    manager.set_credential_store(FileCredentialStore {
        file: file.to_path_buf(),
    });
    if !manager.initialize_from_store().await? {
        return Ok(None);
    }
    Ok(Some(AuthClient::new(reqwest::Client::new(), manager)))
}

pub(crate) fn login_required(error: &(dyn std::error::Error + 'static)) -> bool {
    fn auth(error: &AuthError) -> bool {
        matches!(
            error,
            AuthError::AuthorizationRequired | AuthError::TokenRefreshRejected(_)
        )
    }
    if let Some(error) = error.downcast_ref::<AuthError>() {
        return auth(error);
    }
    let Some(ClientInitializeError::TransportError { error, .. }) = error.downcast_ref() else {
        return false;
    };
    match error
        .error
        .downcast_ref::<StreamableHttpError<reqwest::Error>>()
    {
        Some(StreamableHttpError::AuthRequired(_)) => true,
        Some(StreamableHttpError::Auth(error)) => auth(error),
        _ => false,
    }
}

struct Pending {
    server: String,
    state: OAuthState,
    started: Instant,
}

#[derive(Default)]
pub struct Logins {
    pending: std::sync::Mutex<HashMap<String, Pending>>,
}

impl Logins {
    pub async fn start(
        &self,
        server: &str,
        url: &str,
        redirect_uri: &str,
        file: &Path,
    ) -> Result<String, String> {
        let mut manager = AuthorizationManager::new(url)
            .await
            .map_err(|error| error.to_string())?;
        manager.set_credential_store(FileCredentialStore {
            file: file.to_path_buf(),
        });
        let mut state = OAuthState::Unauthorized(manager);
        let request = AuthorizationRequest::new(redirect_uri)
            .with_client_name("Emberloop")
            .with_initial_scope_selection();
        state
            .start_authorization(request)
            .await
            .map_err(|error| error.to_string())?;
        let authorization = state
            .get_authorization_url()
            .await
            .map_err(|error| error.to_string())?;
        let csrf = reqwest::Url::parse(&authorization)
            .ok()
            .and_then(|url| {
                url.query_pairs()
                    .find(|(key, _)| key == "state")
                    .map(|(_, v)| v.into_owned())
            })
            .ok_or("the authorization URL carries no state")?;
        let mut pending = self
            .pending
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        sweep(&mut pending);
        pending.retain(|_, login| login.server != server);
        if pending.len() >= MAX_PENDING {
            if let Some(oldest) = pending
                .iter()
                .min_by_key(|(_, login)| login.started)
                .map(|(csrf, _)| csrf.clone())
            {
                pending.remove(&oldest);
            }
        }
        pending.insert(
            csrf,
            Pending {
                server: server.to_string(),
                state,
                started: Instant::now(),
            },
        );
        Ok(authorization)
    }

    pub async fn finish(
        &self,
        code: &str,
        csrf: &str,
        issuer: Option<&str>,
    ) -> Result<String, String> {
        let login = {
            let mut pending = self
                .pending
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            sweep(&mut pending);
            pending.remove(csrf)
        };
        let Some(Pending {
            server, mut state, ..
        }) = login
        else {
            return Err("this login is unknown or expired; press Log in again".into());
        };
        state
            .handle_callback_with_issuer(code, csrf, issuer)
            .await
            .map_err(|error| error.to_string())?;
        Ok(server)
    }
}

fn sweep(pending: &mut HashMap<String, Pending>) {
    pending.retain(|_, login| login.started.elapsed() < LOGIN_TTL);
}

#[cfg(test)]
pub(crate) mod fake {
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Arc;

    use axum::extract::{Form, State};
    use axum::http::StatusCode;
    use axum::routing::post;
    use axum::{Json, Router};
    use serde_json::{json, Value};

    #[derive(Default)]
    pub(crate) struct Authority {
        pub reject_refresh: AtomicBool,
        issued: AtomicUsize,
    }

    async fn register() -> Json<Value> {
        Json(json!({"client_id": "cid", "redirect_uris": ["http://unused"]}))
    }

    async fn token(
        State(authority): State<Arc<Authority>>,
        Form(form): Form<HashMap<String, String>>,
    ) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
        if form.get("grant_type").map(String::as_str) == Some("refresh_token")
            && authority.reject_refresh.load(Ordering::SeqCst)
        {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(json!({"error": "invalid_grant"})),
            ));
        }
        let n = authority.issued.fetch_add(1, Ordering::SeqCst) + 1;
        Ok(Json(json!({
            "access_token": format!("access-{n}"),
            "token_type": "Bearer",
            "refresh_token": format!("refresh-{n}"),
            "expires_in": 3600
        })))
    }

    pub(crate) fn router(authority: Arc<Authority>) -> Router {
        Router::new()
            .route("/register", post(register))
            .route("/token", post(token))
            .with_state(authority)
    }

    pub(crate) async fn serve(authority: Arc<Authority>) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listener");
        let origin = format!("http://{}", listener.local_addr().expect("address"));
        tokio::spawn(async move {
            let _ = axum::serve(listener, router(authority)).await;
        });
        origin
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn csrf_of(authorization: &str) -> String {
        reqwest::Url::parse(authorization)
            .unwrap()
            .query_pairs()
            .find(|(key, _)| key == "state")
            .map(|(_, value)| value.into_owned())
            .unwrap()
    }

    #[test]
    fn auth_file_accepts_plain_names_only() {
        let mcp = Path::new("/cfg/mcp.json");
        assert_eq!(
            auth_file(mcp, "linear"),
            Some(PathBuf::from("/cfg/mcp-auth/linear.json"))
        );
        assert!(auth_file(mcp, "a..b").is_some());
        for bad in ["", ".", "..", "a/b", "../x", "a b"] {
            assert_eq!(auth_file(mcp, bad), None, "{bad:?}");
        }
    }

    #[tokio::test]
    async fn a_login_writes_a_private_file_once_and_its_state_is_single_use() {
        let origin = fake::serve(Default::default()).await;
        let dir = tempfile::tempdir().unwrap();
        let file = auth_file(&dir.path().join("mcp.json"), "demo").unwrap();
        let logins = Logins::default();

        let url = logins
            .start(
                "demo",
                &format!("{origin}/mcp"),
                "https://agent.example.com/api/mcp/oauth/callback",
                &file,
            )
            .await
            .unwrap();
        assert!(
            url.contains(
                "redirect_uri=https%3A%2F%2Fagent.example.com%2Fapi%2Fmcp%2Foauth%2Fcallback"
            ),
            "{url}"
        );
        let csrf = csrf_of(&url);
        assert!(!file.exists());

        assert_eq!(logins.finish("code", &csrf, None).await.unwrap(), "demo");
        assert!(logged_in(&dir.path().join("mcp.json"), "demo"));
        let saved = std::fs::read_to_string(&file).unwrap();
        assert!(
            saved.contains("access-1") && saved.contains("refresh-1"),
            "{saved}"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        assert!(
            logins.finish("code", &csrf, None).await.is_err(),
            "state is single use"
        );
        assert!(logins.finish("code", "nope", None).await.is_err());
    }

    #[tokio::test]
    async fn pending_logins_are_replaced_per_server_and_capped() {
        let origin = fake::serve(Default::default()).await;
        let dir = tempfile::tempdir().unwrap();
        let mcp = dir.path().join("mcp.json");
        let logins = Logins::default();
        let start = |name: String| {
            let file = auth_file(&mcp, &name).unwrap();
            let url = format!("{origin}/mcp");
            let logins = &logins;
            async move {
                logins
                    .start(&name, &url, "https://a.example/cb", &file)
                    .await
                    .unwrap()
            }
        };

        let first = csrf_of(&start("same".into()).await);
        let second = csrf_of(&start("same".into()).await);
        assert_eq!(logins.pending.lock().unwrap().len(), 1);
        assert!(logins.finish("c", &first, None).await.is_err(), "replaced");
        assert!(logins.pending.lock().unwrap().contains_key(&second));

        for n in 0..MAX_PENDING + 3 {
            start(format!("s{n}")).await;
        }
        assert_eq!(logins.pending.lock().unwrap().len(), MAX_PENDING);
    }

    #[tokio::test]
    async fn a_rejected_refresh_token_removes_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("mcp-auth/demo.json");
        let store = FileCredentialStore { file: file.clone() };
        let credentials = StoredCredentials::new("cid".into(), None, vec![], None);
        store.save(credentials.clone()).await.unwrap();
        assert!(store.load().await.unwrap().is_some());

        store.on_refresh_token_rejected(&credentials).await.unwrap();

        assert!(!file.exists());
        assert!(store.load().await.unwrap().is_none());
    }

    #[tokio::test]
    async fn logout_waits_for_a_refresh_in_flight() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("mcp-auth/demo.json");
        let store = FileCredentialStore { file: file.clone() };
        store
            .save(StoredCredentials::new("cid".into(), None, vec![], None))
            .await
            .unwrap();

        let guard = store.acquire_refresh_guard().await.unwrap();
        let mut waiting = Box::pin(logout(&file));
        assert!(
            tokio::time::timeout(Duration::from_millis(100), &mut waiting)
                .await
                .is_err(),
            "logout must wait for the refresh"
        );
        assert!(file.exists());
        drop(guard);
        waiting.await.unwrap();
        assert!(!file.exists());
        logout(&file).await.unwrap();
    }
}
