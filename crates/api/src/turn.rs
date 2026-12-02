use axum::http::StatusCode;
use emberloop_core::events::{EventKind, SessionEvent};
use emberloop_core::steer::{SteerImage, SteerKind};
use serde::Deserialize;
use std::time::{SystemTime, UNIX_EPOCH};
use utoipa::ToSchema;

use crate::state::AppState;

/// The HTTP shape of a turn error: what the route layer turns into a response and what the
/// subagent layer logs.
pub(crate) type Error = (StatusCode, String);

#[derive(Deserialize, ToSchema)]
pub struct PromptImageDto {
    #[serde(rename = "mimeType")]
    pub mime_type: String,
    #[serde(rename = "dataBase64")]
    pub data_base64: String,
    /// The browser's file name, used only to name the copy saved under the Project.
    #[serde(default)]
    pub name: Option<String>,
}

/// A non-image attachment: saved to the Project, never sent on the model wire.
#[derive(Deserialize, ToSchema)]
pub struct PromptFileDto {
    pub name: String,
    #[serde(rename = "dataBase64")]
    pub data_base64: String,
}

#[derive(Deserialize, ToSchema)]
pub struct PromptRequest {
    pub text: String,
    #[serde(default)]
    pub images: Vec<PromptImageDto>,
    #[serde(default)]
    pub files: Vec<PromptFileDto>,
}

#[derive(Deserialize, ToSchema)]
pub struct SteerRequest {
    pub text: String,
    #[serde(default)]
    pub images: Vec<PromptImageDto>,
    #[serde(default)]
    pub files: Vec<PromptFileDto>,
}

/// Writes this prompt's attachments under the Session's Project and answers the Project-relative
/// path of each non-image file. A Session whose Project is gone saves nothing.
async fn save_attachments(
    state: &AppState,
    meta: &store::SessionMeta,
    id: &str,
    images: &[PromptImageDto],
    files: &[PromptFileDto],
) -> Result<Vec<String>, Error> {
    let Some(project) = state.projects.get(&meta.project_id).await else {
        return Ok(Vec::new());
    };
    crate::attachments::save(&project.root, id, images, files).map_err(|error| {
        let status = if error.kind() == std::io::ErrorKind::InvalidInput {
            StatusCode::BAD_REQUEST
        } else {
            StatusCode::INTERNAL_SERVER_ERROR
        };
        (status, format!("Could not save the attachment: {error}"))
    })
}

/// Runs a prompt turn: the attachments, the `Prompt` and `working` events, then the driver. A turn
/// already running takes the message as a steer.
pub(crate) async fn prompt(
    state: &AppState,
    id: &str,
    payload: PromptRequest,
) -> Result<(), Error> {
    let meta = state
        .sessions
        .get(id)
        .await
        .ok_or_else(|| (StatusCode::NOT_FOUND, "Session not found".into()))?;
    crate::session_setup::validate_images(state, &meta, &payload.images).await?;
    if state.steers.queue(id).is_turn_active() {
        let steer = SteerRequest {
            text: payload.text,
            images: payload.images,
            files: payload.files,
        };
        return self::steer(state, id, steer).await;
    }
    let saved = save_attachments(state, &meta, id, &payload.images, &payload.files).await?;
    let text = crate::attachments::with_saved_files(&payload.text, &saved);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    state
        .sessions
        .touch(id, now)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;

    let log = state
        .get_event_log(id)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let event = SessionEvent::new(
        id,
        0,
        EventKind::Prompt,
        serde_json::json!({
            "text": text,
            "imagesCount": payload.images.len()
        }),
    );
    let appended = log
        .append(event)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    state.event_bus.publish(appended);

    let status_event = SessionEvent::new(
        id,
        0,
        EventKind::Status,
        serde_json::json!({ "state": "working" }),
    );
    if let Ok(appended_status) = log.append(status_event).await {
        state.event_bus.publish(appended_status);
    }
    state
        .driver
        .prompt(id, &text, payload.images)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error))?;

    Ok(())
}

/// Queues a steer: the entry, its feed event, then the idle delivery a waiting Session needs.
pub(crate) async fn steer(state: &AppState, id: &str, payload: SteerRequest) -> Result<(), Error> {
    let Some(meta) = state.sessions.get(id).await else {
        return Err((StatusCode::NOT_FOUND, "Session not found".into()));
    };
    crate::session_setup::validate_images(state, &meta, &payload.images).await?;
    let saved = save_attachments(state, &meta, id, &payload.images, &payload.files).await?;
    let text = crate::attachments::with_saved_files(&payload.text, &saved);

    let log = state
        .get_event_log(id)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let queue = state.steers.queue(id);
    let images = payload
        .images
        .into_iter()
        .map(|image| SteerImage {
            mime_type: image.mime_type,
            data_base64: image.data_base64,
        })
        .collect();
    let entry = queue
        .enqueue_with_images(SteerKind::Steer, text, images)
        .await;
    let event = SessionEvent::steer_queued(id, &entry);
    let appended = log
        .append(event)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    state.event_bus.publish(appended);

    let _ = state.driver.connect(id).await;
    let waker = crate::driver::DriverWaker {
        driver: state.driver.as_ref(),
        session_id: id,
    };
    let _ = emberloop_core::steer::deliver_idle(&queue, &waker, &state.event_bus, id).await;

    Ok(())
}

/// Posts the `Status cancelled` event and cancels the driver. The caller marks the subagent run
/// terminal and notifies the parent.
pub(crate) async fn cancel(state: &AppState, id: &str) -> Result<(), Error> {
    if state.sessions.get(id).await.is_none() {
        return Err((StatusCode::NOT_FOUND, "Session not found".into()));
    }

    let log = state
        .get_event_log(id)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let event = SessionEvent::new(
        id,
        0,
        EventKind::Status,
        serde_json::json!({"state": "cancelled"}),
    );
    let appended = log
        .append(event)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    state.event_bus.publish(appended);
    state
        .driver
        .cancel(id)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error))?;
    Ok(())
}
