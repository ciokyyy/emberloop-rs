#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The shared MCP host: one process per (root, server), served to tool processes over loopback HTTP.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{json, Value};
use tools::mcp_host::{
    CallRequest, CallResponse, HostKind, HostLink, ListRequest, ListResponse, McpHost,
};
use tools::mcpclient::{McpRegistry, WithinError};

fn fake(log: &Path, extra: Value) -> Value {
    let mut entry = json!({
        "command": env!("CARGO_BIN_EXE_fake-mcp"),
        "env": {"FAKE_MCP_START_LOG": log.to_string_lossy()},
    });
    if let Value::Object(extra) = extra {
        for (key, value) in extra {
            if key == "env" {
                if let Value::Object(env) = value {
                    for (name, value) in env {
                        entry["env"][name] = value;
                    }
                }
                continue;
            }
            entry[key] = value;
        }
    }
    entry
}

fn config(dir: &Path, servers: Value) -> PathBuf {
    let path = dir.join("mcp.json");
    std::fs::write(&path, json!({"mcpServers": servers}).to_string()).expect("write mcp.json");
    path
}

fn root(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::create_dir_all(&path).expect("root");
    path
}

fn starts(log: &Path) -> usize {
    std::fs::read_to_string(log)
        .map(|text| text.lines().count())
        .unwrap_or(0)
}

#[derive(Clone)]
struct Daemon {
    host: Arc<McpHost>,
    root: PathBuf,
}

async fn serve(host: Arc<McpHost>, root: PathBuf) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    let app = Router::new()
        .route("/mcp/list", post(list))
        .route("/mcp/call", post(call))
        .with_state(Daemon { host, root });
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}/mcp")
}

async fn list(State(daemon): State<Daemon>, Json(request): Json<ListRequest>) -> Response {
    let budget = Duration::from_millis(request.connect_ms.unwrap_or(30_000));
    let answered = daemon
        .host
        .list(&daemon.root, &[], &request.server, budget, &BTreeMap::new())
        .await;
    match answered {
        Ok(tools) => Json(ListResponse { tools }).into_response(),
        Err(error) => {
            let status = StatusCode::from_u16(error.status).expect("status");
            (status, Json(error.body())).into_response()
        }
    }
}

async fn call(State(daemon): State<Daemon>, Json(request): Json<CallRequest>) -> Response {
    let budgets = match (request.connect_ms, request.call_ms) {
        (Some(connect), Some(call)) => {
            Some((Duration::from_millis(connect), Duration::from_millis(call)))
        }
        _ => None,
    };
    let answered = daemon
        .host
        .call(
            &daemon.root,
            &[],
            &request.name,
            &request.args,
            budgets,
            &BTreeMap::new(),
        )
        .await;
    match answered {
        Ok(ok) => Json(CallResponse { ok }).into_response(),
        Err(error) => {
            let status = StatusCode::from_u16(error.status).expect("status");
            (status, Json(error.body())).into_response()
        }
    }
}

async fn closed_url() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    drop(listener);
    format!("http://{addr}/mcp")
}

fn host(dir: &Path, config: &Path) -> Arc<McpHost> {
    Arc::new(McpHost::new(
        Some(config.to_path_buf()),
        dir.to_path_buf(),
        dir.to_path_buf(),
    ))
}

#[tokio::test]
async fn two_sessions_on_one_root_share_one_server() {
    let dir = tempfile::tempdir().expect("tempdir");
    let log = dir.path().join("starts.log");
    let config = config(dir.path(), json!({"fake": fake(&log, json!({}))}));
    let root = root(dir.path(), "project");
    let host = host(dir.path(), &config);
    let url = serve(Arc::clone(&host), root.clone()).await;

    let first = McpRegistry::load(&root, Some(&config), None).with_host(HostLink::new(url.clone()));
    let second =
        McpRegistry::load(&root, Some(&config), None).with_host(HostLink::new(url.clone()));

    assert_eq!(
        first
            .call("fake.echo", &json!({"x": 1}))
            .await
            .expect("first"),
        "echo:{\"x\":1}"
    );
    assert_eq!(
        second
            .call("fake.echo", &json!({"x": 2}))
            .await
            .expect("second"),
        "echo:{\"x\":2}"
    );
    assert_eq!(starts(&log), 1);

    let listed = HostLink::new(url)
        .list("fake", Duration::from_secs(5))
        .await
        .expect("list");
    let names: Vec<&str> = listed.iter().map(|tool| tool.name.as_ref()).collect();
    assert!(names.contains(&"echo"), "{names:?}");
    assert_eq!(starts(&log), 1);
}

#[tokio::test]
async fn a_global_server_serves_two_roots_with_one_process() {
    let dir = tempfile::tempdir().expect("tempdir");
    let log = dir.path().join("starts.log");
    let shared = fake(&log, json!({"scope": "global"}));
    let config = config(dir.path(), json!({"shared": shared}));
    let host = host(dir.path(), &config);
    let first = root(dir.path(), "first");
    let second = root(dir.path(), "second");

    assert_eq!(
        host.call(
            &first,
            &[],
            "shared.echo",
            &json!({"root": 1}),
            None,
            &BTreeMap::new()
        )
        .await
        .expect("first"),
        "echo:{\"root\":1}"
    );
    assert_eq!(
        host.call(
            &second,
            &[],
            "shared.echo",
            &json!({"root": 2}),
            None,
            &BTreeMap::new()
        )
        .await
        .expect("second"),
        "echo:{\"root\":2}"
    );
    assert_eq!(starts(&log), 1);
}

#[tokio::test]
async fn a_reaped_root_starts_its_server_again() {
    let dir = tempfile::tempdir().expect("tempdir");
    let log = dir.path().join("starts.log");
    let config = config(dir.path(), json!({"fake": fake(&log, json!({}))}));
    let root = root(dir.path(), "project");
    let host = host(dir.path(), &config);

    host.call(&root, &[], "fake.echo", &json!({}), None, &BTreeMap::new())
        .await
        .expect("call");
    assert_eq!(starts(&log), 1);
    let stopped = host
        .stop_idle(Instant::now() + Duration::from_secs(700))
        .await;
    assert_eq!(stopped, 1);

    host.call(&root, &[], "fake.echo", &json!({}), None, &BTreeMap::new())
        .await
        .expect("the next call starts it again");
    assert_eq!(starts(&log), 2);
}

#[tokio::test]
async fn a_dead_shared_server_is_started_again_by_the_next_call() {
    let dir = tempfile::tempdir().expect("tempdir");
    let log = dir.path().join("starts.log");
    let config = config(
        dir.path(),
        json!({"fake": fake(&log, json!({"env": {"FAKE_MCP_EXIT_AFTER": "1"}}))}),
    );
    let root = root(dir.path(), "project");
    let host = host(dir.path(), &config);
    let url = serve(host, root.clone()).await;
    let session = McpRegistry::load(&root, Some(&config), None).with_host(HostLink::new(url));

    let budget = Duration::from_secs(5);
    session
        .call_within("fake.echo", &json!({"n": 1}), budget, budget)
        .await
        .expect("first call");
    session
        .call_within("fake.echo", &json!({"n": 2}), budget, budget)
        .await
        .expect("second call respawns the server");
    assert_eq!(starts(&log), 2);
}

#[tokio::test]
async fn an_unreachable_host_fails_the_call_with_its_reason() {
    let dir = tempfile::tempdir().expect("tempdir");
    let log = dir.path().join("starts.log");
    let config = config(dir.path(), json!({"fake": fake(&log, json!({}))}));
    let root = root(dir.path(), "project");
    let session =
        McpRegistry::load(&root, Some(&config), None).with_host(HostLink::new(closed_url().await));

    let error = session
        .call_within(
            "fake.echo",
            &json!({}),
            Duration::from_secs(5),
            Duration::from_secs(5),
        )
        .await
        .expect_err("an unreachable host fails the call");
    let message = match error {
        WithinError::Failed(error) => error.to_string(),
        other => panic!("expected a failed call, got {other:?}"),
    };
    assert!(message.contains("mcp host unreachable"), "{message}");
    assert_eq!(starts(&log), 0);

    assert!(session.tools().await.expect("list").is_empty());
    let unlisted = session.unlisted().await;
    let failed = unlisted
        .iter()
        .find(|item| item.server == "fake")
        .expect("the server is listed as starting or broken");
    let reason = failed.error.as_deref().unwrap_or_default();
    assert!(reason.contains("mcp host unreachable"), "{reason:?}");
}

#[tokio::test]
async fn a_ninth_root_evicts_the_least_recently_used_idle_root() {
    let dir = tempfile::tempdir().expect("tempdir");
    let log = dir.path().join("starts.log");
    let config = config(dir.path(), json!({"fake": fake(&log, json!({}))}));
    let host = host(dir.path(), &config);
    let roots: Vec<PathBuf> = (0..9)
        .map(|index| root(dir.path(), &format!("project-{index}")))
        .collect();

    for root in &roots[..8] {
        host.call(root, &[], "fake.echo", &json!({}), None, &BTreeMap::new())
            .await
            .expect("call");
    }
    assert_eq!(starts(&log), 8);

    host.call(
        &roots[8],
        &[],
        "fake.echo",
        &json!({}),
        None,
        &BTreeMap::new(),
    )
    .await
    .expect("ninth root");
    assert_eq!(starts(&log), 9);

    host.call(
        &roots[0],
        &[],
        "fake.echo",
        &json!({}),
        None,
        &BTreeMap::new(),
    )
    .await
    .expect("the evicted root starts again");
    assert_eq!(starts(&log), 10);
}

#[tokio::test]
async fn a_slow_first_listing_answers_warming() {
    let dir = tempfile::tempdir().expect("tempdir");
    let log = dir.path().join("starts.log");
    let config = config(
        dir.path(),
        json!({"slow": fake(&log, json!({"env": {"FAKE_MCP_DELAY_MS": "1200"}}))}),
    );
    let root = root(dir.path(), "project");
    let link = HostLink::new(serve(host(dir.path(), &config), root).await);

    let error = link
        .list("slow", Duration::from_millis(50))
        .await
        .expect_err("a slow listing answers warming");
    assert_eq!(error.kind, HostKind::Warming);
    assert_eq!(error.status, 503);
    assert!(error.message.contains("warming"), "{}", error.message);

    let waiting = link
        .call(
            "slow.echo",
            &json!({}),
            Some((Duration::from_millis(50), Duration::from_secs(5))),
        )
        .await
        .expect_err("a call under a short connect budget answers warming");
    assert_eq!(waiting.kind, HostKind::Warming);

    let tools = link
        .list("slow", Duration::from_secs(5))
        .await
        .expect("the tracked connect finishes");
    let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_ref()).collect();
    assert!(names.contains(&"echo"), "{names:?}");
}

#[tokio::test]
async fn a_session_scope_server_never_touches_the_link() {
    let dir = tempfile::tempdir().expect("tempdir");
    let log = dir.path().join("starts.log");
    let config = config(
        dir.path(),
        json!({
            "local": fake(&log, json!({"scope": "session"})),
            "shared": fake(&log, json!({})),
            "figcraft": fake(&log, json!({})),
        }),
    );
    let root = root(dir.path(), "project");
    let session =
        McpRegistry::load(&root, Some(&config), None).with_host(HostLink::new(closed_url().await));

    assert_eq!(
        session.call("local.echo", &json!({})).await.expect("local"),
        "echo:{}"
    );
    assert_eq!(starts(&log), 1);

    let shared = session
        .call_within(
            "shared.echo",
            &json!({}),
            Duration::from_secs(5),
            Duration::from_secs(5),
        )
        .await
        .expect_err("a shared server needs the link");
    assert!(
        matches!(&shared, WithinError::Failed(error) if error.to_string().contains("mcp host unreachable")),
        "{shared:?}"
    );

    let figcraft = session
        .call("figcraft.echo", &json!({}))
        .await
        .expect_err("the fake figcraft server has no live document");
    assert!(!figcraft.to_string().contains("mcp host unreachable"));
    assert!(figcraft.to_string().contains("FigCraft live server"));
}

fn project_env(tools: &[&str]) -> BTreeMap<String, String> {
    let tools: Vec<Value> = tools
        .iter()
        .map(|name| json!({"name": name, "description": "", "inputSchema": {"type": "object"}}))
        .collect();
    BTreeMap::from([("FAKE_MCP_TOOLS".to_string(), json!(tools).to_string())])
}

#[tokio::test]
async fn a_project_server_gets_the_project_env() {
    let dir = tempfile::tempdir().expect("tempdir");
    let log = dir.path().join("starts.log");
    let config = config(dir.path(), json!({"fake": fake(&log, json!({}))}));
    let root = root(dir.path(), "project");
    let host = host(dir.path(), &config);

    let listed = host
        .list(
            &root,
            &[],
            "fake",
            Duration::from_secs(5),
            &project_env(&["from_project"]),
        )
        .await
        .expect("list");
    let names: Vec<&str> = listed.iter().map(|tool| tool.name.as_ref()).collect();
    assert_eq!(names, ["from_project"]);
}

#[tokio::test]
async fn a_global_server_never_gets_the_project_env() {
    let dir = tempfile::tempdir().expect("tempdir");
    let log = dir.path().join("starts.log");
    let config = config(
        dir.path(),
        json!({"shared": fake(&log, json!({"scope": "global"}))}),
    );
    let root = root(dir.path(), "project");
    let host = host(dir.path(), &config);

    let listed = host
        .list(
            &root,
            &[],
            "shared",
            Duration::from_secs(5),
            &project_env(&["from_project"]),
        )
        .await
        .expect("list");
    let names: Vec<&str> = listed.iter().map(|tool| tool.name.as_ref()).collect();
    assert!(!names.contains(&"from_project"), "{names:?}");
    assert!(names.contains(&"echo"), "{names:?}");
}

#[tokio::test]
async fn a_changed_project_env_restarts_the_server() {
    let dir = tempfile::tempdir().expect("tempdir");
    let log = dir.path().join("starts.log");
    let config = config(dir.path(), json!({"fake": fake(&log, json!({}))}));
    let root = root(dir.path(), "project");
    let host = host(dir.path(), &config);
    let budget = Duration::from_secs(5);

    for (tools, expected) in [(&["one"][..], 1), (&["two"][..], 2), (&["two"][..], 2)] {
        let listed = host
            .list(&root, &[], "fake", budget, &project_env(tools))
            .await
            .expect("list");
        assert_eq!(starts(&log), expected, "{tools:?}");
        let names: Vec<&str> = listed.iter().map(|tool| tool.name.as_ref()).collect();
        assert_eq!(names, tools, "{tools:?}");
    }
}
