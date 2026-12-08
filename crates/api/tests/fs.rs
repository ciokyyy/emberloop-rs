#![allow(clippy::unwrap_used, clippy::expect_used)]
use api::{build_router, AppState};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use emberloop_core::events::EventBus;
use std::path::Path;
use std::sync::Arc;
use store::{DataRoot, Project, ProjectsStore, SessionsStore};
use tempfile::tempdir;
use tower::ServiceExt;

async fn state(dir: &Path, roots: Option<&[&Path]>) -> AppState {
    let root = DataRoot::new(dir);
    let projects = ProjectsStore::load(root.projects_file()).await.unwrap();
    let sessions = SessionsStore::load(root.clone()).await.unwrap();
    let state = AppState::new(root, projects, sessions, Arc::new(EventBus::default()));
    if let Some(roots) = roots {
        state.settings.write().await.allowed_roots = roots
            .iter()
            .map(|root| root.display().to_string())
            .collect();
    }
    state
}

async fn get(router: &axum::Router, uri: &str) -> axum::response::Response {
    router
        .clone()
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap()
}

async fn post(router: &axum::Router, uri: &str, body: &str) -> axum::response::Response {
    router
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
        .unwrap()
}

async fn json(response: axum::response::Response) -> serde_json::Value {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn fs_guard_lists_inside_and_refuses_outside() {
    let dir = tempdir().unwrap();
    let allowed = tempdir().unwrap();
    let outside = tempdir().unwrap();
    std::fs::create_dir(allowed.path().join("sub")).unwrap();
    std::fs::create_dir(allowed.path().join(".hidden")).unwrap();
    std::fs::create_dir(allowed.path().join("repo")).unwrap();
    std::fs::create_dir(allowed.path().join("repo/.git")).unwrap();
    std::os::unix::fs::symlink(outside.path(), allowed.path().join("link")).unwrap();
    let state = state(dir.path(), Some(&[allowed.path()])).await;
    state
        .projects
        .insert(Project {
            id: "p".into(),
            name: "Repo".into(),
            root: allowed.path().join("repo"),
            tools: vec![],
            env: Default::default(),
        })
        .await
        .unwrap();
    let router = build_router(state);

    let roots = json(get(&router, "/api/fs").await).await;
    assert_eq!(roots[0]["path"], allowed.path().display().to_string());
    assert_eq!(
        roots[0]["name"],
        allowed.path().file_name().unwrap().to_str().unwrap()
    );

    let listed = json(
        get(
            &router,
            &format!("/api/fs?path={}", allowed.path().display()),
        )
        .await,
    )
    .await;
    let names: Vec<&str> = listed
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["link", "repo", "sub"]);
    let repo = listed
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["name"] == "repo")
        .unwrap();
    assert_eq!(repo["isGit"], true);
    assert_eq!(repo["isProject"], true);

    let hidden = json(
        get(
            &router,
            &format!("/api/fs?path={}&hidden=1", allowed.path().display()),
        )
        .await,
    )
    .await;
    assert!(hidden
        .as_array()
        .unwrap()
        .iter()
        .any(|entry| entry["name"] == ".hidden"));

    let dotdot = allowed
        .path()
        .join("..")
        .join(outside.path().file_name().unwrap());
    for path in [
        outside.path().to_path_buf(),
        dotdot,
        allowed.path().join("link"),
    ] {
        let refused = get(&router, &format!("/api/fs?path={}", path.display())).await;
        assert_eq!(
            refused.status(),
            StatusCode::FORBIDDEN,
            "{}",
            path.display()
        );
    }
}

#[tokio::test]
async fn fs_guard_mkdir_stays_inside() {
    let dir = tempdir().unwrap();
    let allowed = tempdir().unwrap();
    let outside = tempdir().unwrap();
    let router = build_router(state(dir.path(), Some(&[allowed.path()])).await);
    let parent = allowed.path().display().to_string();

    let created = post(
        &router,
        "/api/fs/mkdir",
        &format!(r#"{{"parent":"{parent}","name":"new"}}"#),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    assert!(allowed.path().join("new").is_dir());

    let again = post(
        &router,
        "/api/fs/mkdir",
        &format!(r#"{{"parent":"{parent}","name":"new"}}"#),
    )
    .await;
    assert_eq!(again.status(), StatusCode::CONFLICT);

    for name in ["../escape", "a/b", "..", "."] {
        let refused = post(
            &router,
            "/api/fs/mkdir",
            &format!(r#"{{"parent":"{parent}","name":"{name}"}}"#),
        )
        .await;
        assert_eq!(refused.status(), StatusCode::BAD_REQUEST, "{name}");
    }

    let nul = post(
        &router,
        "/api/fs/mkdir",
        &format!(r#"{{"parent":"{parent}","name":"a\u0000b"}}"#),
    )
    .await;
    assert_eq!(nul.status(), StatusCode::BAD_REQUEST);

    let file = allowed.path().join("file.txt");
    std::fs::write(&file, "x").unwrap();
    let not_a_folder = post(
        &router,
        "/api/fs/mkdir",
        &format!(r#"{{"parent":"{}","name":"x"}}"#, file.display()),
    )
    .await;
    assert_eq!(not_a_folder.status(), StatusCode::BAD_REQUEST);

    std::os::unix::fs::symlink(
        allowed.path().join("nowhere"),
        allowed.path().join("broken"),
    )
    .unwrap();
    let broken = post(
        &router,
        "/api/fs/mkdir",
        &format!(r#"{{"parent":"{parent}","name":"broken"}}"#),
    )
    .await;
    assert_eq!(broken.status(), StatusCode::CONFLICT);

    let refused = post(
        &router,
        "/api/fs/mkdir",
        &format!(r#"{{"parent":"{}","name":"x"}}"#, outside.path().display()),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn fs_guard_reads_allowed_roots_from_settings() {
    let dir = tempdir().unwrap();
    let router = build_router(state(dir.path(), None).await);
    let roots = json(get(&router, "/api/fs").await).await;
    let paths: Vec<&str> = roots
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["path"].as_str().unwrap())
        .collect();
    let home = std::env::var("HOME").unwrap();
    assert!(paths.contains(&format!("{home}/projects").as_str()));
    assert!(paths.contains(&"/srv"));
}
