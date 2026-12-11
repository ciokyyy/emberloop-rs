use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::Html;
use axum::Json;
use serde::{Deserialize, Serialize};
use tools::mcpclient::oauth;
use utoipa::ToSchema;

use crate::routes::{mcp_file, server_name};
use crate::state::AppState;

type Failure = (StatusCode, String);

#[derive(Serialize, ToSchema)]
pub struct McpLoginDto {
    pub url: String,
}

#[utoipa::path(
    post,
    path = "/api/mcp/servers/{name}/login",
    params(("name" = String, Path, description = "Server name in mcp.json")),
    responses(
        (status = 200, description = "Where the browser goes to approve", body = McpLoginDto),
        (status = 400, description = "Not a Streamable HTTP url entry, or it sets its own Authorization header"),
        (status = 404, description = "Server not found"),
        (status = 409, description = "No Base URL in Settings, or no config root"),
        (status = 502, description = "The provider refused discovery or registration")
    )
)]
pub async fn start_login(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<McpLoginDto>, Failure> {
    server_name(&name)?;
    let file = mcp_file(&state)?;
    let server = tools::mcpclient::servers(&file)
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error))?
        .into_iter()
        .find(|server| server.name == name)
        .ok_or_else(|| (StatusCode::NOT_FOUND, format!("{name} not found")))?;
    let (Some(url), true) = (server.url, server.can_login) else {
        return Err((
            StatusCode::BAD_REQUEST,
            "Only a Streamable HTTP url entry without an Authorization header can log in"
                .to_string(),
        ));
    };
    let base_url = state.settings.read().await.base_url.clone();
    let base_url = base_url.trim().trim_end_matches('/');
    if base_url.is_empty() {
        return Err((
            StatusCode::CONFLICT,
            "Set Base URL in Settings before logging in to an MCP server.".to_string(),
        ));
    }
    let redirect = format!("{base_url}/api/mcp/oauth/callback");
    let auth = oauth::auth_file(&file, &name)
        .ok_or_else(|| (StatusCode::BAD_REQUEST, "Bad server name".to_string()))?;
    let url = state
        .mcp_logins
        .start(&name, &url, &redirect, &auth)
        .await
        .map_err(|error| (StatusCode::BAD_GATEWAY, error))?;
    Ok(Json(McpLoginDto { url }))
}

#[utoipa::path(
    delete,
    path = "/api/mcp/servers/{name}/login",
    params(("name" = String, Path, description = "Server name in mcp.json")),
    responses(
        (status = 204, description = "Tokens removed; also when there were none"),
        (status = 400, description = "Bad server name"),
        (status = 409, description = "No config root"),
        (status = 500, description = "The token file cannot be removed")
    )
)]
pub async fn logout(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<StatusCode, Failure> {
    server_name(&name)?;
    let file = mcp_file(&state)?;
    forget_login(&state, &file, &name).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn forget_login(
    state: &AppState,
    mcp_file: &std::path::Path,
    name: &str,
) -> Result<(), Failure> {
    if let Some(auth) = oauth::auth_file(mcp_file, name) {
        oauth::logout(&auth)
            .await
            .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
    }
    state.mcp_host.forget(name).await;
    Ok(())
}

#[derive(Deserialize)]
pub struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    iss: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn page(status: StatusCode, text: &str) -> (StatusCode, Html<String>) {
    (
        status,
        Html(format!(
            "<!doctype html><meta charset=utf-8><title>Emberloop</title><p>{}</p>",
            escape(text)
        )),
    )
}

pub async fn callback(
    State(state): State<AppState>,
    Query(query): Query<CallbackQuery>,
) -> (StatusCode, Html<String>) {
    if let Some(error) = query.error {
        let detail = query.error_description.unwrap_or_default();
        return page(
            StatusCode::BAD_REQUEST,
            &format!("Login refused: {error} {detail}"),
        );
    }
    let (Some(code), Some(csrf)) = (query.code, query.state) else {
        return page(
            StatusCode::BAD_REQUEST,
            "The redirect carries no code or state.",
        );
    };
    match state
        .mcp_logins
        .finish(&code, &csrf, query.iss.as_deref())
        .await
    {
        Ok(server) => {
            state.mcp_host.forget(&server).await;
            page(
                StatusCode::OK,
                &format!("Logged in to {server}. You can close this tab."),
            )
        }
        Err(error) => page(StatusCode::BAD_REQUEST, &format!("Login failed: {error}")),
    }
}
