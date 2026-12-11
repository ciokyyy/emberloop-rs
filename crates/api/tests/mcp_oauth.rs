#![allow(clippy::unwrap_used, clippy::expect_used)]
use api::{build_router, AppState};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::post;
use axum::Json;
use emberloop_core::events::EventBus;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;
use store::{DataRoot, ProjectsStore, SessionsStore};
use tempfile::tempdir;
use tower::ServiceExt;

async fn authority() -> String {
    let router = axum::Router::new()
        .route(
            "/register",
            post(|| async {
                Json(json!({"client_id": "cid", "redirect_uris": ["http://unused"]}))
            }),
        )
        .route(
            "/token",
            post(|| async {
                Json(json!({
                    "access_token": "access-1",
                    "token_type": "Bearer",
                    "refresh_token": "refresh-1",
                    "expires_in": 3600
                }))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    origin
}

async fn app(dir: &Path, config: &Path, servers: Value) -> (axum::Router, AppState) {
    std::fs::write(
        config.join("mcp.json"),
        json!({ "mcpServers": servers }).to_string(),
    )
    .unwrap();
    let root = DataRoot::new(dir);
    let projects = ProjectsStore::load(root.projects_file()).await.unwrap();
    let sessions = SessionsStore::load(root.clone()).await.unwrap();
    let state = AppState::new(root, projects, sessions, Arc::new(EventBus::default()))
        .with_config_root(config);
    (build_router(state.clone()), state)
}

async fn send(router: &axum::Router, method: &str, uri: &str) -> (StatusCode, String) {
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(uri)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}

#[tokio::test]
async fn login_needs_a_base_url_and_a_url_entry_that_can_log_in() {
    let dir = tempdir().unwrap();
    let config = tempdir().unwrap();
    let (router, state) = app(
        dir.path(),
        config.path(),
        json!({
            "plain": {"url": "https://a.example/mcp"},
            "local": {"command": "tool"},
            "legacy": {"url": "https://a.example/sse", "transport": "sse"},
            "pasted": {"url": "https://a.example/mcp", "headers": {"authorization": "Bearer x"}}
        }),
    )
    .await;

    let (status, body) = send(&router, "POST", "/api/mcp/servers/plain/login").await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(
        body,
        "Set Base URL in Settings before logging in to an MCP server."
    );

    state.settings.write().await.base_url = "https://agent.example.com".into();
    for name in ["local", "legacy", "pasted"] {
        let (status, _) = send(&router, "POST", &format!("/api/mcp/servers/{name}/login")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{name}");
    }
    let (status, _) = send(&router, "POST", "/api/mcp/servers/nope/login").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(&router, "POST", "/api/mcp/servers/../login").await;
    assert_ne!(status, StatusCode::OK);
    assert!(!config.path().join("mcp-auth").exists());
}

#[tokio::test]
async fn a_login_runs_from_the_button_to_the_callback_and_back_out() {
    let origin = authority().await;
    let dir = tempdir().unwrap();
    let config = tempdir().unwrap();
    let (router, state) = app(
        dir.path(),
        config.path(),
        json!({"demo": {"url": format!("{origin}/mcp")}}),
    )
    .await;
    state.settings.write().await.base_url = "https://agent.example.com/".into();
    let token_file = config.path().join("mcp-auth/demo.json");

    let (status, body) = send(&router, "POST", "/api/mcp/servers/demo/login").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let url = serde_json::from_str::<Value>(&body).unwrap()["url"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        url.contains("redirect_uri=https%3A%2F%2Fagent.example.com%2Fapi%2Fmcp%2Foauth%2Fcallback"),
        "{url}"
    );
    let csrf = reqwest::Url::parse(&url)
        .unwrap()
        .query_pairs()
        .find(|(key, _)| key == "state")
        .unwrap()
        .1
        .into_owned();
    assert!(!token_file.exists());

    let (status, page) = send(
        &router,
        "GET",
        &format!("/api/mcp/oauth/callback?code=abc&state={csrf}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert!(page.contains("Logged in to demo."), "{page}");
    assert!(token_file.exists());
    assert!(!std::fs::read_to_string(config.path().join("mcp.json"))
        .unwrap()
        .contains("access-1"));

    let (status, again) = send(
        &router,
        "GET",
        &format!("/api/mcp/oauth/callback?code=abc&state={csrf}"),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{again}");

    for _ in 0..2 {
        let (status, _) = send(&router, "DELETE", "/api/mcp/servers/demo/login").await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert!(!token_file.exists());
    }
}

#[tokio::test]
async fn the_callback_stores_nothing_for_an_unknown_state_and_escapes_provider_text() {
    let dir = tempdir().unwrap();
    let config = tempdir().unwrap();
    let (router, _) = app(dir.path(), config.path(), json!({})).await;

    let (status, page) = send(&router, "GET", "/api/mcp/oauth/callback?code=x&state=nope").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(page.contains("unknown or expired"), "{page}");

    let (status, page) = send(
        &router,
        "GET",
        "/api/mcp/oauth/callback?error=access_denied&error_description=%3Cscript%3Ealert(1)%3C%2Fscript%3E",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        page.contains("&lt;script&gt;") && !page.contains("<script>"),
        "{page}"
    );
    assert!(!config.path().join("mcp-auth").exists());
}

#[tokio::test]
async fn a_changed_url_or_a_removed_server_drops_its_tokens() {
    let dir = tempdir().unwrap();
    let config = tempdir().unwrap();
    let (router, _) = app(
        dir.path(),
        config.path(),
        json!({"demo": {"url": "https://a.example/mcp"}}),
    )
    .await;
    let token_file = config.path().join("mcp-auth/demo.json");
    let seed = || {
        std::fs::create_dir_all(token_file.parent().unwrap()).unwrap();
        std::fs::write(&token_file, "{}").unwrap();
    };

    seed();
    let patch = |url: &str| {
        Request::builder()
            .method("PATCH")
            .uri("/api/mcp/servers/demo")
            .header("content-type", "application/json")
            .body(Body::from(json!({"url": url}).to_string()))
            .unwrap()
    };
    let same = router
        .clone()
        .oneshot(patch("https://a.example/mcp"))
        .await
        .unwrap();
    assert_eq!(same.status(), StatusCode::OK);
    assert!(token_file.exists(), "the same url keeps its tokens");
    let moved = router
        .clone()
        .oneshot(patch("https://b.example/mcp"))
        .await
        .unwrap();
    assert_eq!(moved.status(), StatusCode::OK);
    assert!(!token_file.exists(), "another url drops them");

    seed();
    let (status, _) = send(&router, "DELETE", "/api/mcp/servers/demo").await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(!token_file.exists());
}
