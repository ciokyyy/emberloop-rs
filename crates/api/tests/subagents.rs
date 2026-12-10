#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Route smoke tests for `POST /api/sessions/{id}/subagents`: status codes and JSON shapes
//! through the real router. The Supervisor's state machine is `crates/api/tests/supervision.rs`.
use api::routes::PromptImageDto;
use api::{build_router, AppState, SessionDriver};
use async_trait::async_trait;
use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
};
use emberloop_core::events::{EventBus, EventKind};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use store::{DataRoot, Project, ProjectsStore, SessionMeta, SessionsStore};
use tower::ServiceExt;

#[derive(Default)]
struct Driver {
    prompts: Mutex<Vec<String>>,
    cancelled: Mutex<Vec<String>>,
    configured: Mutex<Vec<(String, String, Option<String>)>>,
    outcomes: Mutex<std::collections::VecDeque<Result<(), String>>>,
    sessions: Option<SessionsStore>,
}
#[async_trait]
impl SessionDriver for Driver {
    async fn prompt(&self, _: &str, text: &str, _: Vec<PromptImageDto>) -> Result<(), String> {
        self.prompts.lock().unwrap().push(text.into());
        if let Some(next) = self.outcomes.lock().unwrap().pop_front() {
            return next;
        }
        Ok(())
    }
    async fn wake(&self, _: &str, text: &str, _: Vec<PromptImageDto>) -> Result<(), String> {
        self.prompts.lock().unwrap().push(text.into());
        Ok(())
    }
    async fn cancel(&self, id: &str) -> Result<(), String> {
        self.cancelled.lock().unwrap().push(id.into());
        Ok(())
    }
    async fn connect(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
    async fn configure_model(
        &self,
        id: &str,
        model: &str,
        effort: Option<&str>,
    ) -> Result<(), String> {
        if let Some(sessions) = &self.sessions {
            sessions.get(id).await.ok_or("Session not found")?;
        }
        self.configured
            .lock()
            .unwrap()
            .push((id.into(), model.into(), effort.map(Into::into)));
        Ok(())
    }
}

struct Listed;

#[async_trait]
impl api::models::Source for Listed {
    fn name(&self) -> &'static str {
        "agy"
    }
    async fn fetch(&self) -> Result<Vec<api::models::ModelEntry>, api::models::CatalogueError> {
        Ok(["gemini-3.8-flash", "claude-opus-5-5"]
            .into_iter()
            .map(|id| api::models::ModelEntry {
                id: id.into(),
                provider: "agy".into(),
                label: id.into(),
                kind: "chat".into(),
                efforts: vec!["low".into(), "medium".into(), "high".into()],
                image_input: true,
                context_window: 1_048_576,
                source: "agy".into(),
                stale: false,
                updated_at: 0,
            })
            .collect())
    }
}

async fn setup(path: &std::path::Path) -> (AppState, Arc<Driver>) {
    let root = DataRoot::new(path.join("data"));
    let projects = ProjectsStore::load(root.projects_file()).await.unwrap();
    projects
        .insert(Project {
            id: "p".into(),
            name: "Project".into(),
            root: path.into(),
            tools: Vec::new(),
            env: Default::default(),
        })
        .await
        .unwrap();
    let sessions = SessionsStore::load(root.clone()).await.unwrap();
    sessions
        .insert(SessionMeta {
            id: "parent".into(),
            project_id: "p".into(),
            ..SessionMeta::default()
        })
        .await
        .unwrap();
    std::fs::write(path.join("ticket.md"), "# Required behavior").unwrap();
    std::fs::write(path.join("next.md"), "# Next ticket").unwrap();
    let driver = Arc::new(Driver {
        sessions: Some(sessions.clone()),
        ..Driver::default()
    });
    let models = Arc::new(api::models::ModelCatalogue::new(
        root.model_catalogue_file(),
        vec![Arc::new(Listed)],
    ));
    models.refresh().await.unwrap();
    let state = AppState::new(root, projects, sessions, Arc::new(EventBus::default()))
        .with_driver(driver.clone())
        .with_models(models);
    (state, driver)
}

async fn call(state: &AppState, id: &str, value: Value) -> (StatusCode, Value) {
    let response = build_router(state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/sessions/{id}/subagents"))
                .header("content-type", "application/json")
                .body(Body::from(value.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    (
        status,
        serde_json::from_slice(&body)
            .unwrap_or_else(|_| json!({"error": String::from_utf8_lossy(&body)})),
    )
}

async fn spawn(state: &AppState, role: &str, ticket: &str) -> String {
    let (status, body) = call(
        state,
        "parent",
        json!({"action":"spawn", "role": role, "ticketPath":ticket, "startingPoint":"abc123"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["id"].as_str().unwrap().into()
}

fn write_persona(dir: &std::path::Path, name: &str) {
    let agents = dir.join(".agents/agents");
    std::fs::create_dir_all(&agents).unwrap();
    std::fs::write(
        agents.join(format!("{name}.md")),
        format!("---\nname: {name}\ndescription: {name} persona\n---\nYou are {name}.\n"),
    )
    .unwrap();
}

async fn post(state: &AppState, uri: &str, body: Value) -> StatusCode {
    build_router(state.clone())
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
        .status()
}

async fn goldfish(state: &AppState, persona: &str, extra: Value) -> (StatusCode, Value) {
    let mut body = json!({"action":"spawn","role":"goldfish","persona":persona,"text":"review"});
    body.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    call(state, "parent", body).await
}

async fn spawn_batch(state: &AppState, role: &str, text: &str, batch: &str) -> (StatusCode, Value) {
    call(
        state,
        "parent",
        json!({"action":"spawn","role":role,"text":text,"batch":batch}),
    )
    .await
}

#[tokio::test]
async fn reviewers_persist_across_tickets_and_each_submit_delivers_including_identical_reports() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _) = setup(dir.path()).await;
    let id = spawn(&state, "spec", "ticket.md").await;
    let child = state.sessions.get(&id).await.unwrap();
    assert!(
        child.created_at > 1_000_000_000_000,
        "Session timestamps use milliseconds"
    );
    assert!(child.last_used_at.unwrap() >= child.created_at);
    assert_ne!(id, spawn(&state, "standards", "ticket.md").await);
    assert_eq!(id, spawn(&state, "spec", "next.md").await);
    state.steers.queue("parent").set_turn_active(true).await;
    for _ in 0..3 {
        let (status, _) = call(&state, &id, json!({"action":"submit","status":" done ","report":"Missing test","summary":"Needs\n test"})).await;
        assert_eq!(status, StatusCode::OK);
    }
    let entries = state.steers.queue("parent").entries().await;
    assert_eq!(entries.len(), 3);
    assert_ne!(entries[0].id, entries[1].id);
    assert_ne!(entries[1].id, entries[2].id);
    let report = entries[0].report.as_ref().unwrap();
    assert_eq!(report.ticket_path, "next.md");
    assert_eq!(report.summary, "Needs test");
    let events = state
        .get_event_log("parent")
        .await
        .unwrap()
        .kind_tail(&EventKind::SteerQueued, 10)
        .await
        .unwrap();
    assert_eq!(events.len(), 3);
    assert_eq!(events[0].data["report"]["sessionId"], id);
    let (status, results) = call(&state, "parent", json!({"action":"result","id":id})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(results["reports"].as_array().unwrap().len(), 3);
    let sessions = SessionsStore::load(state.data_root.clone()).await.unwrap();
    assert!(sessions.get(&id).await.is_some());
}

#[tokio::test]
async fn design_reviewer_is_its_own_persistent_reviewer_on_its_own_model() {
    let dir = tempfile::tempdir().unwrap();
    let (state, driver) = setup(dir.path()).await;
    state.settings.write().await.design_reviewer =
        api::state::FallbackLadder::single("claude-opus-5-5", Some("high".into()));
    let id = spawn(&state, "design", "ticket.md").await;
    let child = state.sessions.get(&id).await.unwrap();
    assert_eq!(child.title, "Design reviewer");
    assert_eq!(child.model, "claude-opus-5-5");
    assert_eq!(child.reviewer.as_ref().unwrap().role, "design");
    assert_ne!(id, spawn(&state, "spec", "ticket.md").await);
    assert_eq!(id, spawn(&state, "design", "next.md").await);
    assert_eq!(driver.prompts.lock().unwrap().len(), 3);
    let (status, body) = call(
        &state,
        "parent",
        json!({"action":"spawn","role":"design","tier":"top","ticketPath":"ticket.md","startingPoint":"abc123"}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}

#[tokio::test]
async fn invalid_submits_do_not_deliver_and_unicode_limits_count_characters() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _) = setup(dir.path()).await;
    let id = spawn(&state, "spec", "ticket.md").await;
    for body in [
        json!({"action":"submit","status":"pass"}),
        json!({"action":"submit","status":"done","report":"é".repeat(12001)}),
        json!({"action":"submit","status":"done","summary":"🦀".repeat(1001)}),
    ] {
        assert_eq!(call(&state, &id, body).await.0, StatusCode::BAD_REQUEST);
    }
    assert!(state.steers.queue("parent").entries().await.is_empty());
    assert_eq!(
        call(&state, "parent", json!({"action":"submit","status":"done"}))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(call(&state, &id, json!({"action":"submit","status":"done","report":"é".repeat(12000),"summary":"🦀".repeat(1000)})).await.0, StatusCode::OK);
    let entry = state.steers.queue("parent").entries().await.pop().unwrap();
    assert_eq!(entry.state, emberloop_core::steer::SteerState::Delivered);
}

#[tokio::test]
async fn creation_defaults_are_not_reapplied_and_other_parents_cannot_control_reviewers() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _) = setup(dir.path()).await;
    let id = spawn(&state, "spec", "ticket.md").await;
    state.settings.write().await.spec_reviewer =
        api::state::FallbackLadder::single("unknown", None);
    assert_eq!(id, spawn(&state, "spec", "next.md").await);
    assert_eq!(
        state.sessions.get(&id).await.unwrap().model,
        "gemini-3.8-flash"
    );
    state
        .sessions
        .insert(SessionMeta {
            id: "other".into(),
            project_id: "p".into(),
            ..SessionMeta::default()
        })
        .await
        .unwrap();
    assert_eq!(
        call(&state, "other", json!({"action":"result","id":id}))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&state, "other", json!({"action":"stop","id":id}))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(call(&state, "other", json!({"action":"spawn","role":"spec","ticketPath":"ticket.md","startingPoint":"abc123"})).await.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn batch_names_are_validated_and_batches_seal_with_the_turn() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _) = setup(dir.path()).await;
    for batch in [json!("   "), json!("x".repeat(65)), json!("bad\nname")] {
        let (status, body) = call(
            &state,
            "parent",
            json!({"action":"spawn","role":"worker","text":"work","batch":batch}),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    }

    state.steers.queue("parent").set_turn_active(true).await;
    let first = spawn_batch(&state, "worker", "first", "fleet").await;
    assert_eq!(first.0, StatusCode::OK);
    state.steers.queue("parent").set_turn_active(false).await;
    let (status, body) = call(
        &state,
        "parent",
        json!({"action":"spawn","role":"worker","text":"late","batch":"fleet"}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(body.to_string().contains("sealed"), "{body}");
}

#[tokio::test]
async fn goldfish_spawn_validates_persona_and_tier() {
    let dir = tempfile::tempdir().unwrap();
    let (state, driver) = setup(dir.path()).await;
    write_persona(dir.path(), "elephant");
    write_persona(dir.path(), "critic");

    let (status, body) = goldfish(&state, "nobody", json!({})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let message = body.to_string();
    assert!(message.contains("nobody"), "{message}");
    assert!(
        message.contains("elephant") && message.contains("critic"),
        "{message}"
    );
    let missing = call(
        &state,
        "parent",
        json!({"action":"spawn","role":"goldfish","text":"review"}),
    )
    .await;
    assert_eq!(missing.0, StatusCode::BAD_REQUEST);
    let on_worker = call(
        &state,
        "parent",
        json!({"action":"spawn","role":"worker","text":"x","persona":"elephant"}),
    )
    .await;
    assert_eq!(on_worker.0, StatusCode::BAD_REQUEST);
    let (bad_tier, _) = goldfish(&state, "elephant", json!({"tier":"huge"})).await;
    assert_eq!(bad_tier, StatusCode::BAD_REQUEST);
    assert!(driver.prompts.lock().unwrap().is_empty());

    let (status, body) = goldfish(&state, "elephant", json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["role"], "goldfish");
    assert_eq!(body["tier"], "mid");
    let id = body["id"].as_str().unwrap();
    let meta = state.sessions.get(id).await.unwrap();
    assert_eq!(meta.title, "Goldfish (elephant)");
    let assignment = meta.reviewer.unwrap();
    assert_eq!(assignment.role, "goldfish");
    assert_eq!(assignment.persona.as_deref(), Some("elephant"));
    for tier in ["smol", "mid", "top"] {
        let (status, body) = goldfish(&state, "critic", json!({"tier":tier,"title":"T"})).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["tier"], tier);
    }
}

#[tokio::test]
async fn goldfish_rejects_follow_up_through_all_three_entry_points() {
    let dir = tempfile::tempdir().unwrap();
    let (state, driver) = setup(dir.path()).await;
    write_persona(dir.path(), "elephant");
    let (_, body) = goldfish(&state, "elephant", json!({})).await;
    let id = body["id"].as_str().unwrap().to_string();
    let before = driver.prompts.lock().unwrap().len();

    let steer = call(
        &state,
        "parent",
        json!({"action":"steer","id":id,"text":"more"}),
    )
    .await;
    assert_eq!(steer.0, StatusCode::BAD_REQUEST);
    assert_eq!(
        post(
            &state,
            &format!("/api/sessions/{id}/prompt"),
            json!({"text":"more"})
        )
        .await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        post(
            &state,
            &format!("/api/sessions/{id}/steer"),
            json!({"text":"more"})
        )
        .await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(driver.prompts.lock().unwrap().len(), before);
}
