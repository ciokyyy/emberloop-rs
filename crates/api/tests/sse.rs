#![allow(clippy::unwrap_used, clippy::expect_used)]
use api::sse::{session_events_handler, status_events_handler, EventsQuery};
use api::AppState;
use axum::body::Body;
use axum::extract::{Query, State};
use axum::response::IntoResponse;
use emberloop_core::events::{EventBus, EventKind, SessionEvent};
use futures::StreamExt;
use std::sync::Arc;
use std::time::Duration;
use store::{DataRoot, ProjectsStore, SessionsStore};
use tempfile::tempdir;

async fn state(dir: &tempfile::TempDir) -> AppState {
    let data_root = DataRoot::new(dir.path());
    let projects = ProjectsStore::load(data_root.projects_file())
        .await
        .unwrap();
    let sessions = SessionsStore::load(data_root.clone()).await.unwrap();
    AppState::new(data_root, projects, sessions, Arc::new(EventBus::default()))
}

fn event(seq: u64) -> SessionEvent {
    SessionEvent::new("s1", seq, EventKind::Status, serde_json::json!({}))
}

/// A Notice is a block of its own, so a window of N blocks holds N of them.
fn block_event() -> SessionEvent {
    SessionEvent::new("s1", 0, EventKind::Notice, serde_json::json!({}))
}

async fn seqs(body: Body, count: usize) -> Vec<u64> {
    let mut stream = body.into_data_stream();
    let mut text = String::new();
    while text.matches("\n\n").count() < count {
        let chunk = tokio::time::timeout(Duration::from_secs(2), stream.next())
            .await
            .expect("stream stalled")
            .expect("stream ended")
            .unwrap();
        text.push_str(&String::from_utf8_lossy(&chunk));
    }
    text.lines()
        .filter_map(|line| line.strip_prefix("data:"))
        .map(|json| {
            serde_json::from_str::<SessionEvent>(json.trim())
                .unwrap()
                .seq
        })
        .collect()
}

#[tokio::test]
async fn replay_then_live_has_no_gap_and_no_duplicate() {
    let dir = tempdir().unwrap();
    let state = state(&dir).await;
    let log = state.get_event_log("s1").await.unwrap();
    for _ in 0..3 {
        log.append(event(0)).await.unwrap();
    }
    let response = session_events_handler(
        state.clone(),
        "s1".into(),
        Query(EventsQuery {
            after: Some(1),
            limit: None,
        }),
    )
    .await
    .into_response();

    state.event_bus.publish(event(3));
    state.event_bus.publish(event(4));

    assert_eq!(seqs(response.into_body(), 3).await, vec![2, 3, 4]);
}

#[tokio::test]
async fn an_unsequenced_event_is_stored_and_delivered_with_its_number() {
    let dir = tempdir().unwrap();
    let state = state(&dir).await;
    state
        .sessions
        .insert(store::SessionMeta {
            id: "s1".into(),
            ..store::SessionMeta::default()
        })
        .await
        .unwrap();
    let _persister = api::persist::spawn_persister(state.clone());
    let response = session_events_handler(
        state.clone(),
        "s1".into(),
        Query(EventsQuery {
            after: Some(0),
            limit: None,
        }),
    )
    .await
    .into_response();

    state.event_bus.publish(event(0));

    let delivered = seqs(response.into_body(), 1).await;
    assert!(delivered[0] > 0, "{delivered:?}");
    let stored = state.get_event_log("s1").await.unwrap();
    assert_eq!(stored.replay(None).await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_first_load_asks_for_the_tail_window_only() {
    let dir = tempdir().unwrap();
    let state = state(&dir).await;
    let log = state.get_event_log("s1").await.unwrap();
    for _ in 0..6 {
        log.append(block_event()).await.unwrap();
    }
    let response = session_events_handler(
        state.clone(),
        "s1".into(),
        Query(EventsQuery {
            after: None,
            limit: Some(2),
        }),
    )
    .await
    .into_response();

    assert_eq!(seqs(response.into_body(), 2).await, vec![5, 6]);
}

#[tokio::test]
async fn a_first_load_that_says_after_zero_still_gets_the_tail_window() {
    let dir = tempdir().unwrap();
    let state = state(&dir).await;
    let log = state.get_event_log("s1").await.unwrap();
    for _ in 0..6 {
        log.append(block_event()).await.unwrap();
    }
    let response = session_events_handler(
        state.clone(),
        "s1".into(),
        Query(EventsQuery {
            after: Some(0),
            limit: Some(2),
        }),
    )
    .await
    .into_response();

    assert_eq!(seqs(response.into_body(), 2).await, vec![5, 6]);
}

#[tokio::test]
async fn a_history_page_walks_backwards_from_a_seq() {
    let dir = tempdir().unwrap();
    let state = state(&dir).await;
    let log = state.get_event_log("s1").await.unwrap();
    for _ in 0..6 {
        log.append(block_event()).await.unwrap();
    }

    let page = api::sse::session_history_handler(
        axum::extract::State(state.clone()),
        axum::extract::Path("s1".to_string()),
        Query(api::sse::HistoryQuery {
            before: Some(4),
            limit: Some(2),
        }),
    )
    .await;
    assert_eq!(
        page.0.iter().map(|event| event.seq).collect::<Vec<_>>(),
        vec![2, 3]
    );
}

/// Reads the whole of the first frames until `count` blank-line separators arrived.
async fn frames(body: Body, count: usize) -> Vec<String> {
    let mut stream = body.into_data_stream();
    let mut text = String::new();
    while text.matches("\n\n").count() < count {
        let chunk = tokio::time::timeout(Duration::from_secs(2), stream.next())
            .await
            .expect("stream stalled")
            .expect("stream ended")
            .unwrap();
        text.push_str(&String::from_utf8_lossy(&chunk));
    }
    text.split("\n\n")
        .filter(|frame| !frame.trim().is_empty())
        .map(str::to_string)
        .collect()
}

#[tokio::test]
async fn first_load_ends_with_a_snapshot_of_the_current_status_and_usage() {
    let dir = tempdir().unwrap();
    let state = state(&dir).await;
    let log = state.get_event_log("s1").await.unwrap();
    log.append(SessionEvent::new(
        "s1",
        0,
        EventKind::Usage,
        serde_json::json!({"inputTokens": 270000, "contextWindow": 1000000}),
    ))
    .await
    .unwrap();
    log.append(SessionEvent::new(
        "s1",
        0,
        EventKind::Status,
        serde_json::json!({"state": "working"}),
    ))
    .await
    .unwrap();
    for _ in 0..10 {
        log.append(block_event()).await.unwrap();
    }
    let response = session_events_handler(
        state.clone(),
        "s1".into(),
        Query(EventsQuery {
            after: None,
            limit: Some(2),
        }),
    )
    .await
    .into_response();

    let got = frames(response.into_body(), 3).await;
    let snapshot = got.last().unwrap();
    assert!(snapshot.contains("event: snapshot"), "{snapshot}");
    let data = snapshot
        .lines()
        .find_map(|line| line.strip_prefix("data:"))
        .unwrap();
    let value: serde_json::Value = serde_json::from_str(data.trim()).unwrap();
    assert_eq!(value["status"]["state"], "working");
    assert_eq!(value["usage"]["inputTokens"], 270000);
}

#[tokio::test]
async fn the_status_stream_seeds_every_session_then_follows_live_changes() {
    let dir = tempdir().unwrap();
    let state = state(&dir).await;
    for id in ["s1", "s2"] {
        state
            .sessions
            .insert(store::SessionMeta {
                id: id.into(),
                ..store::SessionMeta::default()
            })
            .await
            .unwrap();
        state
            .get_event_log(id)
            .await
            .unwrap()
            .append(SessionEvent::new(
                id,
                0,
                EventKind::Status,
                serde_json::json!({"state": "working"}),
            ))
            .await
            .unwrap();
    }
    let response = status_events_handler(State(state.clone()))
        .await
        .into_response();
    state.event_bus.publish(SessionEvent::new(
        "s2",
        0,
        EventKind::Status,
        serde_json::json!({"state": "idle"}),
    ));
    let frames = frames(response.into_body(), 3).await;
    let body = |frame: &str| {
        let data = frame.lines().find_map(|line| line.strip_prefix("data:"));
        serde_json::from_str::<serde_json::Value>(data.unwrap().trim()).unwrap()
    };
    let mut seeded: Vec<String> = frames
        .iter()
        .take(2)
        .map(|frame| body(frame)["sessionId"].as_str().unwrap().to_string())
        .collect();
    seeded.sort();
    assert_eq!(seeded, ["s1", "s2"]);
    assert_eq!(body(&frames[2])["sessionId"], "s2");
    assert_eq!(body(&frames[2])["status"]["state"], "idle");
}

#[tokio::test]
async fn a_cursor_reconnect_sends_no_snapshot() {
    let dir = tempdir().unwrap();
    let state = state(&dir).await;
    let log = state.get_event_log("s1").await.unwrap();
    for _ in 0..3 {
        log.append(event(0)).await.unwrap();
    }
    let response = session_events_handler(
        state.clone(),
        "s1".into(),
        Query(EventsQuery {
            after: Some(1),
            limit: None,
        }),
    )
    .await
    .into_response();
    let got = frames(response.into_body(), 2).await;
    assert!(got.iter().all(|frame| !frame.contains("snapshot")));
}

#[tokio::test]
async fn opening_an_archived_session_restores_its_events_and_wipes_stray_hot_files() {
    let dir = tempdir().unwrap();
    let state = state(&dir).await;
    state
        .sessions
        .insert(store::SessionMeta {
            id: "s1".into(),
            last_used_at: Some(1),
            ..store::SessionMeta::default()
        })
        .await
        .unwrap();
    let log = state.get_event_log("s1").await.unwrap();
    for (kind, data) in [
        (EventKind::Prompt, serde_json::json!({"text": "hello"})),
        (EventKind::AssistantChunk, serde_json::json!({"text": "hi"})),
        (EventKind::Status, serde_json::json!({"state": "idle"})),
        (
            EventKind::Usage,
            serde_json::json!({"inputTokens": 1200, "contextWindow": 100000}),
        ),
    ] {
        log.append(SessionEvent::new("s1", 0, kind, data))
            .await
            .unwrap();
    }
    store::archive::ArchivalSweeper::new(
        state.data_root.clone(),
        state.sessions.clone(),
        store::archive::ArchivalConfig {
            archive_after_hours: 0,
            ..Default::default()
        },
    )
    .sweep_at(10_000)
    .await
    .unwrap();
    assert_eq!(
        state.sessions.get("s1").await.unwrap().state,
        store::SessionState::Archived
    );
    let stray = store::EventLog::open(state.data_root.session_events_dir("s1"))
        .await
        .unwrap();
    stray
        .append(SessionEvent::new(
            "s1",
            0,
            EventKind::SteerQueued,
            serde_json::json!({"id": "stray", "text": "only summary"}),
        ))
        .await
        .unwrap();
    drop(stray);

    let response = session_events_handler(
        state.clone(),
        "s1".into(),
        Query(EventsQuery {
            after: None,
            limit: Some(8),
        }),
    )
    .await
    .into_response();

    let got = frames(response.into_body(), 5).await;
    let kinds: Vec<_> = got
        .iter()
        .take(4)
        .map(|frame| {
            let data = frame.lines().find_map(|l| l.strip_prefix("data:")).unwrap();
            serde_json::from_str::<SessionEvent>(data.trim())
                .unwrap()
                .kind
        })
        .collect();
    assert_eq!(
        kinds,
        vec![
            EventKind::Prompt,
            EventKind::AssistantChunk,
            EventKind::Status,
            EventKind::Usage,
        ]
    );
    assert!(got[4].contains("event: snapshot"));
    assert_eq!(
        state.sessions.get("s1").await.unwrap().state,
        store::SessionState::Restored
    );

    let page = api::sse::session_history_handler(
        State(state.clone()),
        axum::extract::Path("s1".to_string()),
        Query(api::sse::HistoryQuery {
            before: Some(4),
            limit: Some(2),
        }),
    )
    .await;
    assert_eq!(
        page.0.iter().map(|event| event.seq).collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
}

#[tokio::test]
async fn status_events_handler_skips_archived_sessions_without_restoring_them() {
    let dir = tempdir().unwrap();
    let state = state(&dir).await;
    state
        .sessions
        .insert(store::SessionMeta {
            id: "s_arch".into(),
            last_used_at: Some(1),
            ..store::SessionMeta::default()
        })
        .await
        .unwrap();
    state
        .get_event_log("s_arch")
        .await
        .unwrap()
        .append(SessionEvent::new(
            "s_arch",
            0,
            EventKind::Status,
            serde_json::json!({"state": "idle"}),
        ))
        .await
        .unwrap();
    store::archive::ArchivalSweeper::new(
        state.data_root.clone(),
        state.sessions.clone(),
        store::archive::ArchivalConfig {
            archive_after_hours: 0,
            ..Default::default()
        },
    )
    .sweep_at(10_000)
    .await
    .unwrap();
    assert!(!state.data_root.session_events_dir("s_arch").exists());
    let root = state.data_root.clone();
    drop(state);
    let reloaded = AppState::new(
        root.clone(),
        ProjectsStore::load(root.projects_file()).await.unwrap(),
        SessionsStore::load(root).await.unwrap(),
        Arc::new(EventBus::default()),
    );

    let _response = status_events_handler(State(reloaded.clone()))
        .await
        .into_response();

    assert!(!reloaded.data_root.session_events_dir("s_arch").exists());
    assert_eq!(
        reloaded.sessions.get("s_arch").await.unwrap().state,
        store::SessionState::Archived
    );
}
