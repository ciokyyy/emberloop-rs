use std::path::{Path, PathBuf};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::state::AppState;

#[derive(Deserialize)]
pub struct FsQuery {
    path: Option<String>,
    hidden: Option<u8>,
}

#[derive(Serialize, ToSchema)]
pub struct FolderDto {
    name: String,
    path: String,
    #[serde(rename = "isGit")]
    is_git: bool,
    #[serde(rename = "isProject")]
    is_project: bool,
}

#[derive(Deserialize, ToSchema)]
pub struct MkdirRequest {
    parent: String,
    name: String,
}

async fn allowed_roots(state: &AppState) -> Vec<PathBuf> {
    state
        .settings
        .read()
        .await
        .allowed_roots
        .iter()
        .map(|root| crate::project_clone::expand_home(root))
        .collect()
}

fn folder(path: &Path, projects: &[PathBuf]) -> FolderDto {
    FolderDto {
        name: path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_else(|| path.to_str().unwrap_or(""))
            .to_string(),
        path: path.display().to_string(),
        is_git: path.join(".git").exists(),
        is_project: projects.iter().any(|root| root == path),
    }
}

fn guarded(path: &str, roots: &[PathBuf]) -> Result<PathBuf, (StatusCode, String)> {
    if let Some(real) = crate::files::resolve(path, roots) {
        return Ok(real);
    }
    match PathBuf::from(path.strip_prefix("file://").unwrap_or(path)).canonicalize() {
        Ok(_) => Err((
            StatusCode::FORBIDDEN,
            "Outside the allowed roots".to_string(),
        )),
        Err(_) => Err((StatusCode::NOT_FOUND, "Folder not found".to_string())),
    }
}

async fn project_roots(state: &AppState) -> Vec<PathBuf> {
    state
        .projects
        .list()
        .await
        .into_iter()
        .map(|project| project.root)
        .collect()
}

#[utoipa::path(
    get,
    path = "/api/fs",
    params(("path" = Option<String>, Query, description = "Folder to list; absent lists the allowed roots"), ("hidden" = Option<u8>, Query, description = "1 includes dot folders")),
    responses(
        (status = 200, description = "Subfolders, or the allowed roots", body = Vec<FolderDto>),
        (status = 403, description = "Outside the allowed roots"),
        (status = 404, description = "Folder not found")
    )
)]
pub async fn list_folders(
    State(state): State<AppState>,
    Query(query): Query<FsQuery>,
) -> Result<Json<Vec<FolderDto>>, (StatusCode, String)> {
    let roots = allowed_roots(&state).await;
    let projects = project_roots(&state).await;
    let Some(path) = query.path.filter(|path| !path.is_empty()) else {
        return Ok(Json(
            roots.iter().map(|root| folder(root, &projects)).collect(),
        ));
    };
    let real = guarded(&path, &roots)?;
    if !real.is_dir() {
        return Err((StatusCode::NOT_FOUND, "Folder not found".to_string()));
    }
    let mut read_dir = tokio::fs::read_dir(&real)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
    let mut entries = Vec::new();
    while let Some(entry) = read_dir
        .next_entry()
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?
    {
        let name = entry.file_name().to_string_lossy().to_string();
        let path = entry.path();
        if !path.is_dir() || (name.starts_with('.') && query.hidden != Some(1)) {
            continue;
        }
        entries.push(folder(&path, &projects));
    }
    entries.sort_by_key(|entry| entry.name.to_lowercase());
    Ok(Json(entries))
}

#[utoipa::path(
    post,
    path = "/api/fs/mkdir",
    request_body = MkdirRequest,
    responses(
        (status = 201, description = "Folder created", body = FolderDto),
        (status = 400, description = "Invalid folder name, or the parent is not a folder"),
        (status = 403, description = "Outside the allowed roots"),
        (status = 404, description = "Parent folder not found"),
        (status = 409, description = "Folder exists")
    )
)]
pub async fn make_folder(
    State(state): State<AppState>,
    Json(payload): Json<MkdirRequest>,
) -> Result<(StatusCode, Json<FolderDto>), (StatusCode, String)> {
    let name = payload.name.trim();
    let mut parts = Path::new(name).components();
    if name.is_empty()
        || name.contains('\0')
        || !matches!(parts.next(), Some(std::path::Component::Normal(_)))
        || parts.next().is_some()
    {
        return Err((
            StatusCode::BAD_REQUEST,
            "Enter a folder name without / or ..".to_string(),
        ));
    }
    let roots = allowed_roots(&state).await;
    let parent = guarded(&payload.parent, &roots)?;
    if !parent.is_dir() {
        return Err((StatusCode::BAD_REQUEST, "Not a folder".to_string()));
    }
    let target = parent.join(name);
    tokio::fs::create_dir(&target)
        .await
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::AlreadyExists => {
                (StatusCode::CONFLICT, "Folder exists".to_string())
            }
            _ => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()),
        })?;
    let projects = project_roots(&state).await;
    Ok((StatusCode::CREATED, Json(folder(&target, &projects))))
}
