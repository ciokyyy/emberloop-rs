#![allow(clippy::unwrap_used, clippy::expect_used)]
use api::{build_router, AppState};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use emberloop_core::events::EventBus;
use std::path::Path;
use std::sync::Arc;
use store::{DataRoot, ProjectsStore, SessionsStore};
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

async fn put(router: &axum::Router, uri: &str, body: &str) -> axum::response::Response {
    router
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(uri)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap()
}

async fn json(response: axum::response::Response) -> serde_json::Value {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

async fn project(router: &axum::Router, root: &Path) -> String {
    let created = json(
        router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/projects")
                    .header("content-type", "application/json")
                    .body(Body::from(format!(
                        r#"{{"name":"R","root":"{}"}}"#,
                        root.display()
                    )))
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    created["id"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn project_env_sets_removes_and_only_reads_names() {
    let dir = tempdir().unwrap();
    let root = tempdir().unwrap();
    let router = build_router(state(dir.path()).await);
    let id = project(&router, root.path()).await;
    let uri = format!("/api/projects/{id}/env");

    assert_eq!(
        json(get(&router, &uri).await).await["names"],
        serde_json::json!([])
    );

    let saved = put(
        &router,
        &uri,
        r#"{"set":{"TOKEN":"s3cret-value","PORT":"8080"},"remove":[]}"#,
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    let saved = json(saved).await;
    assert_eq!(saved["names"], serde_json::json!(["PORT", "TOKEN"]));
    assert!(!saved.to_string().contains("s3cret-value"));

    let listed = get(&router, &uri).await;
    assert_eq!(listed.status(), StatusCode::OK);
    let listed = json(listed).await;
    assert_eq!(listed["names"], serde_json::json!(["PORT", "TOKEN"]));
    assert!(!listed.to_string().contains("s3cret-value"));

    let changed = json(
        put(
            &router,
            &uri,
            r#"{"set":{"TOKEN":"other"},"remove":["PORT"]}"#,
        )
        .await,
    )
    .await;
    assert_eq!(changed["names"], serde_json::json!(["TOKEN"]));

    let stored = std::fs::read_to_string(dir.path().join("projects.json")).unwrap();
    assert!(!stored.contains("s3cret-value"));
    assert!(stored.contains("other"));
}

#[tokio::test]
async fn project_env_rejects_a_bad_name_and_an_unknown_project() {
    let dir = tempdir().unwrap();
    let root = tempdir().unwrap();
    let router = build_router(state(dir.path()).await);
    let id = project(&router, root.path()).await;
    let uri = format!("/api/projects/{id}/env");

    let bad = put(&router, &uri, r#"{"set":{"A-B":"x"},"remove":[]}"#).await;
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
    let bad = put(&router, &uri, r#"{"set":{"1X":"x"},"remove":[]}"#).await;
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);

    let missing = "/api/projects/nope/env";
    assert_eq!(get(&router, missing).await.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        put(&router, missing, r#"{"set":{},"remove":[]}"#)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
}
