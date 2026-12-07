#![allow(clippy::unwrap_used, clippy::expect_used)]
use api::{build_router, AppState};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use emberloop_core::events::EventBus;
use std::path::Path;
use std::sync::Arc;
use store::{DataRoot, Project, ProjectTool, ProjectsStore, SessionsStore};
use tempfile::tempdir;
use tower::ServiceExt;

async fn state(dir: &Path) -> AppState {
    let root = DataRoot::new(dir);
    let projects = ProjectsStore::load(root.projects_file()).await.unwrap();
    let sessions = SessionsStore::load(root.clone()).await.unwrap();
    AppState::new(root, projects, sessions, Arc::new(EventBus::default()))
}

async fn get(router: &axum::Router, uri: &str) -> axum::response::Response {
    router
        .clone()
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap()
}

async fn json(response: axum::response::Response) -> serde_json::Value {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn mcp_servers_list() {
    let dir = tempdir().unwrap();
    let config = tempdir().unwrap();
    std::fs::write(
        config.path().join("mcp.json"),
        serde_json::json!({"mcpServers": {
            "box": {"url": "https://box.tail.ts.net/mcp", "scope": "global", "summary": "Tailnet box"},
            "hidden": {"command": "y", "gated": true},
            "shell": {"command": "node", "args": ["index.js"], "gated": true},
            "off": {"command": "x", "enabled": false}
        }})
        .to_string(),
    )
    .unwrap();
    let state = state(dir.path()).await.with_config_root(config.path());
    let tool = |name: &str, enabled| ProjectTool {
        name: name.into(),
        url: String::new(),
        enabled,
    };
    state
        .projects
        .insert(Project {
            id: "p".into(),
            name: "Repo".into(),
            root: dir.path().to_path_buf(),
            tools: vec![tool("shell", true), tool("box", false)],
        })
        .await
        .unwrap();
    let router = build_router(state);

    let listed = json(get(&router, "/api/mcp/servers?project=p").await).await;
    assert_eq!(
        listed,
        serde_json::json!([
            {"name": "box", "kind": "http", "summary": "Tailnet box", "scope": "global", "gated": false, "enabled": true},
            {"name": "hidden", "kind": "stdio", "summary": "", "scope": "project", "gated": true, "enabled": false},
            {"name": "shell", "kind": "stdio", "summary": "", "scope": "project", "gated": true, "enabled": true}
        ])
    );
}

#[tokio::test]
async fn mcp_servers_need_a_project() {
    let dir = tempdir().unwrap();
    let router = build_router(state(dir.path()).await);
    let missing = get(&router, "/api/mcp/servers?project=nope").await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}
