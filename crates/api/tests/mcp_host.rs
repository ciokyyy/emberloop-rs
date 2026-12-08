#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `POST /api/sessions/{id}/mcp/list|call`: the routes a Session's tool process calls the shared
//! MCP host with.
use api::{build_router, AppState};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use emberloop_core::events::EventBus;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;
use store::{DataRoot, Project, ProjectTool, ProjectsStore, SessionMeta, SessionsStore};
use tempfile::tempdir;
use tools::mcp_host::McpHost;
use tower::ServiceExt;

const FAKE_MCP: &str = r#"
import json, sys
for line in sys.stdin:
    message = json.loads(line)
    method = message.get("method")
    if method == "initialize":
        result = {"protocolVersion": "2024-11-05", "capabilities": {"tools": {}}, "serverInfo": {"name": "fake", "version": "0"}}
    elif method == "tools/list":
        result = {"tools": [{"name": "ping", "description": "Ping.", "inputSchema": {"type": "object"}}]}
    elif method == "tools/call":
        result = {"content": [{"type": "text", "text": "pong"}], "isError": False}
    else:
        continue
    print(json.dumps({"jsonrpc": "2.0", "id": message["id"], "result": result}), flush=True)
"#;

fn entry(script: &Path, extra: Value) -> Value {
    let mut entry = json!({"command": "python3", "args": [script.display().to_string()]});
    if let Value::Object(extra) = extra {
        for (key, value) in extra {
            entry[key] = value;
        }
    }
    entry
}
/// One project and one session per `(id, tools)` pair, on roots created under `dir`.
async fn fixture(dir: &Path, servers: Value, projects: &[(&str, Value)]) -> AppState {
    let config = dir.join("config");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(
        config.join("mcp.json"),
        json!({"mcpServers": servers}).to_string(),
    )
    .unwrap();
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let root = DataRoot::new(&data);
    let projects_store = ProjectsStore::load(root.projects_file()).await.unwrap();
    let sessions = SessionsStore::load(root.clone()).await.unwrap();
    let state = AppState::new(
        root,
        projects_store,
        sessions,
        Arc::new(EventBus::default()),
    )
    .with_mcp_host(Arc::new(McpHost::new(
        Some(config.join("mcp.json")),
        config,
        data,
    )));
    for (id, tools) in projects {
        let project_root = dir.join(format!("root-{id}"));
        std::fs::create_dir_all(&project_root).unwrap();
        state
            .projects
            .insert(Project {
                id: (*id).to_string(),
                name: (*id).to_string(),
                root: project_root,
                tools: tools
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|name| ProjectTool {
                        name: name.as_str().unwrap().to_string(),
                        url: String::new(),
                        enabled: true,
                    })
                    .collect(),
                env: Default::default(),
            })
            .await
            .unwrap();
        state
            .sessions
            .insert(SessionMeta {
                id: format!("session-{id}"),
                project_id: (*id).to_string(),
                ..Default::default()
            })
            .await
            .unwrap();
    }
    state
}

async fn post(router: &axum::Router, uri: &str, body: &Value) -> (StatusCode, Value) {
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(uri)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test]
async fn the_session_routes_list_and_call_a_shared_server() {
    let dir = tempdir().unwrap();
    let script = dir.path().join("fake-mcp.py");
    std::fs::write(&script, FAKE_MCP).unwrap();
    let state = fixture(
        dir.path(),
        json!({"open": entry(&script, json!({}))}),
        &[("p1", json!([]))],
    )
    .await;
    let router = build_router(state);

    let (status, listed) = post(
        &router,
        "/api/sessions/session-p1/mcp/list",
        &json!({"server": "open"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    assert_eq!(listed["tools"][0]["name"], "ping", "{listed}");

    let (status, called) = post(
        &router,
        "/api/sessions/session-p1/mcp/call",
        &json!({"name": "open.ping", "args": {}}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{called}");
    assert_eq!(called["ok"], "pong", "{called}");
}

#[tokio::test]
async fn an_unknown_session_is_404() {
    let dir = tempdir().unwrap();
    let state = fixture(dir.path(), json!({}), &[("p1", json!([]))]).await;
    let router = build_router(state);

    let (status, body) = post(
        &router,
        "/api/sessions/missing/mcp/list",
        &json!({"server": "open"}),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(
        body["error"].as_str().unwrap().contains("missing"),
        "{body}"
    );
    assert_eq!(body["kind"], "failed", "{body}");
}

#[tokio::test]
async fn a_gated_server_the_project_does_not_enable_is_404() {
    let dir = tempdir().unwrap();
    let script = dir.path().join("fake-mcp.py");
    std::fs::write(&script, FAKE_MCP).unwrap();
    let gated = entry(&script, json!({"gated": true}));
    let state = fixture(
        dir.path(),
        json!({"open": entry(&script, json!({})), "gated": gated}),
        &[("closed", json!([])), ("enabled", json!(["gated"]))],
    )
    .await;
    let router = build_router(state);

    let (status, body) = post(
        &router,
        "/api/sessions/session-closed/mcp/list",
        &json!({"server": "gated"}),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["error"], "unknown tool \"gated\"", "{body}");

    let (status, listed) = post(
        &router,
        "/api/sessions/session-enabled/mcp/list",
        &json!({"server": "gated"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    assert_eq!(listed["tools"][0]["name"], "ping", "{listed}");
}

#[tokio::test]
async fn a_session_scope_server_and_figcraft_are_404() {
    let dir = tempdir().unwrap();
    let script = dir.path().join("fake-mcp.py");
    std::fs::write(&script, FAKE_MCP).unwrap();
    let state = fixture(
        dir.path(),
        json!({"local": entry(&script, json!({"scope": "session"}))}),
        &[("p1", json!([]))],
    )
    .await;
    let router = build_router(state);

    for server in ["local", "figcraft"] {
        let (status, body) = post(
            &router,
            "/api/sessions/session-p1/mcp/list",
            &json!({"server": server}),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{server}: {body}");
        assert_eq!(body["error"], format!("unknown tool {server:?}"), "{body}");
    }
}

#[tokio::test]
async fn a_body_just_under_the_limit_is_accepted() {
    let dir = tempdir().unwrap();
    let script = dir.path().join("fake-mcp.py");
    std::fs::write(&script, FAKE_MCP).unwrap();
    let state = fixture(
        dir.path(),
        json!({"open": entry(&script, json!({}))}),
        &[("p1", json!([]))],
    )
    .await;
    let router = build_router(state);

    let padding = "x".repeat(16 * 1024 * 1024 - 200);
    let (status, called) = post(
        &router,
        "/api/sessions/session-p1/mcp/call",
        &json!({"name": "open.ping", "args": {"padding": padding}}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{called}");
    assert_eq!(called["ok"], "pong", "{called}");
}

#[tokio::test]
async fn a_project_root_that_does_not_exist_is_400() {
    let dir = tempdir().unwrap();
    let state = fixture(dir.path(), json!({}), &[("bad", json!([]))]).await;
    std::fs::remove_dir_all(dir.path().join("root-bad")).unwrap();
    let router = build_router(state);

    let (status, body) = post(
        &router,
        "/api/sessions/session-bad/mcp/list",
        &json!({"server": "open"}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body["error"].as_str().unwrap().contains("bad project root"),
        "{body}"
    );
    assert_eq!(body["kind"], "failed", "{body}");
}
