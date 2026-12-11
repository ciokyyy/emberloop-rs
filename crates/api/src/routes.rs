use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use emberloop_core::id::generate_id;
use prompts::PromptInfo;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use store::{Project, ProjectTool, SessionMeta};
use utoipa::{OpenApi, ToSchema};

use crate::models::ModelEntry;
use crate::sse::{session_events_handler, EventsQuery};
use crate::state::{AppState, Settings};

#[derive(OpenApi)]
#[openapi(
    paths(
        list_projects,
        create_project,
        clone_project,
        update_project,
        delete_project,
        get_project_design,
        get_project_rules,
        update_project_rules,
        get_global_rules,
        update_global_rules,
        get_project_env,
        update_project_env,
        add_mcp_server,
        update_mcp_server,
        remove_mcp_server,
        test_mcp_server,
        crate::mcp_oauth::start_login,
        crate::mcp_oauth::logout,
        list_mcp_servers,
        list_sessions,
        create_session,
        update_session,
        delete_session,
        prompt_session,
        steer_session,
        cancel_session,
        get_settings,
        update_settings,
        list_tool_keys,
        set_tool_key,
        list_prompts,
        update_prompt,
        delete_prompt,
        get_prompt,
        list_models,
        refresh_models,
        list_craft,
        crate::providers::list_providers,
        crate::providers::provider_usage,
        crate::usage::session_usage_handler,
        crate::providers::start_agy_login,
        crate::providers::get_agy_login,
        crate::providers::cancel_agy_login,
        crate::providers::complete_agy_login,
        crate::providers::sign_out_agy_account,
        crate::providers::set_provider_key,
        crate::providers::delete_provider_key,
        crate::providers::start_codex_login,
        crate::providers::get_codex_login,
        crate::providers::cancel_codex_login,
        crate::providers::start_claude_login,
        crate::providers::get_claude_login,
        crate::providers::cancel_claude_login,
        crate::providers::complete_claude_login,
        crate::build::link,
        crate::build::list,
        crate::build::detail,
        crate::supervision::action,
        crate::status::get_system_status,
        crate::status::get_binaries_status,
        crate::status::get_token_status,
        crate::skills::list_skills,
        crate::skills::skill_detail,
        crate::skills::skill_history,
        crate::push::public_key,
        crate::push::subscribe,
        crate::push::unsubscribe,
        crate::push::visible,
        crate::push::test,
        crate::transcribe::transcribe,
        crate::personas::list_personas,
        crate::fs::list_folders,
        crate::fs::make_folder,
        version,
    ),
    components(
        schemas(
            ProjectDto,
            ProjectToolDto,
            ProjectDesignDto,
            RulesDto,
            EnvDto,
            EnvRequest,
            McpServerDto,
            McpServerRequest,
            McpTestDto,
            crate::mcp_oauth::McpLoginDto,
            CreateProjectRequest,
            CloneProjectRequest,
            UpdateProjectRequest,
            CraftAppDto,
            SessionDto,
            CreateSessionRequest,
            UpdateSessionRequest,
            PromptRequest,
            PromptImageDto,
            SteerRequest,
            Settings,
            crate::state::ModelRung,
            crate::state::FallbackLadder,
            crate::state::SubagentTiers,
            crate::build::BuildRequest,
            crate::build::BuildSummary,
            crate::build::BuildDetail,
            crate::fs::FolderDto,
            crate::fs::MkdirRequest,
            crate::build::Ticket,
            crate::supervision::SubagentRequest,
            ToolKeyDto,
            ToolKeyRequest,
            PromptDto,
            UpdatePromptRequest,
            PromptTextDto,
            ModelEntry,
            crate::providers::ProviderView,
            crate::usage::UsageRecord,
            crate::providers::UsageView,
            crate::providers::UsageWindow,
            crate::providers::UsageBalance,
            crate::providers::AccountView,
            crate::providers::LoginView,
            crate::providers::LoginRequest,
            crate::providers::CompleteLoginRequest,
            crate::providers::CompleteClaudeLoginRequest,
            crate::providers::SetKeyRequest,
            crate::status::HostInfoDto,
            crate::status::CpuStatsDto,
            crate::status::MemoryStatsDto,
            crate::status::DiskStatsDto,
            crate::status::RuntimeSummaryDto,
            crate::status::ProcessRowDto,
            crate::status::StorageSegmentDto,
            crate::status::StorageBreakdownDto,
            crate::status::SystemStatusDto,
            crate::status::TokenSummaryDto,
            crate::status::TokenTelemetryRowDto,
            crate::status::TokenSinkDto,
            crate::status::TokenStatusDto,
            crate::status::BinariesStatusDto,
            crate::status::ExternalBinaryDto,
            crate::status::ExternalBinaryState,
            tools::skillview::SkillUsageLine,
            tools::skillview::History,
            crate::push::PushKey,
            crate::push::Subscription,
            crate::push::Endpoint,
            crate::push::Seen,
            crate::transcribe::Transcript,
            crate::personas::PersonaSummary,
            VersionDto,
        )
    ),
    tags(
        (name = "emberloop", description = "emberloop-rs REST API")
    )
)]
pub struct ApiDoc;

#[derive(Serialize, Deserialize, ToSchema)]
pub struct ProjectDto {
    pub id: String,
    pub name: String,
    pub root: String,
    pub tools: Vec<ProjectToolDto>,
}

#[derive(Serialize, Deserialize, ToSchema)]
pub struct ProjectToolDto {
    pub name: String,
    #[serde(default)]
    pub url: String,
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
}

fn enabled_by_default() -> bool {
    true
}

impl From<ProjectTool> for ProjectToolDto {
    fn from(tool: ProjectTool) -> Self {
        Self {
            name: tool.name,
            url: tool.url,
            enabled: tool.enabled,
        }
    }
}

impl From<ProjectToolDto> for ProjectTool {
    fn from(tool: ProjectToolDto) -> Self {
        Self {
            name: tool.name,
            url: tool.url,
            enabled: tool.enabled,
        }
    }
}

impl From<Project> for ProjectDto {
    fn from(project: Project) -> Self {
        Self {
            id: project.id,
            name: project.name,
            root: project.root.to_string_lossy().to_string(),
            tools: project
                .tools
                .into_iter()
                .map(ProjectToolDto::from)
                .collect(),
        }
    }
}

#[derive(Serialize, Deserialize, ToSchema)]
pub struct ProjectDesignDto {
    #[serde(rename = "projectId")]
    pub project_id: String,
    #[serde(rename = "filePath")]
    pub file_path: String,
    pub exists: bool,
    #[serde(rename = "joinLink")]
    pub join_link: String,
}

#[derive(Serialize, Deserialize, ToSchema)]
pub struct RulesDto {
    pub text: String,
}

#[derive(Deserialize, ToSchema)]
pub struct CreateProjectRequest {
    pub name: String,
    pub root: String,
}

fn project_root(root: &str) -> Result<PathBuf, (StatusCode, String)> {
    let path = crate::project_clone::expand_home(root);
    if path.is_dir() {
        Ok(path)
    } else {
        Err((StatusCode::BAD_REQUEST, "Folder not found".into()))
    }
}

/// Add project, "Clone from GitHub": `repo` into `location/<repo name>`.
#[derive(Deserialize, ToSchema)]
pub struct CloneProjectRequest {
    pub repo: String,
    pub location: String,
}

#[derive(Deserialize, ToSchema)]
pub struct UpdateProjectRequest {
    pub name: Option<String>,
    pub root: Option<String>,
    pub tools: Option<Vec<ProjectToolDto>>,
}

#[derive(Serialize, Deserialize, ToSchema)]
pub struct SessionDto {
    pub id: String,
    #[serde(rename = "projectId")]
    pub project_id: String,
    pub title: String,
    pub model: String,
    #[serde(rename = "thoughtLevel", skip_serializing_if = "Option::is_none")]
    pub thought_level: Option<String>,
    #[serde(rename = "createdAt")]
    pub created_at: u64,
    #[serde(rename = "updatedAt")]
    pub updated_at: u64,
    #[serde(rename = "parentId", skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    #[serde(rename = "reviewerRole", skip_serializing_if = "Option::is_none")]
    pub reviewer_role: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct CreateSessionRequest {
    #[serde(rename = "projectId")]
    pub project_id: String,
    pub title: Option<String>,
    pub model: Option<String>,
    #[serde(rename = "thoughtLevel")]
    pub thought_level: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct UpdateSessionRequest {
    pub title: Option<String>,
    pub model: Option<String>,
    #[serde(rename = "thoughtLevel")]
    pub thought_level: Option<String>,
}

pub use crate::turn::{PromptFileDto, PromptImageDto, PromptRequest, SteerRequest};

/// `?projectId=<id>` narrows the list to one project.
#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ListSessionsQuery {
    #[serde(rename = "projectId")]
    pub project_id: Option<String>,
}

#[utoipa::path(
    get,
    path = "/api/projects",
    responses(
        (status = 200, description = "List all projects", body = Vec<ProjectDto>)
    )
)]
pub async fn list_projects(State(state): State<AppState>) -> Json<Vec<ProjectDto>> {
    let list = state.projects.list().await;
    let dtos = list
        .into_iter()
        .map(|p| {
            let _ = tools::figcraft::ensure_design_file(&p.root);
            ProjectDto::from(p)
        })
        .collect();
    Json(dtos)
}

#[utoipa::path(
    post,
    path = "/api/projects",
    request_body = CreateProjectRequest,
    responses(
        (status = 201, description = "Project created", body = ProjectDto),
        (status = 400, description = "Folder not found"),
        (status = 500, description = "Storage error")
    )
)]
pub async fn create_project(
    State(state): State<AppState>,
    Json(payload): Json<CreateProjectRequest>,
) -> Result<(StatusCode, Json<ProjectDto>), (StatusCode, String)> {
    let project = Project {
        id: generate_id("proj"),
        name: payload.name,
        root: project_root(&payload.root)?,
        tools: Vec::new(),
        env: Default::default(),
    };
    let saved = state
        .projects
        .insert(project)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let _ = tools::figcraft::ensure_design_file(&saved.root);
    Ok((StatusCode::CREATED, Json(ProjectDto::from(saved))))
}

#[utoipa::path(
    post,
    path = "/api/projects/clone",
    request_body = CloneProjectRequest,
    responses(
        (status = 201, description = "Repository cloned and added as a Project", body = ProjectDto),
        (status = 400, description = "Not a repository URL, git clone failed, or the folder exists"),
        (status = 500, description = "Storage error")
    )
)]
pub async fn clone_project(
    State(state): State<AppState>,
    Json(payload): Json<CloneProjectRequest>,
) -> Result<(StatusCode, Json<ProjectDto>), (StatusCode, String)> {
    let name = crate::project_clone::repo_name(&payload.repo).ok_or((
        StatusCode::BAD_REQUEST,
        format!("Not a repository URL: {}", payload.repo.trim()),
    ))?;
    let location = crate::project_clone::expand_home(&payload.location);
    if location.as_os_str().is_empty() {
        return Err((StatusCode::BAD_REQUEST, "Enter a location.".into()));
    }
    let target = location.join(&name);
    crate::project_clone::clone_into(&payload.repo, &target)
        .await
        .map_err(|error| (StatusCode::BAD_REQUEST, error))?;
    let project = Project {
        id: generate_id("proj"),
        name,
        root: target,
        tools: Vec::new(),
        env: Default::default(),
    };
    let saved = state
        .projects
        .insert(project)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let _ = tools::figcraft::ensure_design_file(&saved.root);
    Ok((StatusCode::CREATED, Json(ProjectDto::from(saved))))
}

#[utoipa::path(
    patch,
    path = "/api/projects/{id}",
    request_body = UpdateProjectRequest,
    responses(
        (status = 200, description = "Project updated", body = ProjectDto),
        (status = 400, description = "Invalid project tools or folder not found"),
        (status = 404, description = "Project not found")
    )
)]
pub async fn update_project(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(payload): Json<UpdateProjectRequest>,
) -> Result<Json<ProjectDto>, (StatusCode, String)> {
    let UpdateProjectRequest { name, root, tools } = payload;
    let tools = tools.map(|tools| tools.into_iter().map(ProjectTool::from).collect());
    let previous = state.projects.get(&id).await;
    let root = match root {
        Some(root) => {
            let path = crate::project_clone::expand_home(&root);
            if previous
                .as_ref()
                .is_some_and(|project| project.root != path)
                && !path.is_dir()
            {
                return Err((StatusCode::BAD_REQUEST, "Folder not found".into()));
            }
            Some(path)
        }
        None => None,
    };
    let updated = state
        .projects
        .update(&id, name, root, tools)
        .await
        .map_err(|error| match error {
            store::projects::ProjectStoreError::Invalid(message) => {
                (StatusCode::BAD_REQUEST, message)
            }
            other => (StatusCode::NOT_FOUND, other.to_string()),
        })?;
    if let Some(previous) = previous.filter(|project| project.root != updated.root) {
        state.designs.remove(&previous.root).await;
    }
    Ok(Json(ProjectDto::from(updated)))
}

#[utoipa::path(
    delete,
    path = "/api/projects/{id}",
    responses(
        (status = 200, description = "Project deleted", body = ProjectDto),
        (status = 404, description = "Project not found"),
        (status = 409, description = "A Session of the Project is running")
    )
)]
pub async fn delete_project(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ProjectDto>, (StatusCode, String)> {
    let running = state
        .sessions
        .list(Some(&id))
        .await
        .into_iter()
        .any(|session| {
            state
                .steers
                .get(&session.id)
                .is_some_and(|queue| queue.is_turn_active())
        });
    if running {
        return Err((
            StatusCode::CONFLICT,
            "Stop its running Sessions first".into(),
        ));
    }
    let deleted = state
        .projects
        .delete(&id)
        .await
        .map_err(|e| (StatusCode::NOT_FOUND, e.to_string()))?;
    state.designs.remove(&deleted.root).await;
    Ok(Json(ProjectDto::from(deleted)))
}

#[utoipa::path(
    get,
    path = "/api/projects/{id}/design",
    responses(
        (status = 200, description = "Get project FigCraft design document", body = ProjectDesignDto),
        (status = 404, description = "Project not found"),
        (status = 500, description = "Design load error")
    )
)]
pub async fn get_project_design(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ProjectDesignDto>, (StatusCode, String)> {
    let project = state
        .projects
        .get(&id)
        .await
        .ok_or_else(|| (StatusCode::NOT_FOUND, format!("Project {id} not found")))?;
    let link = state.designs.link(&project.root).await.map_err(|_| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "FigCraft live server unavailable; check the daemon log and installation".to_string(),
        )
    })?;
    let design_path = tools::figcraft::design_path(&project.root);
    Ok(Json(ProjectDesignDto {
        project_id: project.id,
        file_path: design_path.to_string_lossy().to_string(),
        exists: true,
        join_link: link,
    }))
}

fn read_rules(root: &std::path::Path) -> Result<Json<RulesDto>, (StatusCode, String)> {
    let text = crate::rules::read(root).map_err(|error| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Cannot read Rules: {error}"),
        )
    })?;
    Ok(Json(RulesDto { text }))
}

fn write_rules(
    root: &std::path::Path,
    payload: RulesDto,
) -> Result<Json<RulesDto>, (StatusCode, String)> {
    if payload.text.len() > crate::rules::MAX_RULES {
        return Err((
            StatusCode::PAYLOAD_TOO_LARGE,
            format!("Rules are limited to {} bytes", crate::rules::MAX_RULES),
        ));
    }
    std::fs::write(root.join(crate::rules::RULES_FILE), &payload.text).map_err(|error| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Cannot write Rules: {error}"),
        )
    })?;
    Ok(Json(payload))
}

fn global_rules_root(state: &AppState) -> Result<&std::path::Path, (StatusCode, String)> {
    state.config_root.as_deref().ok_or((
        StatusCode::CONFLICT,
        "This daemon has no config root, so Rules cannot be saved.".to_string(),
    ))
}

#[utoipa::path(
    get,
    path = "/api/projects/{id}/rules",
    responses(
        (status = 200, description = "Project Rules, capped at 8 KiB", body = RulesDto),
        (status = 404, description = "Project not found"),
        (status = 500, description = "Rules file unreadable")
    )
)]
pub async fn get_project_rules(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<RulesDto>, (StatusCode, String)> {
    let project = state
        .projects
        .get(&id)
        .await
        .ok_or_else(|| (StatusCode::NOT_FOUND, format!("Project {id} not found")))?;
    read_rules(&project.root)
}

#[utoipa::path(
    put,
    path = "/api/projects/{id}/rules",
    request_body = RulesDto,
    responses(
        (status = 200, description = "Rules saved", body = RulesDto),
        (status = 404, description = "Project not found"),
        (status = 413, description = "Rules over 8192 bytes"),
        (status = 500, description = "Rules file unwritable")
    )
)]
pub async fn update_project_rules(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(payload): Json<RulesDto>,
) -> Result<Json<RulesDto>, (StatusCode, String)> {
    let project = state
        .projects
        .get(&id)
        .await
        .ok_or_else(|| (StatusCode::NOT_FOUND, format!("Project {id} not found")))?;
    write_rules(&project.root, payload)
}

#[utoipa::path(
    get,
    path = "/api/rules",
    responses(
        (status = 200, description = "Global Rules, capped at 8 KiB", body = RulesDto),
        (status = 409, description = "No config root"),
        (status = 500, description = "Rules file unreadable")
    )
)]
pub async fn get_global_rules(
    State(state): State<AppState>,
) -> Result<Json<RulesDto>, (StatusCode, String)> {
    read_rules(global_rules_root(&state)?)
}

#[utoipa::path(
    put,
    path = "/api/rules",
    request_body = RulesDto,
    responses(
        (status = 200, description = "Rules saved", body = RulesDto),
        (status = 409, description = "No config root"),
        (status = 413, description = "Rules over 8192 bytes"),
        (status = 500, description = "Rules file unwritable")
    )
)]
pub async fn update_global_rules(
    State(state): State<AppState>,
    Json(payload): Json<RulesDto>,
) -> Result<Json<RulesDto>, (StatusCode, String)> {
    write_rules(global_rules_root(&state)?, payload)
}

#[derive(Serialize, Deserialize, ToSchema)]
pub struct EnvDto {
    pub names: Vec<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct EnvRequest {
    pub set: BTreeMap<String, String>,
    #[serde(default)]
    pub remove: Vec<String>,
}

fn env_name(name: &str) -> Result<(), (StatusCode, String)> {
    let mut chars = name.chars();
    let valid = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_');
    if valid {
        Ok(())
    } else {
        Err((
            StatusCode::BAD_REQUEST,
            format!("{name} is not a valid variable name"),
        ))
    }
}

fn env_names(env: &BTreeMap<String, String>) -> Json<EnvDto> {
    Json(EnvDto {
        names: env.keys().cloned().collect(),
    })
}

#[utoipa::path(
    get,
    path = "/api/projects/{id}/env",
    responses(
        (status = 200, description = "The names of the Project's environment variables, never their values", body = EnvDto),
        (status = 404, description = "Project not found")
    )
)]
pub async fn get_project_env(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<EnvDto>, (StatusCode, String)> {
    let project = state
        .projects
        .get(&id)
        .await
        .ok_or_else(|| (StatusCode::NOT_FOUND, format!("Project {id} not found")))?;
    Ok(env_names(&project.env))
}

#[utoipa::path(
    put,
    path = "/api/projects/{id}/env",
    request_body = EnvRequest,
    responses(
        (status = 200, description = "Environment saved; only the names come back", body = EnvDto),
        (status = 400, description = "A variable name is not valid"),
        (status = 404, description = "Project not found"),
        (status = 500, description = "projects.json unwritable")
    )
)]
pub async fn update_project_env(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(payload): Json<EnvRequest>,
) -> Result<Json<EnvDto>, (StatusCode, String)> {
    for name in payload.set.keys().chain(payload.remove.iter()) {
        env_name(name)?;
    }
    let mut env = state
        .projects
        .get(&id)
        .await
        .ok_or_else(|| (StatusCode::NOT_FOUND, format!("Project {id} not found")))?
        .env
        .clone();
    for name in &payload.remove {
        env.remove(name);
    }
    env.extend(payload.set);
    let project = state.projects.set_env(&id, env).await.map_err(|error| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Cannot save environment: {error}"),
        )
    })?;
    Ok(env_names(&project.env))
}

#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct McpServersQuery {
    pub project: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct McpServerDto {
    pub name: String,
    pub kind: String,
    pub summary: String,
    pub scope: String,
    pub gated: bool,
    pub enabled: bool,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub url: Option<String>,
    pub headers: HashMap<String, String>,
    pub can_login: bool,
    pub logged_in: bool,
}

#[utoipa::path(
    get,
    path = "/api/mcp/servers",
    params(McpServersQuery),
    responses(
        (status = 200, description = "Every configured MCP server", body = Vec<McpServerDto>),
        (status = 404, description = "Project not found"),
        (status = 500, description = "mcp.json unreadable")
    )
)]
pub async fn list_mcp_servers(
    State(state): State<AppState>,
    Query(query): Query<McpServersQuery>,
) -> Result<Json<Vec<McpServerDto>>, (StatusCode, String)> {
    let project = state.projects.get(&query.project).await.ok_or_else(|| {
        (
            StatusCode::NOT_FOUND,
            format!("Project {} not found", query.project),
        )
    })?;
    let Some(config_root) = state.config_root.as_deref() else {
        return Ok(Json(Vec::new()));
    };
    let servers = tools::mcpclient::servers(&config_root.join("mcp.json")).map_err(|error| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Cannot read MCP servers: {error}"),
        )
    })?;
    let dtos = servers
        .into_iter()
        .map(|server| {
            let listed = project.tools.iter().find(|tool| tool.name == server.name);
            McpServerDto {
                name: server.name,
                kind: server.kind.to_string(),
                summary: server.summary,
                scope: if server.gated { "project" } else { "global" }.to_string(),
                gated: server.gated,
                enabled: if server.gated {
                    listed.is_some_and(|tool| tool.enabled)
                } else {
                    true
                },
                command: server.command,
                args: server.args,
                url: server.url,
                headers: server.headers.into_iter().collect(),
                can_login: server.can_login,
                logged_in: server.logged_in,
            }
        })
        .collect();
    Ok(Json(dtos))
}

#[derive(Deserialize, ToSchema)]
pub struct McpServerRequest {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    #[serde(default)]
    pub gated: bool,
    #[serde(default)]
    pub project: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct McpTestDto {
    pub tools: Vec<String>,
    pub error: Option<String>,
}

pub(crate) fn mcp_file(state: &AppState) -> Result<PathBuf, (StatusCode, String)> {
    let root = state.config_root.as_deref().ok_or((
        StatusCode::CONFLICT,
        "This daemon has no config root, so MCP servers cannot be saved.".to_string(),
    ))?;
    Ok(root.join("mcp.json"))
}

pub(crate) fn server_name(name: &str) -> Result<(), (StatusCode, String)> {
    if !name.is_empty()
        && !matches!(name, "." | "..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        Ok(())
    } else {
        Err((
            StatusCode::BAD_REQUEST,
            "A server name needs letters, digits, '-' or '_'".to_string(),
        ))
    }
}

fn entry_of(request: &McpServerRequest) -> Result<serde_json::Value, (StatusCode, String)> {
    let command = request
        .command
        .as_deref()
        .map(str::trim)
        .filter(|command| !command.is_empty());
    let url = request
        .url
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty());
    if let Some(url) = url {
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return Err((
                StatusCode::BAD_REQUEST,
                "A server url needs http:// or https://".to_string(),
            ));
        }
    }
    match (command, url) {
        (Some(command), None) => Ok(serde_json::json!({
            "command": command,
            "args": request.args,
            "gated": request.gated,
        })),
        (None, Some(url)) => Ok(serde_json::json!({
            "url": url,
            "headers": request.headers,
            "gated": request.gated,
        })),
        _ => Err((
            StatusCode::BAD_REQUEST,
            "A server needs exactly one of a command or a url".to_string(),
        )),
    }
}

fn stored_entry(
    file: &std::path::Path,
    name: &str,
) -> Result<Option<serde_json::Value>, (StatusCode, String)> {
    let config = tools::mcp_config::read(file)
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error))?;
    Ok(config
        .get("mcpServers")
        .and_then(|servers| servers.get(name))
        .cloned())
}

async fn set_project_tool(
    state: &AppState,
    project: &str,
    name: &str,
    listed: bool,
) -> Result<(), (StatusCode, String)> {
    let current = state.projects.get(project).await.ok_or_else(|| {
        (
            StatusCode::NOT_FOUND,
            format!("Project {project} not found"),
        )
    })?;
    let mut tools = current.tools;
    tools.retain(|tool| tool.name != name);
    if listed {
        tools.push(ProjectTool {
            name: name.to_string(),
            url: String::new(),
            enabled: true,
        });
    }
    state
        .projects
        .update(project, None, None, Some(tools))
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
    Ok(())
}

async fn known_project(
    state: &AppState,
    project: Option<&str>,
) -> Result<(), (StatusCode, String)> {
    if let Some(id) = project {
        if state.projects.get(id).await.is_none() {
            return Err((StatusCode::NOT_FOUND, format!("Project {id} not found")));
        }
    }
    Ok(())
}

#[utoipa::path(
    post,
    path = "/api/mcp/servers",
    request_body = McpServerRequest,
    responses(
        (status = 201, description = "Server added"),
        (status = 400, description = "Bad name or entry"),
        (status = 404, description = "Project not found"),
        (status = 409, description = "Name already exists or no config root"),
        (status = 500, description = "mcp.json cannot be read or written")
    )
)]
pub async fn add_mcp_server(
    State(state): State<AppState>,
    Json(payload): Json<McpServerRequest>,
) -> Result<StatusCode, (StatusCode, String)> {
    server_name(&payload.name)?;
    let entry = entry_of(&payload)?;
    if payload.gated && payload.project.is_none() {
        return Err((
            StatusCode::BAD_REQUEST,
            "A Project-only server needs a Project".to_string(),
        ));
    }
    let file = mcp_file(&state)?;
    known_project(&state, payload.project.as_deref()).await?;
    if stored_entry(&file, &payload.name)?.is_some() {
        return Err((
            StatusCode::CONFLICT,
            format!("{} already exists", payload.name),
        ));
    }
    let name = payload.name.clone();
    tools::mcp_config::update(&file, |servers| {
        servers.insert(name.clone(), entry.clone());
        Ok(())
    })
    .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error))?;
    state.mcp_host.forget(&payload.name).await;
    if let Some(project) = payload.project.as_deref() {
        if let Err(error) = set_project_tool(&state, project, &payload.name, payload.gated).await {
            let name = payload.name.clone();
            let _ = tools::mcp_config::update(&file, |servers| {
                servers.remove(&name);
                Ok(())
            });
            return Err(error);
        }
    }
    Ok(StatusCode::CREATED)
}

#[utoipa::path(
    patch,
    path = "/api/mcp/servers/{name}",
    request_body = McpServerRequest,
    responses(
        (status = 200, description = "Server changed"),
        (status = 400, description = "Bad entry"),
        (status = 404, description = "Server or Project not found"),
        (status = 409, description = "No config root"),
        (status = 500, description = "mcp.json cannot be read or written")
    )
)]
pub async fn update_mcp_server(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(payload): Json<McpServerRequest>,
) -> Result<StatusCode, (StatusCode, String)> {
    server_name(&name)?;
    let entry = entry_of(&payload)?;
    let file = mcp_file(&state)?;
    known_project(&state, payload.project.as_deref()).await?;
    let Some(previous) = stored_entry(&file, &name)? else {
        return Err((StatusCode::NOT_FOUND, format!("{name} not found")));
    };
    tools::mcp_config::update(&file, |servers| {
        let stored = servers
            .get_mut(&name)
            .and_then(serde_json::Value::as_object_mut)
            .ok_or_else(|| format!("{name} is not an object"))?;
        if let Some(entry) = entry.as_object() {
            for (key, value) in entry {
                stored.insert(key.clone(), value.clone());
            }
            if entry.contains_key("command") {
                stored.remove("url");
                stored.remove("headers");
            } else {
                stored.remove("command");
                stored.remove("args");
            }
        }
        Ok(())
    })
    .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error))?;
    if previous.get("url") != entry.get("url") {
        crate::mcp_oauth::forget_login(&state, &file, &name).await?;
    }
    state.mcp_host.forget(&name).await;
    if let Some(project) = payload.project.as_deref() {
        if let Err(error) = set_project_tool(&state, project, &name, payload.gated).await {
            let restore = previous.clone();
            let stored = name.clone();
            let _ = tools::mcp_config::update(&file, |servers| {
                servers.insert(stored.clone(), restore.clone());
                Ok(())
            });
            return Err(error);
        }
    }
    Ok(StatusCode::OK)
}

#[utoipa::path(
    delete,
    path = "/api/mcp/servers/{name}",
    responses(
        (status = 204, description = "Server removed"),
        (status = 404, description = "Server not found"),
        (status = 409, description = "No config root"),
        (status = 500, description = "mcp.json cannot be read or written")
    )
)]
pub async fn remove_mcp_server(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<StatusCode, (StatusCode, String)> {
    let file = mcp_file(&state)?;
    if stored_entry(&file, &name)?.is_none() {
        return Err((StatusCode::NOT_FOUND, format!("{name} not found")));
    }
    tools::mcp_config::update(&file, |servers| {
        servers.remove(&name);
        Ok(())
    })
    .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error))?;
    crate::mcp_oauth::forget_login(&state, &file, &name).await?;
    state.mcp_host.forget(&name).await;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/api/mcp/servers/test",
    request_body = McpServerRequest,
    responses(
        (status = 200, description = "The tools the server lists, or why it failed", body = McpTestDto),
        (status = 400, description = "Bad name or entry"),
        (status = 404, description = "Project not found")
    )
)]
pub async fn test_mcp_server(
    State(state): State<AppState>,
    Json(payload): Json<McpServerRequest>,
) -> Result<Json<McpTestDto>, (StatusCode, String)> {
    server_name(&payload.name)?;
    let entry = entry_of(&payload)?;
    let root = match payload.project.as_deref() {
        Some(id) => state
            .projects
            .get(id)
            .await
            .map(|project| project.root)
            .ok_or_else(|| (StatusCode::NOT_FOUND, format!("Project {id} not found")))?,
        None => state.config_root.clone().unwrap_or_default(),
    };
    let registry = tools::mcpclient::McpRegistry::one(&root, &payload.name, entry)
        .map_err(|error| (StatusCode::BAD_REQUEST, error))?;
    let (tools, error) = match registry
        .test(&payload.name, tools::mcpclient::CONNECT_TIMEOUT)
        .await
    {
        Ok(tools) => (tools, None),
        Err(error) => (Vec::new(), Some(error)),
    };
    Ok(Json(McpTestDto { tools, error }))
}

#[utoipa::path(
    get,
    path = "/api/sessions",
    params(ListSessionsQuery),
    responses(
        (status = 200, description = "List sessions", body = Vec<SessionDto>)
    )
)]
pub async fn list_sessions(
    State(state): State<AppState>,
    Query(query): Query<ListSessionsQuery>,
) -> Json<Vec<SessionDto>> {
    let list = state.sessions.list(query.project_id.as_deref()).await;
    let dtos = list.into_iter().map(session_dto).collect();
    Json(dtos)
}

#[utoipa::path(
    post,
    path = "/api/sessions",
    request_body = CreateSessionRequest,
    responses(
        (status = 201, description = "Session created", body = SessionDto),
        (status = 404, description = "Project not found")
    )
)]
pub async fn create_session(
    State(state): State<AppState>,
    Json(payload): Json<CreateSessionRequest>,
) -> Result<(StatusCode, Json<SessionDto>), (StatusCode, String)> {
    if state.projects.get(&payload.project_id).await.is_none() {
        return Err((StatusCode::NOT_FOUND, "Project not found".into()));
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;

    let default_model = state.settings.read().await.default_model.clone();

    let meta = SessionMeta {
        id: generate_id("ses"),
        project_id: payload.project_id,
        title: payload.title.unwrap_or_else(|| "New Session".into()),
        model: payload.model.unwrap_or(default_model),
        thought_level: payload.thought_level.filter(|l| !l.trim().is_empty()),
        created_at: now,
        updated_at: now,
        last_used_at: Some(now),
        prompt_hashes: HashMap::new(),
        ..SessionMeta::default()
    };

    let saved = state
        .sessions
        .insert(meta)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Ok((StatusCode::CREATED, Json(session_dto(saved))))
}

#[utoipa::path(
    patch,
    path = "/api/sessions/{id}",
    request_body = UpdateSessionRequest,
    responses(
        (status = 200, description = "Session updated", body = SessionDto),
        (status = 404, description = "Session not found")
    )
)]
pub async fn update_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(payload): Json<UpdateSessionRequest>,
) -> Result<Json<SessionDto>, (StatusCode, String)> {
    let mut updated = state
        .sessions
        .get(&id)
        .await
        .ok_or_else(|| (StatusCode::NOT_FOUND, format!("Session not found: {id}")))?;
    if payload.model.is_some() || payload.thought_level.is_some() {
        crate::session_setup::configure(&state, &mut updated, payload.model, payload.thought_level)
            .await?;
    }
    updated.updated_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    state
        .sessions
        .save(&updated)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
    if let Some(title) = payload.title {
        updated = state
            .sessions
            .update_title(&id, &title)
            .await
            .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
    } else if let Some(current) = state.sessions.get(&id).await {
        updated = current;
    }
    Ok(Json(session_dto(updated)))
}

#[utoipa::path(
    delete,
    path = "/api/sessions/{id}",
    responses(
        (status = 200, description = "Session deleted", body = SessionDto),
        (status = 404, description = "Session not found")
    )
)]
pub async fn delete_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<SessionDto>, (StatusCode, String)> {
    let deleted = state
        .sessions
        .delete(&id)
        .await
        .map_err(|e| (StatusCode::NOT_FOUND, e.to_string()))?;
    state.supervisor.forget(&id).await;

    Ok(Json(session_dto(deleted)))
}

fn session_dto(s: SessionMeta) -> SessionDto {
    SessionDto {
        id: s.id,
        project_id: s.project_id,
        title: s.title,
        model: s.model,
        thought_level: s.thought_level,
        created_at: s.created_at,
        updated_at: s.updated_at,
        parent_id: s
            .reviewer
            .as_ref()
            .map(|reviewer| reviewer.parent_id.clone()),
        reviewer_role: s.reviewer.map(|reviewer| reviewer.role),
    }
}

#[utoipa::path(
    post,
    path = "/api/sessions/{id}/prompt",
    request_body = PromptRequest,
    responses(
        (status = 200, description = "Prompt submitted"),
        (status = 400, description = "Session is a one-shot goldfish"),
        (status = 404, description = "Session not found")
    )
)]
pub async fn prompt_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(payload): Json<PromptRequest>,
) -> Result<StatusCode, (StatusCode, String)> {
    reject_one_shot(&state, &id).await?;
    crate::turn::prompt(&state, &id, payload)
        .await
        .map(|()| StatusCode::OK)
}

/// `400` when the Session is a one-shot goldfish; every HTTP and subagent entry point shares it.
async fn reject_one_shot(state: &AppState, id: &str) -> Result<(), (StatusCode, String)> {
    match state.sessions.get(id).await {
        Some(meta) => crate::supervision::ensure_not_one_shot(&meta),
        None => Err((StatusCode::NOT_FOUND, "Session not found".into())),
    }
}

#[utoipa::path(
    post,
    path = "/api/sessions/{id}/steer",
    request_body = SteerRequest,
    responses(
        (status = 200, description = "Steer queued"),
        (status = 404, description = "Session not found"),
        (status = 400, description = "The Session is a one-shot goldfish")
    )
)]
pub async fn steer_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(payload): Json<SteerRequest>,
) -> Result<StatusCode, (StatusCode, String)> {
    reject_one_shot(&state, &id).await?;
    crate::turn::steer(&state, &id, payload)
        .await
        .map(|()| StatusCode::OK)
}

#[utoipa::path(
    post,
    path = "/api/sessions/{id}/cancel",
    responses(
        (status = 200, description = "Session cancellation requested"),
        (status = 404, description = "Session not found")
    )
)]
pub async fn cancel_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, (StatusCode, String)> {
    state.supervisor.cancel(&state, &id, true).await?;
    Ok(StatusCode::OK)
}

#[utoipa::path(
    get,
    path = "/api/settings",
    responses(
        (status = 200, description = "Current settings", body = Settings)
    )
)]
pub async fn get_settings(State(state): State<AppState>) -> Json<Settings> {
    let settings = state.settings.read().await;
    Json(settings.clone())
}

#[utoipa::path(
    put,
    path = "/api/settings",
    request_body = Settings,
    responses(
        (status = 200, description = "Settings updated", body = Settings),
        (status = 400, description = "Invalid settings"),
        (status = 422, description = "A field is missing: <field>")
    )
)]
pub async fn update_settings(
    State(state): State<AppState>,
    Json(payload): Json<Settings>,
) -> Result<Json<Settings>, (StatusCode, String)> {
    let mut payload = payload;
    payload.allowed_roots = state.settings.read().await.allowed_roots.clone();
    if !payload.base_url.is_empty() {
        payload.base_url = crate::state::normalize_base_url(&payload.base_url)
            .map_err(|error| (StatusCode::BAD_REQUEST, error))?;
    }
    if payload.title_model.len() > 256
        || payload.title_model.chars().any(char::is_whitespace)
        || !payload
            .title_model
            .split_once('/')
            .is_some_and(|(provider, model)| !provider.is_empty() && !model.is_empty())
    {
        return Err((
            StatusCode::BAD_REQUEST,
            "Title model must be provider/model".into(),
        ));
    }
    if !state
        .models
        .entries()
        .await
        .iter()
        .any(|entry| entry.id == payload.default_model)
    {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("Unknown model: {}", payload.default_model),
        ));
    }
    state.supervisor.validate_defaults(&state, &payload).await?;
    crate::state::save_settings(state.data_root.root(), &payload)
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error))?;
    let mut settings = state.settings.write().await;
    *settings = payload.clone();
    Ok(Json(payload))
}

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ToolKeyDto {
    /// Settings key name: `brave`, `exa`, `jina`, `firecrawl`, `parallel` or `github`.
    pub name: String,
    pub variable: String,
    pub set: bool,
}

#[derive(Deserialize, ToSchema)]
pub struct ToolKeyRequest {
    pub value: String,
}

fn tool_key_dto(name: &str, variable: &str, set: bool) -> ToolKeyDto {
    ToolKeyDto {
        name: name.to_string(),
        variable: variable.to_string(),
        set,
    }
}

fn tool_keys_file_of(state: &AppState) -> Result<PathBuf, (StatusCode, String)> {
    state.tool_keys_file.clone().ok_or((
        StatusCode::CONFLICT,
        "This daemon has no config root, so tool keys cannot be saved.".to_string(),
    ))
}

#[utoipa::path(
    get,
    path = "/api/tool-keys",
    responses(
        (status = 200, description = "Tool keys and whether each is set", body = [ToolKeyDto]),
        (status = 409, description = "No config root")
    )
)]
pub async fn list_tool_keys(
    State(state): State<AppState>,
) -> Result<Json<Vec<ToolKeyDto>>, (StatusCode, String)> {
    let path = tool_keys_file_of(&state)?;
    let stored = store::tool_keys::read(&path)
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
    let keys = store::tool_keys::NAMES
        .iter()
        .map(|(name, variable)| tool_key_dto(name, variable, stored.contains_key(*variable)))
        .collect();
    Ok(Json(keys))
}

#[utoipa::path(
    put,
    path = "/api/tool-keys/{name}",
    request_body = ToolKeyRequest,
    params(("name" = String, Path, description = "brave, exa, jina, firecrawl, parallel or github")),
    responses(
        (status = 200, description = "Key saved; the next tool call uses it", body = ToolKeyDto),
        (status = 400, description = "Value too long"),
        (status = 404, description = "Unknown tool key"),
        (status = 409, description = "No config root")
    )
)]
pub async fn set_tool_key(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(payload): Json<ToolKeyRequest>,
) -> Result<Json<ToolKeyDto>, (StatusCode, String)> {
    let path = tool_keys_file_of(&state)?;
    let Some(variable) = store::tool_keys::variable(&name) else {
        return Err((StatusCode::NOT_FOUND, format!("Unknown tool key {name}")));
    };
    let value = payload.value.trim();
    if value.len() > 4096 {
        return Err((StatusCode::BAD_REQUEST, "Key is too long".into()));
    }
    store::tool_keys::set(&path, variable, value)
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
    Ok(Json(tool_key_dto(&name, variable, !value.is_empty())))
}

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PromptDto {
    pub id: String,
    pub default_hash: String,
    pub override_hash: Option<String>,
    pub active_hash: String,
    pub differs: bool,
    pub error: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct UpdatePromptRequest {
    pub text: String,
}

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PromptTextDto {
    pub id: String,
    pub text: String,
}

fn prompt_dto(info: PromptInfo) -> PromptDto {
    PromptDto {
        id: info.id,
        default_hash: info.default_hash,
        override_hash: info.override_hash,
        active_hash: info.active_hash,
        differs: info.differs,
        error: info.error,
    }
}

fn prompt_error(error: prompts::PromptError) -> (StatusCode, String) {
    let status = match error {
        prompts::PromptError::NotFound { .. } => StatusCode::NOT_FOUND,
        _ => StatusCode::BAD_REQUEST,
    };
    (status, error.to_string())
}

#[utoipa::path(
    get,
    path = "/api/prompts",
    responses(
        (status = 200, description = "Prompt ids with their hashes", body = Vec<PromptDto>)
    )
)]
pub async fn list_prompts(State(state): State<AppState>) -> Json<Vec<PromptDto>> {
    Json(state.prompts.list().into_iter().map(prompt_dto).collect())
}

#[utoipa::path(
    get,
    path = "/api/prompts/{id}",
    responses(
        (status = 200, description = "Active text of one prompt", body = PromptTextDto),
        (status = 404, description = "Unknown prompt id")
    )
)]
pub async fn get_prompt(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<PromptTextDto>, (StatusCode, String)> {
    let text = state
        .prompts
        .text(&id)
        .ok_or((StatusCode::NOT_FOUND, format!("prompt not found: {id}")))?;
    Ok(Json(PromptTextDto { id, text }))
}

#[utoipa::path(
    put,
    path = "/api/prompts/{id}",
    request_body = UpdatePromptRequest,
    responses(
        (status = 200, description = "Override written", body = PromptDto),
        (status = 400, description = "The override text is invalid"),
        (status = 404, description = "Unknown prompt id")
    )
)]
pub async fn update_prompt(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(payload): Json<UpdatePromptRequest>,
) -> Result<Json<PromptDto>, (StatusCode, String)> {
    state
        .prompts
        .set_override(&id, &payload.text)
        .map_err(prompt_error)?;
    let info = state
        .prompts
        .list()
        .into_iter()
        .find(|info| info.id == id)
        .ok_or((StatusCode::NOT_FOUND, format!("prompt not found: {id}")))?;
    Ok(Json(prompt_dto(info)))
}

#[utoipa::path(
    delete,
    path = "/api/prompts/{id}",
    responses(
        (status = 200, description = "Override removed", body = PromptDto),
        (status = 404, description = "Unknown prompt id")
    )
)]
pub async fn delete_prompt(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<PromptDto>, (StatusCode, String)> {
    state.prompts.remove_override(&id).map_err(prompt_error)?;
    let info = state
        .prompts
        .list()
        .into_iter()
        .find(|info| info.id == id)
        .ok_or((StatusCode::NOT_FOUND, format!("prompt not found: {id}")))?;
    Ok(Json(prompt_dto(info)))
}

#[utoipa::path(
    get,
    path = "/api/models",
    responses(
        (status = 200, description = "List known models", body = Vec<ModelEntry>)
    )
)]
pub async fn list_models(State(state): State<AppState>) -> Json<Vec<ModelEntry>> {
    Json(state.models.entries().await)
}

#[utoipa::path(
    post,
    path = "/api/models/refresh",
    responses(
        (status = 200, description = "Refreshed model list", body = Vec<ModelEntry>),
        (status = 500, description = "Catalogue persistence error")
    )
)]
pub async fn refresh_models(
    State(state): State<AppState>,
) -> Result<Json<Vec<ModelEntry>>, (StatusCode, String)> {
    state
        .models
        .refresh()
        .await
        .map(Json)
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))
}

/// One Craft app the Project drawer can switch on for a Project.
#[derive(Serialize, ToSchema)]
pub struct CraftAppDto {
    pub name: String,
    pub label: String,
    pub summary: String,
    /// The app's page on getartcraft.com, for when its editor is not installed.
    pub url: String,
    /// The app's web editor under the daemon, empty when its bundle is not installed.
    pub web: String,
    pub installed: bool,
}

#[utoipa::path(
    get,
    path = "/api/craft",
    responses(
        (status = 200, description = "Craft apps with a working MCP server and a web bundle", body = Vec<CraftAppDto>)
    )
)]
pub async fn list_craft() -> Json<Vec<CraftAppDto>> {
    let root = tools::craft::web_root();
    let mut apps = vec![CraftAppDto {
        name: tools::figcraft::SERVER.to_string(),
        label: "FigCraft".to_string(),
        summary: tools::figcraft::SUMMARY.to_string(),
        url: "https://getartcraft.com/apps/figcraft".to_string(),
        web: String::new(),
        installed: tools::craft::installed(tools::figcraft::CLI),
    }];
    apps.extend(tools::craft::APPS.iter().map(|app| CraftAppDto {
        name: app.name.to_string(),
        label: app.label.to_string(),
        summary: app.summary.to_string(),
        url: app.url.to_string(),
        web: tools::craft::editor(&root, app.name).unwrap_or_default(),
        installed: tools::craft::installed(app.cli),
    }));
    Json(apps)
}

/// The daemon's own version string, from the build stamp when there is one.
#[derive(Serialize, utoipa::ToSchema)]
#[schema(as = VersionDto)]
pub struct VersionDto {
    pub version: String,
}

/// The running daemon's version, so the web can show a stale client.
#[utoipa::path(
    get,
    path = "/api/version",
    responses((status = 200, description = "Version", body = VersionDto))
)]
pub async fn version() -> Json<VersionDto> {
    Json(VersionDto {
        version: option_env!("EMBERLOOP_BUILD_VERSION")
            .unwrap_or(env!("CARGO_PKG_VERSION"))
            .to_owned(),
    })
}

pub fn build_router(state: AppState) -> Router {
    let providers = crate::providers::router();
    Router::new()
        .route("/api/projects", get(list_projects).post(create_project))
        .route("/api/projects/clone", post(clone_project))
        .route(
            "/api/projects/{id}",
            patch(update_project).delete(delete_project),
        )
        .route("/api/projects/{id}/design", get(get_project_design))
        .route(
            "/api/projects/{id}/rules",
            get(get_project_rules).put(update_project_rules),
        )
        .route(
            "/api/projects/{id}/env",
            get(get_project_env).put(update_project_env),
        )
        .route("/api/rules", get(get_global_rules).put(update_global_rules))
        .route(
            "/api/mcp/servers",
            get(list_mcp_servers).post(add_mcp_server),
        )
        .route("/api/mcp/servers/test", post(test_mcp_server))
        .route(
            "/api/mcp/servers/{name}/login",
            post(crate::mcp_oauth::start_login).delete(crate::mcp_oauth::logout),
        )
        .route("/api/mcp/oauth/callback", get(crate::mcp_oauth::callback))
        .route(
            "/api/mcp/servers/{name}",
            patch(update_mcp_server).delete(remove_mcp_server),
        )
        .route("/api/figcraft/live/", get(crate::design::live))
        .route("/api/sessions", get(list_sessions).post(create_session))
        .route(
            "/api/sessions/{id}",
            patch(update_session).delete(delete_session),
        )
        .route(
            "/api/sessions/{id}/prompt",
            post(prompt_session).layer(axum::extract::DefaultBodyLimit::max(70 * 1024 * 1024)),
        )
        .route("/api/sessions/{id}/steer", post(steer_session))
        .route("/api/sessions/{id}/cancel", post(cancel_session))
        .route(
            "/api/sessions/{id}/mcp/list",
            post(crate::mcp_host::list)
                .layer(axum::extract::DefaultBodyLimit::max(16 * 1024 * 1024)),
        )
        .route(
            "/api/sessions/{id}/mcp/call",
            post(crate::mcp_host::call)
                .layer(axum::extract::DefaultBodyLimit::max(16 * 1024 * 1024)),
        )
        .route("/api/builds", get(crate::build::list))
        .route(
            "/api/sessions/{id}/build",
            post(crate::build::link).get(crate::build::detail),
        )
        .route(
            "/api/sessions/{id}/subagents",
            post(crate::supervision::action),
        )
        .route("/api/sessions/{id}/file", get(crate::files::session_file))
        .route("/api/fs", get(crate::fs::list_folders))
        .route("/api/fs/mkdir", post(crate::fs::make_folder))
        .route(
            "/api/sessions/{id}/events",
            get(
                |state: State<AppState>, path: Path<String>, query: Query<EventsQuery>| {
                    session_events_handler(state.0, path.0, query)
                },
            ),
        )
        .route(
            "/api/sessions/{id}/history",
            get(crate::sse::session_history_handler),
        )
        .route(
            "/api/sessions/{id}/usage",
            get(crate::usage::session_usage_handler),
        )
        .route("/api/personas", get(crate::personas::list_personas))
        .route("/api/skills", get(crate::skills::list_skills))
        .route("/api/skills/{name}", get(crate::skills::skill_detail))
        .route(
            "/api/skills/{name}/history",
            get(crate::skills::skill_history),
        )
        .route("/api/version", get(version))
        .route("/api/settings", get(get_settings).put(update_settings))
        .route("/api/tool-keys", get(list_tool_keys))
        .route("/api/tool-keys/{name}", axum::routing::put(set_tool_key))
        .route("/api/models", get(list_models))
        .route("/api/models/refresh", post(refresh_models))
        .route("/api/craft", get(list_craft))
        .route("/api/prompts", get(list_prompts))
        .route(
            "/api/prompts/{id}",
            get(get_prompt).put(update_prompt).delete(delete_prompt),
        )
        .route("/api/status/system", get(crate::status::get_system_status))
        .route(
            "/api/status/binaries",
            get(crate::status::get_binaries_status),
        )
        .route("/api/status/tokens", get(crate::status::get_token_status))
        .route(
            "/api/status/sessions/events",
            get(crate::sse::status_events_handler),
        )
        .route("/openapi.json", get(|| async { Json(ApiDoc::openapi()) }))
        .merge(providers)
        .merge(crate::transcribe::router())
        .merge(crate::push::router())
        .with_state(state)
}

#[cfg(test)]
mod prompt_routes_tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use emberloop_core::events::EventBus;
    use std::sync::Arc;
    use store::{DataRoot, ProjectsStore, SessionsStore};
    use tempfile::tempdir;
    use tower::ServiceExt;

    async fn app() -> Router {
        let dir = tempdir().unwrap();
        let data_root = DataRoot::new(dir.path());
        let projects = ProjectsStore::load(data_root.projects_file())
            .await
            .unwrap();
        let sessions = SessionsStore::load(data_root.clone()).await.unwrap();
        std::mem::forget(dir);
        build_router(AppState::new(
            data_root,
            projects,
            sessions,
            Arc::new(EventBus::default()),
        ))
    }
    async fn json(response: axum::response::Response) -> serde_json::Value {
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn figcraft_proxy_accepts_the_upstream_normalized_trailing_slash() {
        let response = app()
            .await
            .oneshot(
                Request::builder()
                    .uri("/api/figcraft/live/?file=test&token=test")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn design_reports_unavailable_instead_of_a_detached_canvas() {
        let app = app().await;
        let root = tempdir().unwrap();
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/projects")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::json!({"name":"Design", "root":root.path()}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let project = json(response).await;
        let response = app
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/projects/{}/design",
                        project["id"].as_str().unwrap()
                    ))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn version_reports_the_build_version() {
        let response = app()
            .await
            .oneshot(
                Request::builder()
                    .uri("/api/version")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            json(response).await["version"],
            option_env!("EMBERLOOP_BUILD_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
        );
    }

    #[tokio::test]
    async fn tool_keys_are_listed_written_and_cleared() {
        let dir = tempfile::tempdir().unwrap();
        let data_root = DataRoot::new(dir.path());
        let keys_file = dir.path().join("config/tool-keys.json");
        let projects = ProjectsStore::load(data_root.projects_file())
            .await
            .unwrap();
        let sessions = SessionsStore::load(data_root.clone()).await.unwrap();
        let app = build_router(
            AppState::new(data_root, projects, sessions, Arc::new(EventBus::default()))
                .with_tool_keys_file(&keys_file),
        );

        let listed = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/tool-keys")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(listed.status(), StatusCode::OK);
        let listed = json(listed).await;
        assert_eq!(listed.as_array().unwrap().len(), 6, "{listed}");
        assert!(listed
            .as_array()
            .unwrap()
            .iter()
            .all(|key| key["set"] == false));

        let written = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/api/tool-keys/brave")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"value":"secret"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(written.status(), StatusCode::OK);
        assert_eq!(json(written).await["set"], true);
        let text = std::fs::read_to_string(&keys_file).unwrap();
        assert!(text.contains("\"BRAVE_API_KEY\": \"secret\""), "{text}");

        let listed = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/tool-keys")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let listed = json(listed).await;
        assert_eq!(listed[0]["name"], "brave");
        assert_eq!(listed[0]["set"], true);

        let cleared = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/api/tool-keys/brave")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"value":""}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(json(cleared).await["set"], false);
        assert!(!std::fs::read_to_string(&keys_file)
            .unwrap()
            .contains("BRAVE_API_KEY"));

        let unknown = app
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/api/tool-keys/nope")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"value":"x"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn prompt_overrides_are_listed_written_and_deleted() {
        let app = app().await;

        let listed = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/prompts")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(listed.status(), StatusCode::OK);
        let listed = json(listed).await;
        let policy = listed
            .as_array()
            .unwrap()
            .iter()
            .find(|prompt| prompt["id"] == "policy")
            .unwrap();
        assert!(policy["overrideHash"].is_null());
        assert_eq!(policy["differs"], false);

        let written = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/api/prompts/policy")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"text":"Custom {{ project_name }}"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(written.status(), StatusCode::OK);
        let written = json(written).await;
        assert_eq!(written["differs"], true);
        assert_eq!(written["activeHash"], written["overrideHash"]);

        let fetched = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/prompts/policy")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(fetched.status(), StatusCode::OK);
        assert_eq!(json(fetched).await["text"], "Custom {{ project_name }}");
        let deleted = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri("/api/prompts/policy")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(deleted.status(), StatusCode::OK);
        let deleted = json(deleted).await;
        assert!(deleted["overrideHash"].is_null());
        assert_eq!(deleted["differs"], false);
        assert_eq!(deleted["activeHash"], deleted["defaultHash"]);
    }

    #[tokio::test]
    async fn prompt_proposal_routes_are_gone() {
        let app = app().await;
        let old = concat!("/api/prompt-", "proposals");
        for (method, uri) in [
            ("GET", old.to_string()),
            ("POST", format!("{old}/policy/approve")),
            ("DELETE", format!("{old}/policy")),
        ] {
            let request = Request::builder()
                .method(method)
                .uri(&uri)
                .body(Body::empty())
                .unwrap();
            assert_eq!(
                app.clone().oneshot(request).await.unwrap().status(),
                StatusCode::NOT_FOUND,
                "{method} {uri}"
            );
        }
    }

    struct RecordingDriver {
        woken: std::sync::Mutex<Vec<String>>,
    }

    #[async_trait::async_trait]
    impl crate::driver::SessionDriver for RecordingDriver {
        async fn prompt(
            &self,
            _session_id: &str,
            _text: &str,
            _images: Vec<PromptImageDto>,
        ) -> Result<(), String> {
            Ok(())
        }
        async fn cancel(&self, _session_id: &str) -> Result<(), String> {
            Ok(())
        }
        async fn wake(
            &self,
            _session_id: &str,
            text: &str,
            _images: Vec<PromptImageDto>,
        ) -> Result<(), String> {
            self.woken.lock().unwrap().push(text.to_string());
            Ok(())
        }
        async fn connect(&self, _session_id: &str) -> Result<(), String> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn a_steer_during_a_turn_waits_for_the_proxy_and_never_wakes_the_harness() {
        let dir = tempdir().unwrap();
        let data_root = DataRoot::new(dir.path());
        let projects = ProjectsStore::load(data_root.projects_file())
            .await
            .unwrap();
        let sessions = SessionsStore::load(data_root.clone()).await.unwrap();
        sessions
            .insert(SessionMeta {
                id: "ses_1".into(),
                project_id: "proj_1".into(),
                title: "Steer".into(),
                created_at: 1,
                updated_at: 1,
                ..SessionMeta::default()
            })
            .await
            .unwrap();
        let driver = Arc::new(RecordingDriver {
            woken: std::sync::Mutex::new(Vec::new()),
        });
        let state = AppState::new(data_root, projects, sessions, Arc::new(EventBus::default()))
            .with_driver(driver.clone());
        state.steers.queue("ses_1").set_turn_active(true).await;
        let response = build_router(state.clone())
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/sessions/ses_1/steer")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"text":"go left"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert!(driver.woken.lock().unwrap().is_empty());
        assert_eq!(state.steers.queue("ses_1").pending_len().await, 1);
    }

    #[tokio::test]
    async fn a_steer_on_an_idle_session_is_woken_once_and_marked_delivered() {
        let dir = tempdir().unwrap();
        let data_root = DataRoot::new(dir.path());
        let projects = ProjectsStore::load(data_root.projects_file())
            .await
            .unwrap();
        projects
            .insert(store::Project {
                id: "proj_1".into(),
                name: "demo".into(),
                root: dir.path().to_path_buf(),
                tools: Vec::new(),
                env: Default::default(),
            })
            .await
            .unwrap();
        let sessions = SessionsStore::load(data_root.clone()).await.unwrap();
        sessions
            .insert(SessionMeta {
                id: "ses_1".into(),
                project_id: "proj_1".into(),
                title: "Steer".into(),
                created_at: 1,
                updated_at: 1,
                ..SessionMeta::default()
            })
            .await
            .unwrap();
        let driver = Arc::new(RecordingDriver {
            woken: std::sync::Mutex::new(Vec::new()),
        });
        let bus = Arc::new(EventBus::default());
        let mut published = bus.subscribe();
        let app = build_router(
            AppState::new(data_root, projects, sessions, Arc::clone(&bus))
                .with_driver(driver.clone()),
        );

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/sessions/ses_1/steer")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"text":"steer: look at line 4"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            driver.woken.lock().unwrap().as_slice(),
            ["steer: look at line 4"]
        );

        let mut delivered = false;
        while let Ok(event) = published.try_recv() {
            if event.kind == emberloop_core::events::EventKind::SteerDelivered {
                assert_eq!(event.data["route"], "sent at idle");
                delivered = true;
            }
        }
        assert!(delivered, "steer_delivered event published");
    }

    #[tokio::test]
    async fn a_prompt_during_a_turn_is_queued_as_a_steer() {
        let dir = tempdir().unwrap();
        let data_root = DataRoot::new(dir.path());
        let projects = ProjectsStore::load(data_root.projects_file())
            .await
            .unwrap();
        let sessions = SessionsStore::load(data_root.clone()).await.unwrap();
        sessions
            .insert(SessionMeta {
                id: "ses_1".into(),
                project_id: "proj_1".into(),
                title: "Busy".into(),
                ..SessionMeta::default()
            })
            .await
            .unwrap();
        let driver = Arc::new(RecordingDriver {
            woken: std::sync::Mutex::new(Vec::new()),
        });
        let bus = Arc::new(EventBus::default());
        let mut published = bus.subscribe();
        let state =
            AppState::new(data_root, projects, sessions, Arc::clone(&bus)).with_driver(driver);
        state.steers.queue("ses_1").set_turn_active(true).await;
        let app = build_router(state);

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/sessions/ses_1/prompt")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"text":"hold on","images":[]}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        let mut queued = 0;
        while let Ok(event) = published.try_recv() {
            assert_ne!(event.kind, emberloop_core::events::EventKind::Prompt);
            if event.kind == emberloop_core::events::EventKind::SteerQueued {
                assert_eq!(event.data["text"], "hold on");
                queued += 1;
            }
        }
        assert_eq!(queued, 1, "the message waits in the steer queue");
    }

    #[tokio::test]
    async fn unknown_placeholder_is_a_bad_request() {
        let app = app().await;
        let response = app
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/api/prompts/policy")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"text":"Custom {{ nope }}"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
    #[tokio::test]
    async fn title_settings_default_and_validate_the_sdk_model_id() {
        let app = app().await;
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/settings")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let settings = json(response).await;
        assert_eq!(settings["title_model"], "openrouter/openrouter/free");
        assert_eq!(settings["title_generation"], true);
        let mut bad = settings;
        bad["title_model"] = "not-a-provider-model".into();
        let response = app
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/api/settings")
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_vec(&bad).unwrap()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
}

#[cfg(test)]
mod skill_search_tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use emberloop_core::events::EventBus;
    use std::path::Path;
    use std::sync::Arc;
    use store::{DataRoot, ProjectsStore, SessionsStore};
    use tempfile::tempdir;
    use tower::ServiceExt;

    fn write_skill(root: &Path, name: &str, description: &str, hidden: bool) {
        let folder = root.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        let flag = if hidden {
            "disable-model-invocation: true\n"
        } else {
            ""
        };
        std::fs::write(
            folder.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: {description}\n{flag}---\n# {name}\n"),
        )
        .unwrap();
    }

    /// A router over a temp global skills root, with the tempdir leaked so it outlives the call.
    async fn app(skills: &Path) -> Router {
        let dir = tempdir().unwrap();
        let data_root = DataRoot::new(dir.path());
        let projects = ProjectsStore::load(data_root.projects_file())
            .await
            .unwrap();
        let sessions = SessionsStore::load(data_root.clone()).await.unwrap();
        std::mem::forget(dir);
        build_router(
            AppState::new(data_root, projects, sessions, Arc::new(EventBus::default()))
                .with_global_skills(skills),
        )
    }

    async fn names(app: Router, uri: &str) -> Vec<String> {
        let response = app
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let list: Vec<serde_json::Value> = serde_json::from_slice(&bytes).unwrap();
        list.iter()
            .map(|item| item["name"].as_str().unwrap().to_string())
            .collect()
    }

    #[tokio::test]
    async fn skills_search_puts_prefixes_first_alphabetically_and_ignores_case() {
        let dir = tempdir().unwrap();
        let skills = dir.path().join("global");
        write_skill(&skills, "delta", "deploy helper", false);
        write_skill(&skills, "deploy-rollback", "revert a rollout", false);
        write_skill(&skills, "deploy-canary", "ship to a slice", false);
        write_skill(&skills, "zeta", "unrelated", false);

        let found = names(app(&skills).await, "/api/skills?q=DEPLOY").await;
        assert_eq!(found, vec!["deploy-canary", "deploy-rollback", "delta"]);
    }

    #[tokio::test]
    async fn skills_search_includes_hidden_skills() {
        let dir = tempdir().unwrap();
        let skills = dir.path().join("global");
        write_skill(&skills, "deploy-quiet", "deploy helper", true);

        let found = names(app(&skills).await, "/api/skills?q=deploy").await;
        assert_eq!(found, vec!["deploy-quiet"]);
    }

    #[tokio::test]
    async fn skills_search_without_q_returns_every_skill_even_with_a_limit() {
        let dir = tempdir().unwrap();
        let skills = dir.path().join("global");
        write_skill(&skills, "one", "first", false);
        write_skill(&skills, "two", "second", false);

        assert_eq!(names(app(&skills).await, "/api/skills").await.len(), 2);
        assert_eq!(
            names(app(&skills).await, "/api/skills?q=&limit=1")
                .await
                .len(),
            2
        );
    }

    #[tokio::test]
    async fn skills_search_defaults_to_twenty_hits_and_caps_at_fifty() {
        let dir = tempdir().unwrap();
        let skills = dir.path().join("global");
        for index in 0..55 {
            write_skill(&skills, &format!("zebra-{index:02}"), "striped", false);
        }

        assert_eq!(
            names(app(&skills).await, "/api/skills?q=zebra").await.len(),
            20
        );
        assert_eq!(
            names(app(&skills).await, "/api/skills?q=zebra&limit=1000")
                .await
                .len(),
            50
        );
    }

    #[tokio::test]
    async fn skills_search_ranks_a_project_module_by_its_name() {
        let dir = tempdir().unwrap();
        let global = dir.path().join("global");
        write_skill(&global, "zeta", "unrelated words", false);
        let project = dir.path().join("proj");
        write_skill(
            &project.join(".agents/skills"),
            "media-audio",
            "sound",
            false,
        );
        std::fs::write(
            global.join("skill-modules.json"),
            serde_json::json!({"media": {"about": "audio and video", "skills": ["zeta"]}})
                .to_string(),
        )
        .unwrap();
        let data_root = DataRoot::new(dir.path());
        std::fs::write(
            data_root.projects_file(),
            serde_json::json!([{"id": "p1", "name": "P", "root": project}]).to_string(),
        )
        .unwrap();
        let projects = ProjectsStore::load(data_root.projects_file())
            .await
            .unwrap();
        let sessions = SessionsStore::load(data_root.clone()).await.unwrap();
        std::mem::forget(dir);
        let app = build_router(
            AppState::new(data_root, projects, sessions, Arc::new(EventBus::default()))
                .with_global_skills(&global),
        );

        assert_eq!(
            names(app, "/api/skills?q=MEDIA&project=p1").await,
            ["media-audio", "zeta"]
        );
    }
}

#[cfg(test)]
mod openapi_tests {
    use super::*;
    use utoipa::OpenApi;

    /// Every JSON route the web calls lives in the spec, so the generated client cannot drift.
    /// `/api/sessions/{id}/history` stays out on purpose: the web hand-writes that one.
    #[test]
    fn openapi_covers_every_json_route() {
        let doc = ApiDoc::openapi();
        let paths = doc.paths.paths;
        assert_eq!(
            paths.len(),
            56,
            "paths: {:?}",
            paths.keys().collect::<Vec<_>>()
        );
        let operations = paths
            .values()
            .map(|item| {
                [&item.get, &item.put, &item.post, &item.delete, &item.patch]
                    .iter()
                    .filter(|op| op.is_some())
                    .count()
            })
            .sum::<usize>();
        assert_eq!(operations, 74);

        for path in [
            "/api/skills",
            "/api/skills/{name}",
            "/api/skills/{name}/history",
            "/api/personas",
            "/api/version",
            "/api/transcribe",
            "/api/push/key",
            "/api/push/subscribe",
            "/api/push/unsubscribe",
            "/api/push/visible",
            "/api/push/test",
        ] {
            assert!(paths.contains_key(path), "{path} is missing from the spec");
        }

        let schemas = doc.components.expect("components").schemas;
        for name in [
            "SkillSummary",
            "SkillFile",
            "SkillDetail",
            "SkillBackup",
            "SkillHistory",
            "SkillUsageLine",
            "PushKey",
            "PushSubscription",
            "PushEndpoint",
            "PushVisibleRequest",
            "Transcript",
            "PersonaSummary",
            "VersionDto",
        ] {
            assert!(
                schemas.contains_key(name),
                "{name} is missing from the schemas"
            );
        }
    }

    /// `?projectId=<id>` narrows the list, so the spec has to name the parameter.
    #[test]
    fn list_sessions_takes_project_id() {
        let doc = ApiDoc::openapi();
        let item = doc
            .paths
            .paths
            .get("/api/sessions")
            .expect("/api/sessions is missing");
        let get = item.get.as_ref().expect("/api/sessions has no GET");
        let names = get
            .parameters
            .iter()
            .flatten()
            .filter_map(|parameter| match parameter {
                utoipa::openapi::RefOr::T(parameter) => Some(parameter.name.clone()),
                utoipa::openapi::RefOr::Ref(_) => None,
            })
            .collect::<Vec<_>>();
        assert!(
            names.iter().any(|name| name == "projectId"),
            "parameters: {names:?}"
        );
    }
}
