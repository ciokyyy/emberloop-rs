//! Build links: a build Session names the spec it works, and the daemon stores and reads it.
//! Ticket frontmatter is parsed here, hand-rolled like `tools/src/skills.rs`.
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, Mutex as StdMutex, OnceLock};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;

use crate::state::AppState;

type Error = (StatusCode, String);

/// A larger ticket file is cut before parsing: frontmatter that does not close inside the cap is
/// a parse failure, so a runaway file cannot slow the poll.
const MAX_FILE: u64 = 64 * 1024;
/// Longer parked text is cut: the whole text rides in the API answer.
const MAX_PARKED: usize = 2 * 1024;
const MAX_TITLE: usize = 120;
const STATUSES: [&str; 5] = ["todo", "in-progress", "in-review", "done", "parked"];

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    pub spec: String,
    pub started_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at_ms: Option<u64>,
}

#[derive(ToSchema)]
pub struct BuildRequest {
    /// Spec slug under `<Project root>/.scratch/<spec>`.
    pub spec: String,
    /// End the existing link for `spec` instead of making one.
    #[schema(default = false, required = false)]
    pub end: bool,
}

/// One `issues/NN-*.md` ticket; `parked` holds its `## Parked` section, `""` when none.
#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Ticket {
    pub number: String,
    pub status: String,
    pub blocked_by: Vec<String>,
    pub title: String,
    pub parked: String,
}

#[utoipa::path(post, path = "/api/sessions/{id}/build", request_body = BuildRequest,
    responses((status = 200, description = "Ticket table on link, `ended <spec>` on end", body = String),
    (status = 400, description = "Bad spec, unknown field, or spec without parseable tickets"),
    (status = 403, description = "Subagent caller"),
    (status = 404, description = "Session or link not found")))]
pub async fn link(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> Result<String, Error> {
    let (spec, end) = request(body)?;
    if !valid_spec(&spec) {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("bad spec {spec:?}: use letters, digits and inner dashes, at most 64"),
        ));
    }
    let session = state
        .sessions
        .get(&id)
        .await
        .ok_or((StatusCode::NOT_FOUND, format!("Session {id} not found")))?;
    // See docs/adr/0007-api-refuses-subagent-callers-on-http-routes.md
    if session.reviewer.is_some() {
        return Err((
            StatusCode::FORBIDDEN,
            "Subagents cannot link a build".to_string(),
        ));
    }
    let project = state.projects.get(&session.project_id).await.ok_or((
        StatusCode::NOT_FOUND,
        format!("Project {} not found", session.project_id),
    ))?;
    let path = state.data_root.session_dir(&id).join("build.json");
    let lock = lock_for(&id);
    let _guard = lock.lock().await;
    if end {
        let bytes = tokio::fs::read(&path)
            .await
            .map_err(|_| (StatusCode::NOT_FOUND, format!("no build linked for {spec}")))?;
        let mut link: Link = serde_json::from_slice(&bytes)
            .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
        if link.spec != spec {
            return Err((StatusCode::NOT_FOUND, format!("no build linked for {spec}")));
        }
        link.ended_at_ms = Some(now_ms());
        write_link(&path, &link).await?;
        return Ok(format!("ended {spec}"));
    }
    let issues = project.root.join(".scratch").join(&spec).join("issues");
    let missing = || {
        (
            StatusCode::BAD_REQUEST,
            format!("no ticket with frontmatter in {}", issues.display()),
        )
    };
    if !tokio::fs::metadata(&issues)
        .await
        .map(|meta| meta.is_dir())
        .unwrap_or(false)
    {
        return Err(missing());
    }
    let real = tokio::fs::canonicalize(&issues)
        .await
        .map_err(|_| missing())?;
    let root = tokio::fs::canonicalize(&project.root)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
    if !real.starts_with(&root) {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("spec {spec} leaves the Project root: {}", real.display()),
        ));
    }
    let list = real.clone();
    let tickets = tokio::task::spawn_blocking(move || read_spec(&list))
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?
        .map_err(|reason| (StatusCode::BAD_REQUEST, reason))?;
    write_link(
        &path,
        &Link {
            spec,
            started_at_ms: now_ms(),
            ended_at_ms: None,
        },
    )
    .await?;
    Ok(table(&real, &tickets))
}

/// How long an idle build stays in the list, and the backstop for a stuck `working`.
const DROP_MS: u64 = 30 * 60 * 1000;
const HARD_DROP_MS: u64 = 6 * 60 * 60 * 1000;
/// How much of `build-log.md` the spec page shows.
const LOG_LINES: usize = 20;

/// One live build's line in the sidebar.
#[derive(Clone, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BuildSummary {
    pub session_id: String,
    pub project_id: String,
    pub spec: String,
    pub total: usize,
    pub done: usize,
    pub parked: usize,
    pub building: bool,
    pub age_ms: u64,
}

/// A link read from disk, before the rules that decide whether the list shows it.
struct Linked {
    summary: BuildSummary,
    started_at_ms: u64,
    ended_at_ms: Option<u64>,
    tickets: Vec<Ticket>,
}

#[derive(Clone, Copy, PartialEq)]
enum LinkState {
    Live,
    Ended,
    Superseded,
    Unreadable,
    Complete,
    Quiet,
}

impl LinkState {
    fn name(self) -> &'static str {
        match self {
            LinkState::Live => "live",
            LinkState::Ended => "ended",
            LinkState::Superseded => "superseded",
            LinkState::Unreadable => "unreadable",
            LinkState::Complete => "complete",
            LinkState::Quiet => "quiet",
        }
    }
}

#[utoipa::path(get, path = "/api/builds",
    responses((status = 200, body = [BuildSummary])))]
pub async fn list(State(state): State<AppState>) -> Json<Vec<BuildSummary>> {
    let now = now_ms();
    let metas: Vec<store::SessionMeta> = state
        .sessions
        .list(None)
        .await
        .into_iter()
        .filter(|meta| meta.state != store::SessionState::Archived)
        .collect();
    let mut linked = Vec::new();
    for meta in &metas {
        let Some(project) = state.projects.get(&meta.project_id).await else {
            continue;
        };
        if let Some(record) = read_link(&state, meta, &project.root, now).await {
            linked.push(record);
        }
    }
    let mut live = Vec::new();
    for (index, record) in linked.iter().enumerate() {
        let working = family_working(&state, &metas, &record.summary.session_id).await;
        if classify(&linked, index, working) == LinkState::Live {
            live.push(record.summary.clone());
        }
    }
    Json(live)
}

/// What the spec page shows: the sidebar line plus the tickets, state and log tail.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BuildDetail {
    pub session_id: String,
    pub project_id: String,
    pub spec: String,
    pub total: usize,
    pub done: usize,
    pub parked: usize,
    pub building: bool,
    pub age_ms: u64,
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<String>,
    pub tickets: Vec<Ticket>,
    pub log_tail: String,
}

#[utoipa::path(get, path = "/api/sessions/{id}/build",
    responses((status = 200, body = BuildDetail),
    (status = 404, description = "Session or link not found")))]
pub async fn detail(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<BuildDetail>, Error> {
    let target = state
        .sessions
        .get(&id)
        .await
        .ok_or((StatusCode::NOT_FOUND, format!("Session {id} not found")))?;
    let now = now_ms();
    let metas: Vec<store::SessionMeta> = state
        .sessions
        .list(None)
        .await
        .into_iter()
        .filter(|meta| {
            meta.project_id == target.project_id
                && (meta.state != store::SessionState::Archived || meta.id == id)
        })
        .collect();
    let mut linked = Vec::new();
    for meta in &metas {
        let Some(project) = state.projects.get(&meta.project_id).await else {
            continue;
        };
        if let Some(record) = read_link(&state, meta, &project.root, now).await {
            linked.push(record);
        }
    }
    let index = linked
        .iter()
        .position(|record| record.summary.session_id == id)
        .ok_or((StatusCode::NOT_FOUND, format!("no build linked for {id}")))?;
    let working = family_working(&state, &metas, &id).await;
    let link_state = classify(&linked, index, working);
    let superseded_by = if link_state == LinkState::Superseded {
        superseder(&linked, index)
    } else {
        None
    };
    let record = &linked[index];
    let root = state
        .projects
        .get(&target.project_id)
        .await
        .ok_or((
            StatusCode::NOT_FOUND,
            format!("Project {} not found", target.project_id),
        ))?
        .root
        .clone();
    let spec = record.summary.spec.clone();
    let log_tail = tokio::task::spawn_blocking(move || read_log_tail(&root, &spec))
        .await
        .unwrap_or_default();
    let summary = record.summary.clone();
    Ok(Json(BuildDetail {
        session_id: summary.session_id,
        project_id: summary.project_id,
        spec: summary.spec,
        total: summary.total,
        done: summary.done,
        parked: summary.parked,
        building: summary.building,
        age_ms: summary.age_ms,
        state: link_state.name().to_string(),
        superseded_by,
        tickets: record.tickets.clone(),
        log_tail,
    }))
}

async fn read_link(
    state: &AppState,
    meta: &store::SessionMeta,
    project_root: &FsPath,
    now: u64,
) -> Option<Linked> {
    let file = state.data_root.session_dir(&meta.id).join("build.json");
    let bytes = tokio::fs::read(&file).await.ok()?;
    let link: Link = serde_json::from_slice(&bytes).ok()?;
    let root = project_root.to_path_buf();
    let spec = link.spec.clone();
    let link_file = file.clone();
    let (tickets, newest) =
        tokio::task::spawn_blocking(move || spec_snapshot(&root, &spec, &link_file))
            .await
            .ok()?;
    let done = tickets
        .iter()
        .filter(|ticket| ticket.status == "done")
        .count();
    let parked = tickets
        .iter()
        .filter(|ticket| ticket.status == "parked")
        .count();
    Some(Linked {
        summary: BuildSummary {
            session_id: meta.id.clone(),
            project_id: meta.project_id.clone(),
            spec: link.spec,
            total: tickets.len(),
            done,
            parked,
            building: tickets
                .iter()
                .any(|ticket| ticket.status == "in-progress" || ticket.status == "in-review"),
            age_ms: now.saturating_sub(newest),
        },
        started_at_ms: link.started_at_ms,
        ended_at_ms: link.ended_at_ms,
        tickets,
    })
}

/// The Session that wins the same spec; only called when `classify` said superseded.
fn superseder(linked: &[Linked], index: usize) -> Option<String> {
    let record = &linked[index];
    linked
        .iter()
        .filter(|other| {
            other.summary.project_id == record.summary.project_id
                && other.summary.spec == record.summary.spec
                && (other.started_at_ms, other.summary.session_id.as_str())
                    > (record.started_at_ms, record.summary.session_id.as_str())
        })
        .max_by_key(|other| (other.started_at_ms, other.summary.session_id.as_str()))
        .map(|other| other.summary.session_id.clone())
}

fn read_log_tail(root: &FsPath, spec: &str) -> String {
    let file = root.join(".scratch").join(spec).join("build-log.md");
    let Ok(text) = std::fs::read_to_string(file) else {
        return String::new();
    };
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(LOG_LINES);
    lines[start..].join("\n")
}

fn classify(linked: &[Linked], index: usize, working: bool) -> LinkState {
    let record = &linked[index];
    if record.ended_at_ms.is_some() {
        return LinkState::Ended;
    }
    let newer = linked.iter().any(|other| {
        other.summary.project_id == record.summary.project_id
            && other.summary.spec == record.summary.spec
            && (other.started_at_ms, other.summary.session_id.as_str())
                > (record.started_at_ms, record.summary.session_id.as_str())
    });
    if newer {
        return LinkState::Superseded;
    }
    if record.tickets.is_empty() {
        return LinkState::Unreadable;
    }
    if record.summary.done + record.summary.parked == record.summary.total {
        return LinkState::Complete;
    }
    let old = record.summary.age_ms > HARD_DROP_MS || (!working && record.summary.age_ms > DROP_MS);
    if old {
        return LinkState::Quiet;
    }
    LinkState::Live
}

/// The family rule of the sidebar: the build Session or one of its subagents is working.
async fn family_working(state: &AppState, metas: &[store::SessionMeta], id: &str) -> bool {
    for meta in metas {
        let family = meta.id == id
            || meta
                .reviewer
                .as_ref()
                .is_some_and(|reviewer| reviewer.parent_id == id);
        if family {
            if let Some(status) = crate::sse::latest_status(state, meta).await {
                if status["state"] == "working" {
                    return true;
                }
            }
        }
    }
    false
}

/// Tickets and the newest mtime among them, `build-log.md` and the link file.
fn spec_snapshot(root: &FsPath, spec: &str, link_file: &FsPath) -> (Vec<Ticket>, u64) {
    let base = root.join(".scratch").join(spec);
    let mut newest = mtime_ms(link_file).unwrap_or(0);
    if let Some(time) = mtime_ms(&base.join("build-log.md")) {
        newest = newest.max(time);
    }
    let mut tickets = Vec::new();
    if let Ok(files) = ticket_files(&base.join("issues")) {
        for file in files {
            if let Some(time) = mtime_ms(&file) {
                newest = newest.max(time);
            }
            if let Ok(ticket) = read_ticket(&file) {
                tickets.push(ticket);
            }
        }
    }
    (tickets, newest)
}

fn mtime_ms(path: &FsPath) -> Option<u64> {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|elapsed| elapsed.as_millis() as u64)
}

fn request(body: Value) -> Result<(String, bool), Error> {
    let object = body.as_object().ok_or((
        StatusCode::BAD_REQUEST,
        "build takes spec and end".to_string(),
    ))?;
    let spec = object
        .get("spec")
        .and_then(Value::as_str)
        .ok_or((
            StatusCode::BAD_REQUEST,
            "build takes spec and end".to_string(),
        ))?
        .to_string();
    let end = match object.get("end") {
        None => false,
        Some(Value::Bool(end)) => *end,
        Some(_) => {
            return Err((
                StatusCode::BAD_REQUEST,
                "end must be true or false".to_string(),
            ))
        }
    };
    if let Some(unknown) = object
        .keys()
        .find(|key| key.as_str() != "spec" && key.as_str() != "end")
    {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("build takes spec and end, not {unknown}"),
        ));
    }
    Ok((spec, end))
}

/// `^[a-z0-9]([a-z0-9-]{0,62}[a-z0-9])?$` without a regex crate.
fn valid_spec(spec: &str) -> bool {
    fn letter(byte: u8) -> bool {
        byte.is_ascii_lowercase() || byte.is_ascii_digit()
    }
    let bytes = spec.as_bytes();
    matches!(bytes.len(), 1..=64)
        && letter(bytes[0])
        && letter(bytes[bytes.len() - 1])
        && bytes.iter().all(|byte| letter(*byte) || *byte == b'-')
}

/// One Session's `build.json` read-modify-write. `end` carries no version, so the lock spans it.
fn lock_for(id: &str) -> Arc<tokio::sync::Mutex<()>> {
    static LOCKS: OnceLock<StdMutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> =
        OnceLock::new();
    let mut locks = LOCKS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    locks.entry(id.to_string()).or_default().clone()
}

async fn write_link(path: &FsPath, link: &Link) -> Result<(), Error> {
    let internal = |error: String| (StatusCode::INTERNAL_SERVER_ERROR, error);
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|error| internal(error.to_string()))?;
    }
    let bytes = serde_json::to_vec(link).map_err(|error| internal(error.to_string()))?;
    let temp = path.with_extension("json.tmp");
    tokio::fs::write(&temp, bytes)
        .await
        .map_err(|error| internal(error.to_string()))?;
    tokio::fs::rename(&temp, path)
        .await
        .map_err(|error| internal(error.to_string()))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

/// Parses every `NN-*.md` in `issues`; any parse failure fails the whole spec, naming the file.
fn read_spec(issues: &FsPath) -> Result<Vec<Ticket>, String> {
    let files = ticket_files(issues)?;
    let mut tickets = Vec::new();
    for file in files {
        tickets.push(read_ticket(&file)?);
    }
    if tickets.is_empty() {
        return Err(format!(
            "no ticket with frontmatter in {}",
            issues.display()
        ));
    }
    Ok(tickets)
}

fn ticket_files(issues: &FsPath) -> Result<Vec<PathBuf>, String> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(issues)
        .map_err(|_| format!("no ticket with frontmatter in {}", issues.display()))?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(is_ticket)
        })
        .collect();
    files.sort();
    Ok(files)
}

fn read_ticket(file: &FsPath) -> Result<Ticket, String> {
    let name = file
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let text = read_limited(file).map_err(|error| format!("{}: {error}", file.display()))?;
    parse_ticket(name, &text).map_err(|reason| format!("{}: {reason}", file.display()))
}

fn is_ticket(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() > 5
        && bytes[0].is_ascii_digit()
        && bytes[1].is_ascii_digit()
        && bytes[2] == b'-'
        && name.ends_with(".md")
}

/// Reads at most `MAX_FILE`; a frontmatter block that does not close inside it is a parse error.
fn read_limited(path: &FsPath) -> Result<String, String> {
    let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn parse_ticket(name: &str, text: &str) -> Result<Ticket, String> {
    let body = text.strip_prefix("---\n").ok_or("no frontmatter")?;
    let (front, rest) = match body.split_once("\n---\n") {
        Some((front, rest)) => (front, rest),
        None => (
            body.strip_suffix("\n---").ok_or("unclosed frontmatter")?,
            "",
        ),
    };
    let mut status = None;
    let mut blocked_by = Vec::new();
    for line in front.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        match key.trim() {
            "status" => status = Some(value.trim().to_string()),
            "blocked_by" => blocked_by = blockers(value),
            _ => {}
        }
    }
    let status = status.ok_or("missing status")?;
    if !STATUSES.contains(&status.as_str()) {
        return Err(format!("unknown status {status:?}"));
    }
    Ok(Ticket {
        number: name[..2].to_string(),
        status,
        blocked_by,
        title: title(rest),
        parked: parked(rest),
    })
}

fn blockers(value: &str) -> Vec<String> {
    value
        .trim()
        .strip_prefix('[')
        .and_then(|inner| inner.strip_suffix(']'))
        .unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .map(str::to_string)
        .collect()
}

/// First `# NN: title` heading, control characters removed, cut to `MAX_TITLE` characters.
fn title(rest: &str) -> String {
    let text = rest
        .lines()
        .find_map(|line| {
            let heading = line.trim().strip_prefix("# ")?;
            let (number, title) = heading.split_once(':')?;
            let number = number.trim();
            (number.len() == 2 && number.bytes().all(|byte| byte.is_ascii_digit()))
                .then_some(title.trim())
        })
        .unwrap_or("");
    text.chars()
        .filter(|character| !character.is_control())
        .take(MAX_TITLE)
        .collect()
}

/// From a `## Parked` heading to the next `## ` heading, trimmed and cut to `MAX_PARKED` bytes.
fn parked(rest: &str) -> String {
    let mut text = String::new();
    let mut inside = false;
    for line in rest.lines() {
        if inside {
            if line.trim_start().starts_with("## ") {
                break;
            }
            text.push_str(line);
            text.push('\n');
        } else if line.trim() == "## Parked" {
            inside = true;
        }
    }
    let text = text.trim();
    let mut end = text.len().min(MAX_PARKED);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].trim_end().to_string()
}

/// The reply the `ember-build` skill sees: the table `scripts/tickets` prints.
fn table(issues: &FsPath, tickets: &[Ticket]) -> String {
    let mut out = format!("{}\n", issues.display());
    for ticket in tickets {
        let blockers = if ticket.blocked_by.is_empty() {
            "-".to_string()
        } else {
            ticket.blocked_by.join(",")
        };
        out.push_str(&format!(
            "{} {:<11} {:<8} {}\n",
            ticket.number, ticket.status, blockers, ticket.title
        ));
    }
    let counts: Vec<String> = STATUSES
        .iter()
        .filter_map(|status| {
            let count = tickets.iter().filter(|t| t.status == *status).count();
            (count > 0).then(|| format!("{count} {status}"))
        })
        .collect();
    out.push_str(&format!(
        "{} tickets: {}\n",
        tickets.len(),
        counts.join(", ")
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> PathBuf {
        PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/build"))
    }

    #[test]
    fn spec_slugs_are_short_and_lowercase() {
        for spec in ["demo", "a", "0", "my-spec-2", &"a".repeat(64)] {
            assert!(valid_spec(spec), "{spec}");
        }
        for spec in [
            "",
            "Demo",
            "-demo",
            "demo-",
            "de mo",
            "de_mo",
            "de/mo",
            "../demo",
            &"a".repeat(65),
        ] {
            assert!(!valid_spec(spec), "{spec}");
        }
    }

    #[test]
    fn ticket_limits_cut_title_parked_and_file() {
        let long = "x".repeat(300);
        let parked = "y".repeat(3000);
        let text = format!("---\nstatus: todo\n---\n# 01: {long}\n## Parked\n{parked}\n");
        let ticket = parse_ticket("01-a.md", &text).unwrap();
        assert_eq!(ticket.title.chars().count(), MAX_TITLE);
        assert_eq!(ticket.parked.len(), MAX_PARKED);

        let dir = tempfile::tempdir().unwrap();
        let huge = dir.path().join("01-big.md");
        let mut body = String::from("---\nstatus: todo\n");
        body.push_str(&"x".repeat(MAX_FILE as usize));
        std::fs::write(&huge, body).unwrap();
        let error = read_spec(dir.path()).unwrap_err();
        assert!(error.ends_with(": unclosed frontmatter"), "{error}");
    }

    #[test]
    fn malformed_tickets_name_their_reason() {
        assert_eq!(
            parse_ticket("01-a.md", "# 01: Old\n").unwrap_err(),
            "no frontmatter"
        );
        assert_eq!(
            parse_ticket("01-a.md", "---\nstatus: todo\n").unwrap_err(),
            "unclosed frontmatter"
        );
        assert_eq!(
            parse_ticket("01-a.md", "---\nblocked_by: []\n---\n# 01: A\n").unwrap_err(),
            "missing status"
        );
        assert_eq!(
            parse_ticket("01-a.md", "---\nstatus: wip\n---\n# 01: A\n").unwrap_err(),
            "unknown status \"wip\""
        );
    }

    #[test]
    fn the_golden_spec_parses_and_tabulates_like_the_script() {
        let tickets = read_spec(&fixture()).unwrap();
        let statuses: Vec<&str> = tickets.iter().map(|t| t.status.as_str()).collect();
        assert_eq!(statuses, ["in-progress", "todo", "parked", "done"]);
        assert_eq!(tickets[1].blocked_by, ["01"]);
        assert_eq!(tickets[2].parked, "Which name does the third option take?");
        let expected = format!(
            "{}\n01 in-progress -        First ticket\n\
             02 todo        01       Second ticket\n\
             03 parked      -        Third ticket\n\
             04 done        -        Fourth ticket\n\
             4 tickets: 1 todo, 1 in-progress, 1 done, 1 parked\n",
            fixture().display()
        );
        assert_eq!(table(&fixture(), &tickets), expected);
    }

    #[test]
    fn the_script_accepts_the_golden_spec() {
        let script = PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../vendor/ember/ember-build/scripts/tickets"
        ));
        let running = std::process::Command::new("python3")
            .arg("--version")
            .output();
        if running.is_err() {
            eprintln!("python3 missing: skipped");
            return;
        }
        let output = std::process::Command::new("python3")
            .arg("-I")
            .arg(script)
            .arg("--check")
            .arg(fixture())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
