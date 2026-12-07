#![allow(clippy::unwrap_used, clippy::expect_used)]
use api::{build_router, AppState};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use emberloop_core::events::EventBus;
use std::path::Path;
use std::sync::Arc;
use store::{DataRoot, ProjectsStore, SessionsStore};
use tempfile::{tempdir, tempdir_in};
use tower::ServiceExt;

async fn state(dir: &Path) -> AppState {
    let root = DataRoot::new(dir);
    let projects = ProjectsStore::load(root.projects_file()).await.unwrap();
    let sessions = SessionsStore::load(root.clone()).await.unwrap();
    AppState::new(root, projects, sessions, Arc::new(EventBus::default()))
}

async fn patch(router: &axum::Router, id: &str, body: &str) -> axum::response::Response {
    router
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/projects/{id}"))
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap()
}

async fn post(router: &axum::Router, body: &str) -> axum::response::Response {
    router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/projects")
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap()
}

async fn delete(router: &axum::Router, id: &str) -> axum::response::Response {
    router
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/projects/{id}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap()
}

async fn body(response: axum::response::Response) -> String {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

async fn json(response: axum::response::Response) -> serde_json::Value {
    serde_json::from_str(&body(response).await).unwrap()
}

#[tokio::test]
async fn project_tools_patch_validates_keeps_on_omit_and_clears_on_empty() {
    let dir = tempdir().unwrap();
    let router = build_router(state(dir.path()).await);

    let root = tempdir().unwrap();
    let created = post(
        &router,
        &format!(r#"{{"name":"P","root":"{}"}}"#, root.path().display()),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let created = json(created).await;
    let id = created["id"].as_str().unwrap().to_string();
    assert_eq!(created["tools"], serde_json::json!([]));

    let patched = patch(
        &router,
        &id,
        r#"{"tools":[{"name":"photocraft","url":"https://box.ts.net/mcp"},{"name":"docs","enabled":false}]}"#,
    )
    .await;
    assert_eq!(patched.status(), StatusCode::OK);
    assert_eq!(
        json(patched).await["tools"],
        serde_json::json!([
            {"name": "photocraft", "url": "https://box.ts.net/mcp", "enabled": true},
            {"name": "docs", "url": "", "enabled": false}
        ])
    );

    let renamed = patch(&router, &id, r#"{"name":"Renamed"}"#).await;
    assert_eq!(renamed.status(), StatusCode::OK);
    let renamed = json(renamed).await;
    assert_eq!(renamed["name"], "Renamed");
    assert_eq!(renamed["tools"].as_array().unwrap().len(), 2);

    let rejected = patch(&router, &id, r#"{"tools":[{"name":"PhotoCraft"}]}"#).await;
    assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        body(rejected).await,
        "project tools: name \"PhotoCraft\" is invalid"
    );

    let cleared = patch(&router, &id, r#"{"tools":[]}"#).await;
    assert_eq!(cleared.status(), StatusCode::OK);
    assert_eq!(json(cleared).await["tools"], serde_json::json!([]));
    let reloaded = ProjectsStore::load(DataRoot::new(dir.path()).projects_file())
        .await
        .unwrap();
    assert!(reloaded.get(&id).await.unwrap().tools.is_empty());
}

#[tokio::test]
async fn projects_root_check_refuses_missing_and_expands_tilde() {
    let dir = tempdir().unwrap();
    let router = build_router(state(dir.path()).await);

    let missing = dir.path().join("gone");
    let refused = post(
        &router,
        &format!(r#"{{"name":"P","root":"{}"}}"#, missing.display()),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::BAD_REQUEST);
    assert_eq!(body(refused).await, "Folder not found");

    let home = tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let folder = home.path().file_name().unwrap().to_str().unwrap();
    let created = post(
        &router,
        &format!(r#"{{"name":"Home","root":"~/{folder}"}}"#),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    assert_eq!(
        json(created).await["root"],
        home.path().display().to_string()
    );
}

#[tokio::test]
async fn projects_root_check_only_on_a_changed_root() {
    let dir = tempdir().unwrap();
    let router = build_router(state(dir.path()).await);
    let root = tempdir().unwrap();
    let root_text = root.path().display().to_string();

    let created = post(&router, &format!(r#"{{"name":"P","root":"{root_text}"}}"#)).await;
    let id = json(created).await["id"].as_str().unwrap().to_string();

    root.close().unwrap();
    let renamed = patch(
        &router,
        &id,
        &format!(r#"{{"name":"Renamed","root":"{root_text}"}}"#),
    )
    .await;
    assert_eq!(renamed.status(), StatusCode::OK);
    assert_eq!(json(renamed).await["name"], "Renamed");

    let moved = tempdir().unwrap();
    let moved_text = moved.path().display().to_string();
    let changed = patch(&router, &id, &format!(r#"{{"root":"{moved_text}"}}"#)).await;
    assert_eq!(changed.status(), StatusCode::OK);
    assert_eq!(json(changed).await["root"], moved_text);

    let refused = patch(
        &router,
        &id,
        &format!(r#"{{"root":"{}"}}"#, dir.path().join("gone").display()),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::BAD_REQUEST);
    assert_eq!(body(refused).await, "Folder not found");
}

#[tokio::test]
async fn delete_project_keeps_its_sessions_and_refuses_a_running_one() {
    let dir = tempdir().unwrap();
    let state = state(dir.path()).await;
    let router = build_router(state.clone());
    let root = tempdir().unwrap();
    let created = post(
        &router,
        &format!(r#"{{"name":"P","root":"{}"}}"#, root.path().display()),
    )
    .await;
    let id = json(created).await["id"].as_str().unwrap().to_string();
    std::fs::write(root.path().join("keep.txt"), "keep").unwrap();
    state
        .sessions
        .insert(store::SessionMeta {
            id: "s1".into(),
            project_id: id.clone(),
            title: "S".into(),
            ..Default::default()
        })
        .await
        .unwrap();

    state.steers.queue("s1").set_turn_active(true).await;
    let refused = delete(&router, &id).await;
    assert_eq!(refused.status(), StatusCode::CONFLICT);
    assert_eq!(body(refused).await, "Stop its running Sessions first");

    state.steers.queue("s1").set_turn_active(false).await;
    let deleted = delete(&router, &id).await;
    assert_eq!(deleted.status(), StatusCode::OK);
    assert!(state.sessions.get("s1").await.is_some());
    assert!(state.projects.get(&id).await.is_none());
    assert!(root.path().join("keep.txt").exists());
}
