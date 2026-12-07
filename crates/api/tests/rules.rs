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
async fn project_rules_round_trip_through_the_file() {
    let dir = tempdir().unwrap();
    let root = tempdir().unwrap();
    let router = build_router(state(dir.path()).await);
    let id = project(&router, root.path()).await;
    let uri = format!("/api/projects/{id}/rules");

    assert_eq!(json(get(&router, &uri).await).await["text"], "");

    let body = serde_json::json!({ "text": "# Rules\n\nBe brief." }).to_string();
    let saved = put(&router, &uri, &body).await;
    assert_eq!(saved.status(), StatusCode::OK);
    assert_eq!(
        std::fs::read_to_string(root.path().join("RULES.md")).unwrap(),
        "# Rules\n\nBe brief."
    );
    assert_eq!(
        json(get(&router, &uri).await).await["text"],
        "# Rules\n\nBe brief."
    );
}

#[tokio::test]
async fn project_rules_over_the_cap_are_refused_and_reads_are_cut() {
    let dir = tempdir().unwrap();
    let root = tempdir().unwrap();
    let router = build_router(state(dir.path()).await);
    let id = project(&router, root.path()).await;
    let uri = format!("/api/projects/{id}/rules");

    let at_cap = "a".repeat(8192);
    let accepted = put(
        &router,
        &uri,
        &serde_json::json!({ "text": at_cap }).to_string(),
    )
    .await;
    assert_eq!(accepted.status(), StatusCode::OK);
    assert_eq!(
        std::fs::metadata(root.path().join("RULES.md"))
            .unwrap()
            .len(),
        8192
    );

    let too_long = "a".repeat(8193);
    let refused = put(
        &router,
        &uri,
        &serde_json::json!({ "text": too_long }).to_string(),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(
        std::fs::metadata(root.path().join("RULES.md"))
            .unwrap()
            .len(),
        8192
    );

    std::fs::write(root.path().join("RULES.md"), "b".repeat(9000)).unwrap();
    let read = json(get(&router, &uri).await).await;
    let text = read["text"].as_str().unwrap();
    assert_eq!(text.len(), 8192 + 1 + "[Rules truncated at 8 KiB]".len());
    assert!(text.ends_with("[Rules truncated at 8 KiB]"));
}

#[tokio::test]
async fn project_rules_need_a_project() {
    let dir = tempdir().unwrap();
    let router = build_router(state(dir.path()).await);
    assert_eq!(
        get(&router, "/api/projects/missing/rules").await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        put(&router, "/api/projects/missing/rules", r#"{"text":"x"}"#)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn global_rules_round_trip_through_the_config_root() {
    let dir = tempdir().unwrap();
    let config_root = dir.path().join("config");
    std::fs::create_dir_all(&config_root).unwrap();
    let router = build_router(
        state(dir.path())
            .await
            .with_config_root(config_root.clone()),
    );

    assert_eq!(json(get(&router, "/api/rules").await).await["text"], "");

    let body = serde_json::json!({ "text": "# Global\n\nBe kind." }).to_string();
    assert_eq!(
        put(&router, "/api/rules", &body).await.status(),
        StatusCode::OK
    );
    assert_eq!(
        std::fs::read_to_string(config_root.join("RULES.md")).unwrap(),
        "# Global\n\nBe kind."
    );
    assert_eq!(
        json(get(&router, "/api/rules").await).await["text"],
        "# Global\n\nBe kind."
    );

    let at_cap = serde_json::json!({ "text": "a".repeat(8192) }).to_string();
    assert_eq!(
        put(&router, "/api/rules", &at_cap).await.status(),
        StatusCode::OK
    );
    let too_long = serde_json::json!({ "text": "a".repeat(8193) }).to_string();
    assert_eq!(
        put(&router, "/api/rules", &too_long).await.status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );

    std::fs::write(config_root.join("RULES.md"), "b".repeat(9000)).unwrap();
    let text = json(get(&router, "/api/rules").await).await["text"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(text.ends_with("[Rules truncated at 8 KiB]"), "{text}");
}

#[tokio::test]
async fn global_rules_need_a_config_root() {
    let dir = tempdir().unwrap();
    let router = build_router(state(dir.path()).await);
    assert_eq!(
        get(&router, "/api/rules").await.status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        put(&router, "/api/rules", r#"{"text":"x"}"#).await.status(),
        StatusCode::CONFLICT
    );
}
