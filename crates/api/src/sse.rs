use axum::extract::Query;
use axum::response::sse::{Event, KeepAlive, Sse};
use futures::Stream;
use serde::Deserialize;
use std::convert::Infallible;
use std::pin::Pin;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;

use crate::state::AppState;

use axum::extract::{Path, State};
use axum::Json;
use emberloop_core::events::{EventKind, SessionEvent};

/// A page of history behind the tail window: the newest `limit` blocks (runs of chunks, whole tool calls, prompts) with
/// `seq < before`. The client asks for one page per click, so its cost never
/// depends on how long the Session has been running.
const PAGE_LIMIT: usize = 8;
const MAX_PAGE_LIMIT: usize = 100;

#[derive(Debug, Deserialize)]
pub struct EventsQuery {
    pub after: Option<u64>,
    /// First load asks for a tail window instead of the whole log.
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
pub struct HistoryQuery {
    pub before: Option<u64>,
    pub limit: Option<usize>,
}

pub async fn session_history_handler(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
    Query(query): Query<HistoryQuery>,
) -> Json<Vec<SessionEvent>> {
    let limit = query.limit.unwrap_or(PAGE_LIMIT).min(MAX_PAGE_LIMIT);
    let events = match state.get_event_log(&session_id).await {
        Ok(log) => log.page(query.before.unwrap_or(u64::MAX), limit).await,
        Err(_) => return Json(Vec::new()),
    };
    Json(events.unwrap_or_default())
}

pub async fn session_events_handler(
    state: AppState,
    session_id: String,
    query: Query<EventsQuery>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>> + Send> {
    // See docs/adr/0012-api-sse-replay-ordering-and-first-load-window.md
    let rx = state.event_bus.subscribe();
    let mut replayed_events = Vec::new();
    let mut snapshot = None;
    let mut high_water = query.after;
    if let Ok(log) = state.get_event_log(&session_id).await {
        let replayed = match (query.after.filter(|after| *after > 0), query.limit) {
            (None, Some(limit)) => log.tail(limit.min(MAX_PAGE_LIMIT)).await,
            (cursor, _) => log.replay(cursor).await,
        };
        if let Ok(replayed) = replayed {
            for ev in &replayed {
                high_water = high_water.max(Some(ev.seq));
            }
            replayed_events = replayed;
        }
        if query.after.filter(|after| *after > 0).is_none() && query.limit.is_some() {
            snapshot = snapshot_event(&log).await;
        }
    }

    let trim = replayed_events.len() >= TRIM_AFTER_EVENTS;
    let initial_stream = tokio_stream::iter(replayed_events)
        .filter_map(|ev| serde_json::to_string(&ev).ok())
        .map(|json| Ok(Event::default().data(json)))
        .chain(tokio_stream::iter(snapshot.into_iter().map(Ok)))
        .chain(tokio_stream::iter(trim.then_some(())).filter_map(|()| {
            release_freed_heap();
            None
        }));

    let target_session = session_id.clone();
    let live_stream = BroadcastStream::new(rx).filter_map(move |res| match res {
        Ok(ev) if ev.session_id == target_session && Some(ev.seq) > high_water => {
            high_water = Some(ev.seq);
            serde_json::to_string(&ev)
                .ok()
                .map(|json| Ok(Event::default().data(json)))
        }
        _ => None,
    });

    let stream: Pin<Box<dyn Stream<Item = Result<Event, Infallible>> + Send>> =
        Box::pin(initial_stream.chain(live_stream));
    Sse::new(stream).keep_alive(KeepAlive::default())
}

const TRIM_AFTER_EVENTS: usize = 2000;

fn release_freed_heap() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    unsafe {
        libc::malloc_trim(0); // SAFETY: only returns free heap pages to the OS.
    }
}

/// The Session's current status and context usage as one named SSE frame. It is not a log event
/// and has no seq, so paging behind the window never sees it.
async fn snapshot_event(log: &store::EventLog) -> Option<Event> {
    let status = log.latest(&EventKind::Status).await.ok().flatten();
    let usage = log.latest(&EventKind::Usage).await.ok().flatten();
    let body = serde_json::json!({
        "status": status.map(|event| event.data),
        "usage": usage.map(|event| event.data),
    });
    serde_json::to_string(&body)
        .ok()
        .map(|json| Event::default().event("snapshot").data(json))
}

/// Every Session's current status, then every status change as it lands. The sidebar marks
/// Sessions this page never opened, so it cannot read that from one Session's log.
pub async fn status_events_handler(
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>> + Send> {
    let rx = state.event_bus.subscribe();
    let mut initial_events = Vec::new();
    for meta in state.sessions.list(None).await {
        if let Some(status) = latest_status(&state, &meta).await {
            initial_events.push(status_frame(&meta.id, status));
        }
    }
    let initial_stream = tokio_stream::iter(initial_events.into_iter().map(Ok));
    let live_stream = BroadcastStream::new(rx).filter_map(|res| match res {
        Ok(event) if event.kind == EventKind::Status => {
            Some(Ok(status_frame(&event.session_id, event.data)))
        }
        _ => None,
    });
    let stream: Pin<Box<dyn Stream<Item = Result<Event, Infallible>> + Send>> =
        Box::pin(initial_stream.chain(live_stream));
    Sse::new(stream).keep_alive(KeepAlive::default())
}

/// One Session's status: the `status` event's data, which carries `state`.
fn status_frame(session_id: &str, status: serde_json::Value) -> Event {
    let body = serde_json::json!({ "sessionId": session_id, "status": status });
    Event::default().event("status").data(body.to_string())
}

/// The newest Status event of a Session, as the topic stream reads it. An Archived Session is
/// never read: `AppState::get_event_log` would restore its archive on a GET.
pub async fn latest_status(
    state: &AppState,
    meta: &store::SessionMeta,
) -> Option<serde_json::Value> {
    if meta.state == store::SessionState::Archived {
        return None;
    }
    let log = state.get_event_log(&meta.id).await.ok()?;
    log.latest(&EventKind::Status)
        .await
        .ok()
        .flatten()
        .map(|event| event.data)
}
