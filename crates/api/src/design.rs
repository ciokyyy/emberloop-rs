//! Durable project designs shared by FigCraft Web and agent MCP clients.
use crate::state::AppState;
use axum::{
    extract::ws::{Message, WebSocketUpgrade},
    extract::State,
    http::{HeaderMap, StatusCode},
    response::Response,
};
use futures::{SinkExt, StreamExt};
use serde_json::json;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::sync::Mutex;
use tools::{mcpclient::McpRegistry, ToolError, ToolResult};

#[derive(Default)]
pub struct Designs {
    config: Option<PathBuf>,
    clients: Mutex<HashMap<PathBuf, Arc<McpRegistry>>>,
}

impl Designs {
    pub fn new(config: PathBuf) -> Self {
        Self {
            config: Some(config),
            ..Self::default()
        }
    }
    pub async fn remove(&self, root: &Path) {
        if let Ok(root) = std::fs::canonicalize(root) {
            self.clients.lock().await.remove(&root);
        }
    }
    pub async fn link(&self, root: &Path) -> ToolResult<String> {
        let config = self
            .config
            .as_ref()
            .ok_or_else(|| ToolError::msg("FigCraft live server is not configured"))?;
        let root = std::fs::canonicalize(root)?;
        let mut clients = self.clients.lock().await;
        let client = if let Some(client) = clients.get(&root) {
            Arc::clone(client)
        } else {
            let client = Arc::new(McpRegistry::load(&root, Some(config), None));
            client.figcraft_link().await?;
            clients.insert(root.to_owned(), Arc::clone(&client));
            let backup = Arc::downgrade(&client);
            let root = root.to_owned();
            tokio::spawn(async move {
                let mut timer = tokio::time::interval(std::time::Duration::from_secs(5));
                loop {
                    timer.tick().await;
                    let Some(backup) = backup.upgrade() else {
                        break;
                    };
                    if let Err(error) = snapshot(&backup, &root).await {
                        eprintln!("FigCraft project backup failed: {error}");
                    }
                }
            });
            client
        };
        client.figcraft_link().await
    }
}

async fn snapshot(client: &McpRegistry, root: &Path) -> ToolResult<()> {
    let temp = root.join(".design.backup.figcraft");
    client
        .call("figcraft.save_file", &json!({"path":temp}))
        .await?;
    tokio::fs::rename(temp, tools::figcraft::design_path(root)).await?;
    Ok(())
}

/// Largest WebSocket frame or message the FigCraft relay passes, in bytes.
const SOCKET_LIMIT: usize = 512 << 20;
pub(crate) async fn live(
    State(state): State<AppState>,
    ws: WebSocketUpgrade,
    headers: HeaderMap,
) -> Result<Response, (StatusCode, &'static str)> {
    let base_url = state.settings.read().await.base_url.clone();
    if !same_origin(
        &headers,
        (!base_url.is_empty()).then_some(base_url.as_str()),
    ) {
        return Err((StatusCode::FORBIDDEN, "same-origin connection required"));
    }
    // See docs/adr/0003-api-design-relay-same-origin-and-frame-limits.md
    let config = tokio_tungstenite::tungstenite::protocol::WebSocketConfig::default()
        .max_message_size(Some(SOCKET_LIMIT))
        .max_frame_size(Some(SOCKET_LIMIT));
    let (upstream, _) =
        tokio_tungstenite::connect_async_with_config("ws://127.0.0.1:47900/", Some(config), false)
            .await
            .map_err(|_| {
                (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "FigCraft server unavailable",
                )
            })?;
    Ok(ws
        .max_message_size(SOCKET_LIMIT)
        .max_frame_size(SOCKET_LIMIT)
        .on_upgrade(move |browser| async move {
            let (mut browser_out, mut browser_in) = browser.split();
            let (mut server_out, mut server_in) = upstream.split();
            let send = async {
                while let Some(next) = browser_in.next().await {
                    let message = match next {
                        Ok(message) => message,
                        Err(error) => {
                            tracing::warn!(%error, "FigCraft browser socket failed");
                            break;
                        }
                    };
                    if server_out.send(to_server(message)).await.is_err() {
                        break;
                    }
                }
            };
            let receive = async {
                while let Some(next) = server_in.next().await {
                    let message = match next {
                        Ok(message) => message,
                        Err(error) => {
                            tracing::warn!(%error, "FigCraft server socket failed");
                            break;
                        }
                    };
                    if let Some(message) = to_browser(message) {
                        if browser_out.send(message).await.is_err() {
                            break;
                        }
                    }
                }
            };
            tokio::select! { () = send => {}, () = receive => {} }
        }))
}

fn same_origin(headers: &HeaderMap, base_url: Option<&str>) -> bool {
    let origin = headers.get("origin").and_then(|s| s.to_str().ok());
    let host = headers.get("host").and_then(|s| s.to_str().ok());
    let Some(origin) = origin else {
        return false;
    };
    if base_url == Some(origin) {
        return true;
    }
    let Some(host) = host else {
        return false;
    };
    origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
        == Some(host)
}

fn to_server(message: Message) -> tokio_tungstenite::tungstenite::Message {
    use tokio_tungstenite::tungstenite::Message as ServerMessage;
    match message {
        Message::Text(text) => ServerMessage::Text(text.to_string().into()),
        Message::Binary(bytes) => ServerMessage::Binary(bytes),
        Message::Ping(bytes) => ServerMessage::Ping(bytes),
        Message::Pong(bytes) => ServerMessage::Pong(bytes),
        Message::Close(_) => ServerMessage::Close(None),
    }
}

fn to_browser(message: tokio_tungstenite::tungstenite::Message) -> Option<Message> {
    use tokio_tungstenite::tungstenite::Message as ServerMessage;
    match message {
        ServerMessage::Text(text) => Some(Message::Text(text.to_string().into())),
        ServerMessage::Binary(bytes) => Some(Message::Binary(bytes)),
        ServerMessage::Ping(bytes) => Some(Message::Ping(bytes)),
        ServerMessage::Pong(bytes) => Some(Message::Pong(bytes)),
        ServerMessage::Close(_) => Some(Message::Close(None)),
        ServerMessage::Frame(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_collaboration_rejects_cross_origin_and_missing_origin() {
        let mut headers = HeaderMap::new();
        headers.insert("host", "localhost:3000".parse().unwrap());
        assert!(!same_origin(&headers, None));
        headers.insert("origin", "https://attacker.example".parse().unwrap());
        assert!(!same_origin(&headers, None));
        headers.insert("origin", "http://localhost:3000".parse().unwrap());
        assert!(same_origin(&headers, None));
    }

    #[test]
    fn a_configured_base_url_is_the_one_extra_origin_allowed() {
        let mut headers = HeaderMap::new();
        headers.insert("host", "127.0.0.1:3000".parse().unwrap());
        headers.insert("origin", "https://box.ts.net".parse().unwrap());
        assert!(!same_origin(&headers, None));
        assert!(same_origin(&headers, Some("https://box.ts.net")));
        assert!(!same_origin(&headers, Some("https://other.ts.net")));
        let mut local = HeaderMap::new();
        local.insert("host", "127.0.0.1:3000".parse().unwrap());
        local.insert("origin", "http://127.0.0.1:3000".parse().unwrap());
        assert!(same_origin(&local, Some("https://box.ts.net")));
    }

    #[tokio::test]
    async fn removing_a_root_forgets_its_client() {
        let designs = Designs::default();
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        designs
            .clients
            .lock()
            .await
            .insert(root.clone(), Arc::new(McpRegistry::load(&root, None, None)));
        designs.remove(&root).await;
        assert!(designs.clients.lock().await.is_empty());
    }
}
