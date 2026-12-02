//! Read-only skill pages: every skill the daemon sees, one skill in full, and its change history.

use std::path::PathBuf;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use tools::skills::{self, Skill};
use tools::skillview::{self, Detail, History, Summary};
use utoipa::IntoParams;

use crate::state::AppState;

type Failure = (StatusCode, String);

/// Search hits per request when `q` is set, and the hard cap.
const DEFAULT_SEARCH_LIMIT: usize = 20;
const MAX_SEARCH_LIMIT: usize = 50;

/// `?project=<id>` narrows the list to one project's root plus the global root; `?q=` ranks the
/// skills and `?limit=` caps the hits.
#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SkillsQuery {
    /// Project id; omit for the global skill root alone.
    pub project: Option<String>,
    /// Search text; with it the list is ranked and `limit` applies.
    pub q: Option<String>,
    /// Hits to keep, default 20, cap 50.
    pub limit: Option<usize>,
}

/// The global skills root and every project root, the same roots a skill write reaches.
async fn roots(state: &AppState) -> (Option<PathBuf>, Vec<PathBuf>) {
    let projects = state
        .projects
        .list()
        .await
        .into_iter()
        .map(|p| p.root)
        .collect();
    (state.global_skills.clone(), projects)
}

/// Resolves a name against every root, so a project skill shadows a global one of the same name.
async fn find(state: &AppState, name: &str) -> Result<Skill, Failure> {
    let (global, projects) = roots(state).await;
    skillview::list(global.as_deref(), &projects)
        .into_iter()
        .find(|skill| skill.name == name)
        .ok_or((
            StatusCode::NOT_FOUND,
            format!("no agent skill named {name}"),
        ))
}

#[utoipa::path(get, path = "/api/skills", params(SkillsQuery),
    responses((status = 200, description = "Skill summaries, global and, with `project`, that Project's", body = Vec<Summary>)))]
pub async fn list_skills(
    State(state): State<AppState>,
    Query(query): Query<SkillsQuery>,
) -> Json<Vec<Summary>> {
    let (global, mut projects) = roots(&state).await;
    let scoped = query.project.is_some();
    if let Some(id) = query.project {
        projects = state
            .projects
            .get(&id)
            .await
            .map(|project| vec![project.root])
            .unwrap_or_default();
    }
    let found = skillview::list(global.as_deref(), &projects);
    let text = query.q.unwrap_or_default();
    let text = text.trim();
    if text.is_empty() {
        return Json(found.iter().map(skillview::summary).collect());
    }
    let modules = match (scoped, projects.first()) {
        (true, Some(project)) => skills::modules(global.as_deref(), project),
        _ => Vec::new(),
    };
    Json(ranked(&found, &modules, text, query.limit))
}

/// Prefix matches alphabetically first, then the rest by BM25 score above 0, capped by `limit`.
fn ranked(
    found: &[Skill],
    modules: &[skills::Module],
    text: &str,
    limit: Option<usize>,
) -> Vec<Summary> {
    let needle = text.to_lowercase();
    let mut ranked: Vec<&Skill> = found
        .iter()
        .filter(|skill| skill.name.starts_with(&needle))
        .collect();
    ranked.sort_by(|left, right| left.name.cmp(&right.name));
    ranked.extend(
        tools::skillsearch::score(found, modules, text)
            .into_iter()
            .map(|(index, _)| &found[index])
            .filter(|skill| !skill.name.starts_with(&needle)),
    );
    let limit = limit
        .filter(|n| *n > 0)
        .unwrap_or(DEFAULT_SEARCH_LIMIT)
        .min(MAX_SEARCH_LIMIT);
    ranked
        .into_iter()
        .take(limit)
        .map(skillview::summary)
        .collect()
}

#[utoipa::path(get, path = "/api/skills/{name}",
    responses((status = 200, description = "One skill in full", body = Detail),
              (status = 404, description = "No such skill, or its SKILL.md is unreadable")))]
pub async fn skill_detail(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<Detail>, Failure> {
    let skill = find(&state, &name).await?;
    skillview::detail(&skill).map(Json).ok_or((
        StatusCode::NOT_FOUND,
        format!("skill {name} has no readable SKILL.md"),
    ))
}

#[utoipa::path(get, path = "/api/skills/{name}/history",
    responses((status = 200, description = "Backups and usage lines of one skill", body = History),
              (status = 404, description = "No such skill")))]
pub async fn skill_history(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<History>, Failure> {
    let skill = find(&state, &name).await?;
    Ok(Json(skillview::history(&skill)))
}
