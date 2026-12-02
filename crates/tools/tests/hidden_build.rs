#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::sync::{Arc, Mutex};

use axum::extract::{OriginalUri, State};
use axum::http::StatusCode;
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{json, Value};
use tools::{McpServer, ToolConfig, Toolbox};

fn toolbox_with(dir: &std::path::Path, config: ToolConfig) -> Arc<Toolbox> {
    Arc::new(
        Toolbox::new(ToolConfig {
            spill_dir: dir.join("spill"),
            ..config
        })
        .expect("toolbox"),
    )
}

type Seen = Arc<Mutex<Vec<(String, Value)>>>;
type StubState = (Seen, u16, &'static str);

struct Stub {
    url: String,
    seen: Arc<Mutex<Vec<(String, Value)>>>,
}

/// A Session server that records every POST and answers `(status, body)`.
async fn stub(status: u16, body: &'static str) -> Stub {
    let seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let state = (seen.clone(), status, body);
    let app = Router::new()
        .route(
            "/api/sessions/build-1/build",
            post(
                |State((seen, status, body)): State<StubState>,
                 OriginalUri(uri): OriginalUri,
                 Json(value): Json<Value>| async move {
                    seen.lock().unwrap().push((uri.path().to_string(), value));
                    (StatusCode::from_u16(status).unwrap(), body)
                },
            ),
        )
        .with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Stub {
        url: format!("http://{addr}/api/sessions/build-1"),
        seen,
    }
}

#[tokio::test]
async fn build_is_absent_from_every_tool_list_and_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let toolbox = toolbox_with(
        dir.path(),
        ToolConfig::new(dir.path(), dir.path().join("spill")),
    );
    let names: Vec<String> = McpServer::new(toolbox.clone())
        .tools()
        .into_iter()
        .map(|tool| tool.name.to_string())
        .collect();
    assert!(!names.contains(&"build".into()), "{names:?}");
    assert!(
        !prompts::PROMPT_IDS.iter().any(|id| id.contains("build")),
        "a prompt names the hidden tool"
    );

    let out = toolbox
        .call(
            "execute",
            &json!({"code": "import tools\nprint(tools.search(''))\nprint(tools.help('build'))"}),
        )
        .await
        .expect("execute");
    let (search, help) = out.split_once("\nunknown tool").expect("help line");
    for line in search.lines() {
        let name = line.split('(').next().unwrap_or_default();
        assert_ne!(name, "build", "tools.search lists it: {line}");
    }
    let available = help.split("available: ").nth(1).expect("available list");
    assert!(
        !available.split(", ").any(|name| name == "build"),
        "tools.help lists it: {available}"
    );
}

#[tokio::test]
async fn build_posts_the_spec_and_prints_the_table() {
    let dir = tempfile::tempdir().unwrap();
    let server = stub(200, "1 tickets: 1 todo").await;
    let toolbox = toolbox_with(
        dir.path(),
        ToolConfig {
            session_url: Some(server.url.clone()),
            ..ToolConfig::new(dir.path(), dir.path().join("spill"))
        },
    );

    let out = toolbox
        .call(
            "execute",
            &json!({"code": "import tools\nprint(tools.call('build', spec='demo'))"}),
        )
        .await
        .expect("execute");
    assert!(out.contains("1 tickets: 1 todo"), "{out}");
    let seen = server.seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].0, "/api/sessions/build-1/build");
    assert_eq!(seen[0].1, json!({"spec": "demo"}));
}

#[tokio::test]
async fn build_comes_back_as_status_and_body() {
    let dir = tempfile::tempdir().unwrap();
    let server = stub(400, "no ticket with frontmatter in /p/.scratch/demo/issues").await;
    let toolbox = toolbox_with(
        dir.path(),
        ToolConfig {
            session_url: Some(server.url.clone()),
            ..ToolConfig::new(dir.path(), dir.path().join("spill"))
        },
    );

    let out = toolbox
        .call(
            "execute",
            &json!({"code": "import tools\ntry:\n    tools.call('build', spec='demo')\nexcept tools.ToolError as error:\n    print(error)"}),
        )
        .await
        .expect("execute");
    assert!(
        out.contains("400: no ticket with frontmatter in /p/.scratch/demo/issues"),
        "{out}"
    );
}

#[tokio::test]
async fn build_rejects_arguments_other_than_spec_and_end() {
    let dir = tempfile::tempdir().unwrap();
    let toolbox = toolbox_with(
        dir.path(),
        ToolConfig {
            session_url: Some("http://127.0.0.1:1/api/sessions/build-1".into()),
            ..ToolConfig::new(dir.path(), dir.path().join("spill"))
        },
    );
    let error = toolbox
        .call("build", &json!({"spec": "demo", "bogus": 1}))
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("spec") && error.contains("end"), "{error}");
}

#[tokio::test]
async fn a_worker_cannot_claim_a_spec() {
    let dir = tempfile::tempdir().unwrap();
    let toolbox = toolbox_with(
        dir.path(),
        ToolConfig {
            session_url: Some("http://127.0.0.1:1/api/sessions/worker".into()),
            subagent_role: Some("worker".into()),
            ..ToolConfig::new(dir.path(), dir.path().join("spill"))
        },
    );
    let error = toolbox
        .call("build", &json!({"spec": "demo"}))
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("subagent"), "{error}");
}
