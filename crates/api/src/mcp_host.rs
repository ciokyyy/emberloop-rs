//! `POST /api/sessions/{id}/mcp/list|call`: the routes a Session's tool process calls the shared
//! host with. Out of `ApiDoc` on purpose, so the TypeScript client never sees them (ADR 0075).
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use tools::mcp_host::{
    CallRequest, CallResponse, ErrorBody, HostError, HostKind, ListRequest, ListResponse,
    CALL_TIMEOUT, CONNECT_TIMEOUT,
};

use crate::AppState;

pub async fn list(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<ListRequest>,
) -> Result<Json<ListResponse>, (StatusCode, Json<ErrorBody>)> {
    let (root, gate, env) = session_target(&state, &id).await?;
    let budget = request
        .connect_ms
        .map_or(CONNECT_TIMEOUT, Duration::from_millis);
    let tools = state
        .mcp_host
        .list(&root, &gate, &request.server, budget, &env)
        .await
        .map_err(|error| answer(&error))?;
    Ok(Json(ListResponse { tools }))
}

pub async fn call(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<CallRequest>,
) -> Result<Json<CallResponse>, (StatusCode, Json<ErrorBody>)> {
    let (root, gate, env) = session_target(&state, &id).await?;
    let budgets = Some((
        request
            .connect_ms
            .map_or(CONNECT_TIMEOUT, Duration::from_millis),
        request.call_ms.map_or(CALL_TIMEOUT, Duration::from_millis),
    ));
    let ok = state
        .mcp_host
        .call(&root, &gate, &request.name, &request.args, budgets, &env)
        .await
        .map_err(|error| answer(&error))?;
    Ok(Json(CallResponse { ok }))
}

async fn session_target(
    state: &AppState,
    id: &str,
) -> Result<(PathBuf, Vec<String>, BTreeMap<String, String>), (StatusCode, Json<ErrorBody>)> {
    let Some(session) = state.sessions.get(id).await else {
        return Err(answer(&HostError {
            status: 404,
            kind: HostKind::Failed,
            message: format!("session {id:?} not found"),
        }));
    };
    let Some(project) = state.projects.get(&session.project_id).await else {
        return Err(answer(&HostError {
            status: 404,
            kind: HostKind::Failed,
            message: format!("project {:?} not found", session.project_id),
        }));
    };
    let root = std::fs::canonicalize(&project.root).map_err(|error| {
        answer(&HostError {
            status: 400,
            kind: HostKind::Failed,
            message: format!("bad project root {}: {error}", project.root.display()),
        })
    })?;
    let gate = project.enabled_tools().map(str::to_string).collect();
    Ok((root, gate, project.env.clone()))
}

fn answer(error: &HostError) -> (StatusCode, Json<ErrorBody>) {
    let status = StatusCode::from_u16(error.status).unwrap_or(StatusCode::BAD_GATEWAY);
    (status, Json(error.body()))
}
