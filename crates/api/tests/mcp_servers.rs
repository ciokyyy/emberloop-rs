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
            env: Default::default(),
        })
        .await
        .unwrap();
    let router = build_router(state);

    let listed = json(get(&router, "/api/mcp/servers?project=p").await).await;
    assert_eq!(
        listed,
        serde_json::json!([
            {"name": "box", "kind": "http", "summary": "Tailnet box", "scope": "global", "gated": false, "enabled": true, "command": null, "args": [], "url": "https://box.tail.ts.net/mcp", "headers": {}, "can_login": true, "logged_in": false},
            {"name": "hidden", "kind": "stdio", "summary": "", "scope": "project", "gated": true, "enabled": false, "command": "y", "args": [], "url": null, "headers": {}, "can_login": false, "logged_in": false},
            {"name": "shell", "kind": "stdio", "summary": "", "scope": "project", "gated": true, "enabled": true, "command": "node", "args": ["index.js"], "url": null, "headers": {}, "can_login": false, "logged_in": false}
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

async fn send(
    router: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<serde_json::Value>,
) -> axum::response::Response {
    let mut request = Request::builder().method(method).uri(uri);
    let body = match body {
        Some(value) => {
            request = request.header("content-type", "application/json");
            Body::from(value.to_string())
        }
        None => Body::empty(),
    };
    router
        .clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap()
}

fn stored(config: &Path) -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(config.join("mcp.json")).unwrap()).unwrap()
}

async fn add_project(state: &AppState, id: &str, root: &Path) {
    state
        .projects
        .insert(Project {
            id: id.into(),
            name: "Repo".into(),
            root: root.to_path_buf(),
            tools: Vec::new(),
            env: Default::default(),
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn mcp_servers_are_added_changed_and_removed_without_losing_others() {
    let dir = tempdir().unwrap();
    let config = tempdir().unwrap();
    std::fs::write(
        config.path().join("mcp.json"),
        serde_json::json!({
            "mcpServers": {
                "figcraft": {"command": "figcraft-mcp", "gated": false, "written": "by the daemon"},
                "keep": {"command": "k", "gated": true, "weird": 1}
            },
            "other": 1
        })
        .to_string(),
    )
    .unwrap();
    let state = state(dir.path()).await.with_config_root(config.path());
    add_project(&state, "p", dir.path()).await;
    let projects = state.projects.clone();
    let router = build_router(state);

    let added = send(
        &router,
        "POST",
        "/api/mcp/servers",
        Some(serde_json::json!({
            "name": "demo",
            "command": "node",
            "args": ["index.js"],
            "gated": true,
            "project": "p"
        })),
    )
    .await;
    assert_eq!(added.status(), StatusCode::CREATED);
    let listed = projects.get("p").await.unwrap().tools;
    assert_eq!(
        listed
            .iter()
            .map(|tool| tool.name.as_str())
            .collect::<Vec<_>>(),
        ["demo"]
    );
    assert!(listed[0].enabled);
    assert_eq!(stored(config.path())["mcpServers"]["demo"]["gated"], true);

    let mut json = stored(config.path());
    json["mcpServers"]["demo"]["custom"] = serde_json::json!("keep me");
    std::fs::write(config.path().join("mcp.json"), json.to_string()).unwrap();

    let duplicate = send(
        &router,
        "POST",
        "/api/mcp/servers",
        Some(serde_json::json!({"name": "demo", "command": "node"})),
    )
    .await;
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);

    let changed = send(
        &router,
        "PATCH",
        "/api/mcp/servers/demo",
        Some(serde_json::json!({
            "url": "https://box.tail.ts.net/mcp",
            "headers": {"Authorization": "Bearer t"},
            "gated": false,
            "project": "p"
        })),
    )
    .await;
    assert_eq!(changed.status(), StatusCode::OK);
    let listed = stored(config.path());
    let demo = &listed["mcpServers"]["demo"];
    assert_eq!(demo["url"], "https://box.tail.ts.net/mcp");
    assert_eq!(demo["headers"]["Authorization"], "Bearer t");
    assert_eq!(demo["custom"], "keep me");
    assert_eq!(demo["gated"], false);
    assert!(demo.get("command").is_none() && demo.get("args").is_none());
    assert_eq!(listed["mcpServers"]["figcraft"]["written"], "by the daemon");
    assert_eq!(listed["other"], 1);
    assert!(projects.get("p").await.unwrap().tools.is_empty());

    let removed = send(&router, "DELETE", "/api/mcp/servers/demo", None).await;
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);
    let left = stored(config.path());
    assert!(left["mcpServers"].get("demo").is_none());
    assert!(left["mcpServers"].get("keep").is_some());
    assert!(left["mcpServers"].get("figcraft").is_some());

    let again = send(&router, "DELETE", "/api/mcp/servers/demo", None).await;
    assert_eq!(again.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn mcp_servers_reject_a_bad_entry() {
    let dir = tempdir().unwrap();
    let config = tempdir().unwrap();
    std::fs::write(
        config.path().join("mcp.json"),
        serde_json::json!({"mcpServers": {"keep": {"command": "k"}}}).to_string(),
    )
    .unwrap();
    let state = state(dir.path()).await.with_config_root(config.path());
    add_project(&state, "p", dir.path()).await;
    let router = build_router(state);

    for body in [
        serde_json::json!({"name": "both", "command": "x", "url": "https://x/mcp"}),
        serde_json::json!({"name": "nourl", "url": "box.tail.ts.net/mcp"}),
        serde_json::json!({"name": "neither"}),
        serde_json::json!({"name": "bad name", "command": "x"}),
        serde_json::json!({"name": "gated", "command": "x", "gated": true}),
    ] {
        let refused = send(&router, "POST", "/api/mcp/servers", Some(body.clone())).await;
        assert_eq!(refused.status(), StatusCode::BAD_REQUEST, "{body}");
    }
    let duplicate = send(
        &router,
        "POST",
        "/api/mcp/servers",
        Some(serde_json::json!({"name": "keep", "command": "x"})),
    )
    .await;
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);
    let missing = send(
        &router,
        "PATCH",
        "/api/mcp/servers/nope",
        Some(serde_json::json!({"command": "x"})),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn mcp_server_test_reports_the_error_text() {
    let dir = tempdir().unwrap();
    let config = tempdir().unwrap();
    let state = state(dir.path()).await.with_config_root(config.path());
    let router = build_router(state);
    let tested = send(
        &router,
        "POST",
        "/api/mcp/servers/test",
        Some(serde_json::json!({"name": "broken", "command": "no-such-binary-emberloop"})),
    )
    .await;
    assert_eq!(tested.status(), StatusCode::OK);
    let body = json(tested).await;
    assert_eq!(body["tools"], serde_json::json!([]));
    assert!(
        body["error"]
            .as_str()
            .is_some_and(|error| !error.is_empty()),
        "{body}"
    );
}

#[tokio::test]
async fn a_change_drops_the_server_cache() {
    let dir = tempdir().unwrap();
    let config = tempdir().unwrap();
    let cache = config.path().join("mcp-cache");
    std::fs::create_dir_all(&cache).unwrap();
    let host = Arc::new(tools::mcp_host::McpHost::new(
        Some(config.path().join("mcp.json")),
        config.path().to_path_buf(),
        dir.path().to_path_buf(),
    ));
    let state = state(dir.path())
        .await
        .with_config_root(config.path())
        .with_mcp_host(host);
    let router = build_router(state);

    let added = send(
        &router,
        "POST",
        "/api/mcp/servers",
        Some(serde_json::json!({"name": "demo", "command": "x"})),
    )
    .await;
    assert_eq!(added.status(), StatusCode::CREATED);
    assert!(!cache.join("demo.json").exists());

    std::fs::write(cache.join("demo.json"), "{}").unwrap();
    let changed = send(
        &router,
        "PATCH",
        "/api/mcp/servers/demo",
        Some(serde_json::json!({"command": "y"})),
    )
    .await;
    assert_eq!(changed.status(), StatusCode::OK);
    assert!(
        !cache.join("demo.json").exists(),
        "PATCH drops the cache entry"
    );

    std::fs::write(cache.join("demo.json"), "{}").unwrap();
    let removed = send(&router, "DELETE", "/api/mcp/servers/demo", None).await;
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);
    assert!(
        !cache.join("demo.json").exists(),
        "DELETE drops the cache entry"
    );
}

#[tokio::test]
async fn a_missing_project_leaves_mcp_json_alone() {
    let dir = tempdir().unwrap();
    let config = tempdir().unwrap();
    let before = serde_json::json!({"mcpServers": {"keep": {"command": "k"}}});
    std::fs::write(config.path().join("mcp.json"), before.to_string()).unwrap();
    let state = state(dir.path()).await.with_config_root(config.path());
    let router = build_router(state);

    let refused = send(
        &router,
        "POST",
        "/api/mcp/servers",
        Some(serde_json::json!({"name": "demo", "command": "x", "gated": true, "project": "nope"})),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::NOT_FOUND);
    assert_eq!(stored(config.path()), before);
}

#[tokio::test]
async fn mcp_server_test_lists_the_tools() {
    let dir = tempdir().unwrap();
    let config = tempdir().unwrap();
    let script = config.path().join("fake_server.py");
    std::fs::write(
        &script,
        r#"
import json, sys
for line in sys.stdin:
    message = json.loads(line)
    if "id" not in message:
        continue
    method = message.get("method")
    if method == "initialize":
        result = {"protocolVersion": "2024-11-05", "capabilities": {"tools": {}}, "serverInfo": {"name": "fake", "version": "1"}}
    elif method == "tools/list":
        result = {"tools": [{"name": "hello", "description": "Say hello.", "inputSchema": {"type": "object"}}]}
    else:
        result = {}
    print(json.dumps({"jsonrpc": "2.0", "id": message["id"], "result": result}), flush=True)
"#,
    )
    .unwrap();
    let state = state(dir.path()).await.with_config_root(config.path());
    let router = build_router(state);

    let tested = send(
        &router,
        "POST",
        "/api/mcp/servers/test",
        Some(serde_json::json!({"name": "fake", "command": "python3", "args": ["-u", script]})),
    )
    .await;
    assert_eq!(tested.status(), StatusCode::OK);
    let body = json(tested).await;
    assert_eq!(body["tools"], serde_json::json!(["hello"]), "{body}");
    assert!(body["error"].is_null(), "{body}");
}
