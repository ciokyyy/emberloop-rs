//! Subagent supervision: spawn, steer, stop and submit for every subagent Session, the Fallback
//! Ladder that recovers it, and the one event watcher both halves share.
mod recovery;
mod submit;

use crate::state::AppState;
use axum::{
    extract::{Path, State as HttpState},
    http::StatusCode,
    Json,
};
use emberloop_core::{
    events::{EventKind, SessionEvent},
    id::generate_id,
    steer::{SteerEntry, SteerState, SubagentReport, DEFAULT_BATCH_DEADLINE_MS},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use store::{sessions::ReviewerAssignment, SessionMeta};
use tokio::sync::Mutex;
use utoipa::ToSchema;

pub type Error = (StatusCode, String);

/// The production transient retry backoffs: one retry after 2 s and a second after 5 s.
pub const DEFAULT_RETRY_BACKOFFS: [Duration; 2] = [Duration::from_secs(2), Duration::from_secs(5)];

/// Role of the stateless one-shot persona reviewer.
pub(crate) const GOLDFISH: &str = "goldfish";
const ONE_SHOT_ERROR: &str = "A goldfish is one-shot: spawn a new goldfish for follow-up work.";

/// `400` when `meta` is a goldfish. The one place that guards every HTTP and subagent entry point.
pub(crate) fn ensure_not_one_shot(meta: &SessionMeta) -> Result<(), Error> {
    if meta.reviewer.as_ref().is_some_and(|r| r.role == GOLDFISH) {
        return Err((StatusCode::BAD_REQUEST, ONE_SHOT_ERROR.into()));
    }
    Ok(())
}

/// Subagent supervision. Cloneable because the watcher owns one; it never holds `AppState`
/// (that would be an `Arc` cycle), so every method takes it as a parameter.
#[derive(Clone)]
pub struct Supervisor {
    gate: Arc<Mutex<()>>,
    state: Arc<Mutex<State>>,
    retry_backoffs: [Duration; 2],
    started: Arc<AtomicBool>,
}

/// The in-process supervision state: one run and one submit obligation per child Session.
struct State {
    runs: HashMap<String, recovery::SubagentRun>,
    submits: HashMap<String, submit::SubmitGuard>,
}

impl Default for Supervisor {
    fn default() -> Self {
        Self::new()
    }
}

impl Supervisor {
    pub fn new() -> Self {
        Self::with_retry_backoffs(DEFAULT_RETRY_BACKOFFS)
    }

    pub fn with_retry_backoffs(retry_backoffs: [Duration; 2]) -> Self {
        Self {
            gate: Arc::new(Mutex::new(())),
            state: Arc::new(Mutex::new(State {
                runs: HashMap::new(),
                submits: HashMap::new(),
            })),
            retry_backoffs,
            started: Arc::new(AtomicBool::new(false)),
        }
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum SubagentRequest {
    Spawn {
        role: String,
        #[serde(default)]
        tier: Option<String>,
        #[serde(default)]
        ticket_path: String,
        #[serde(default)]
        starting_point: String,
        #[serde(default)]
        text: String,
        #[serde(default)]
        title: Option<String>,
        /// Persona id, required for the `goldfish` role.
        #[serde(default)]
        persona: Option<String>,
        /// Groups sibling spawns behind one barrier.
        #[serde(default)]
        batch: Option<String>,
    },
    Steer {
        id: String,
        #[serde(default)]
        tier: Option<String>,
        #[serde(default)]
        ticket_path: String,
        #[serde(default)]
        starting_point: String,
        text: String,
    },
    Stop {
        id: String,
    },
    Result {
        id: String,
    },
    Submit {
        status: String,
        #[serde(default)]
        report: String,
        #[serde(default)]
        summary: String,
    },
}

#[utoipa::path(post, path = "/api/sessions/{id}/subagents", request_body = SubagentRequest,
    responses((status = 200, description = "Reviewer action accepted", body = Object),
    (status = 400, description = "Invalid request"), (status = 404, description = "Session not found")))]
pub async fn action(
    HttpState(state): HttpState<AppState>,
    Path(id): Path<String>,
    Json(request): Json<SubagentRequest>,
) -> Result<Json<Value>, Error> {
    state
        .supervisor
        .request(&state, &id, request)
        .await
        .map(Json)
}

impl Supervisor {
    /// The single funnel: the HTTP route, `Result`, and every direct test cross here.
    pub async fn request(
        &self,
        state: &AppState,
        id: &str,
        request: SubagentRequest,
    ) -> Result<Value, Error> {
        let caller = state
            .sessions
            .get(id)
            .await
            .ok_or((StatusCode::NOT_FOUND, "Session not found".into()))?;
        match request {
            SubagentRequest::Submit {
                status,
                report,
                summary,
            } => self.submit(state, &caller, status, report, summary).await,
            SubagentRequest::Spawn {
                role,
                tier,
                ticket_path,
                starting_point,
                text,
                title,
                persona,
                batch,
            } => {
                ensure_not_subagent(&caller)?;
                let _guard = self.gate.lock().await;
                self.spawn(
                    state,
                    &caller,
                    SpawnInput {
                        role,
                        tier,
                        ticket_path,
                        starting_point,
                        text,
                        title,
                        persona,
                        batch,
                    },
                )
                .await
            }
            SubagentRequest::Steer {
                id,
                tier,
                ticket_path,
                starting_point,
                text,
            } => {
                ensure_not_subagent(&caller)?;
                let _guard = self.gate.lock().await;
                self.steer(
                    state,
                    &caller,
                    SteerInput {
                        id,
                        tier,
                        ticket_path,
                        starting_point,
                        text,
                    },
                )
                .await
            }
            SubagentRequest::Stop { id } => {
                ensure_not_subagent(&caller)?;
                child_of(state, &caller.id, &id).await?;
                self.cancel(state, &id, true).await?;
                Ok(json!({ "id": id, "status": "stopped" }))
            }
            SubagentRequest::Result { id } => {
                ensure_not_subagent(&caller)?;
                handle_result(state, &caller, id).await
            }
        }
    }

    /// Starts the one event watcher; `None` when it is already running, so a second call
    /// subscribes nothing and one published event is handled once.
    pub fn start(&self, state: AppState) -> Option<tokio::task::JoinHandle<()>> {
        if self.started.swap(true, Ordering::SeqCst) {
            return None;
        }
        let mut events = state.event_bus.subscribe();
        let supervisor = self.clone();
        Some(tokio::spawn(async move {
            loop {
                let event = match events.recv().await {
                    Ok(event) => event,
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(count)) => {
                        tracing::error!(count, "subagent watcher lagged");
                        continue;
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                };
                recovery::handle(&supervisor, &state, &event).await;
                submit::handle(&supervisor, &state, &event).await;
            }
        }))
    }

    /// Prunes one Session's run and submit obligation; wakes a backoff wait that is still parked.
    pub async fn forget(&self, id: &str) {
        let mut state = self.state.lock().await;
        if let Some(run) = state.runs.remove(id) {
            run.stop_waiting();
        }
        state.submits.remove(id);
    }

    /// Cancels a Session: the cancelled event and `driver.cancel` run first, and only once they
    /// succeed does the run go terminal and the parent hear about it, so a failed cancel stays
    /// recoverable.
    pub async fn cancel(&self, state: &AppState, id: &str, by_user: bool) -> Result<(), Error> {
        crate::turn::cancel(state, id).await?;
        self.mark_cancelled(id).await;
        if !by_user {
            return Ok(());
        }
        if let Some(child) = state.sessions.get(id).await {
            let message = if child.reviewer.as_ref().is_some_and(|r| r.is_reviewer()) {
                "Review stopped. Continue this reviewer explicitly when ready."
            } else {
                "Subagent stopped. Continue this subagent explicitly when ready."
            };
            notify_failure(state, &child, "stopped", message).await?;
        }
        Ok(())
    }

    async fn mark_cancelled(&self, id: &str) {
        let mut state = self.state.lock().await;
        if let Some(run) = state.runs.get_mut(id) {
            run.mark_terminal();
        }
    }
}

fn ensure_not_subagent(caller: &SessionMeta) -> Result<(), Error> {
    if caller.reviewer.is_some() {
        return Err(bad("Subagents cannot manage other subagents"));
    }
    Ok(())
}

fn reject_reviewer_fields(ticket: &str, starting_point: &str) -> Result<(), Error> {
    if !ticket.trim().is_empty() || !starting_point.trim().is_empty() {
        return Err(bad(
            "ticketPath and startingPoint are only valid for spec and standards reviewers",
        ));
    }
    Ok(())
}

async fn prompt_child_raw(state: &AppState, child_id: &str, text: String) -> Result<(), Error> {
    crate::turn::prompt(
        state,
        child_id,
        crate::turn::PromptRequest {
            text,
            images: Vec::new(),
            files: Vec::new(),
        },
    )
    .await?;
    Ok(())
}

impl Supervisor {
    /// Every subagent turn starts a fresh submit obligation, whether it came from spawn, steer or review.
    async fn execute_subagent_prompt(
        &self,
        state: &AppState,
        child_id: &str,
        ladder: Vec<crate::state::ModelRung>,
        rung_index: usize,
        prompt: String,
    ) -> Result<(), Error> {
        submit::begin_turn(self, child_id).await;
        recovery::execute_subagent_prompt(self, state, child_id, ladder, rung_index, prompt).await
    }
}

fn ladder_or_default(
    ladder: &crate::state::FallbackLadder,
    fallback_model: &str,
) -> Vec<crate::state::ModelRung> {
    if ladder.is_empty() {
        vec![crate::state::ModelRung {
            model: fallback_model.to_string(),
            reasoning_effort: None,
        }]
    } else {
        ladder.rungs().to_vec()
    }
}

fn primary_rung(
    ladder: &crate::state::FallbackLadder,
    fallback_model: &str,
) -> crate::state::ModelRung {
    ladder_or_default(ladder, fallback_model)
        .into_iter()
        .next()
        .unwrap_or_else(|| crate::state::ModelRung {
            model: fallback_model.to_string(),
            reasoning_effort: None,
        })
}

fn rung_index_for_meta(ladder: &[crate::state::ModelRung], meta: &SessionMeta) -> usize {
    let effort = meta.thought_level.as_deref().filter(|s| !s.is_empty());
    ladder
        .iter()
        .position(|r| r.model == meta.model && r.reasoning_effort.as_deref() == effort)
        .or_else(|| ladder.iter().position(|r| r.model == meta.model))
        .unwrap_or(0)
}

fn ladder_for_assignment(
    settings: &crate::state::Settings,
    assignment: &ReviewerAssignment,
) -> Vec<crate::state::ModelRung> {
    let tier = SubagentTier::from_stored(assignment.tier.as_deref());
    let ladder = match assignment.role.as_str() {
        "spec" => &settings.spec_reviewer,
        "standards" => &settings.standards_reviewer,
        _ if assignment.role == GOLDFISH => tier_ladder(tier, true, settings),
        _ => tier_ladder(tier, false, settings),
    };
    ladder_or_default(ladder, &settings.default_model)
}

async fn create_subagent_session(
    state: &AppState,
    parent: &SessionMeta,
    title: String,
    assignment: ReviewerAssignment,
    model: String,
    reasoning_effort: Option<String>,
) -> Result<SessionMeta, Error> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let mut meta = SessionMeta {
        id: generate_id("ses"),
        project_id: parent.project_id.clone(),
        created_at: now,
        updated_at: now,
        last_used_at: Some(now),
        title,
        reviewer: Some(assignment),
        ..SessionMeta::default()
    };
    crate::session_setup::configure(state, &mut meta, Some(model), reasoning_effort).await?;
    let child = state.sessions.insert(meta).await.map_err(internal)?;
    let event = SessionEvent::new(
        &parent.id,
        0,
        EventKind::Notice,
        json!({
            "action": "subagent_created", "text": format!("{} Session opened.", child.title)
        }),
    );
    let stored = state
        .get_event_log(&parent.id)
        .await
        .map_err(internal)?
        .append(event)
        .await
        .map_err(internal)?;
    state.event_bus.publish(stored);
    Ok(child)
}

struct SpawnInput {
    role: String,
    tier: Option<String>,
    ticket_path: String,
    starting_point: String,
    text: String,
    title: Option<String>,
    persona: Option<String>,
    batch: Option<String>,
}

struct SteerInput {
    id: String,
    tier: Option<String>,
    ticket_path: String,
    starting_point: String,
    text: String,
}

const REVIEWER_TIER_ERROR: &str = "tier is not supported for spec or standards reviewers";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SubagentTier {
    Smol,
    Mid,
    Top,
}

impl SubagentTier {
    fn parse(raw: &str) -> Result<Self, Error> {
        match raw.trim() {
            "smol" => Ok(Self::Smol),
            "mid" => Ok(Self::Mid),
            "top" => Ok(Self::Top),
            other => Err(bad(format!(
                "tier must be smol, mid, or top (got `{other}`)"
            ))),
        }
    }

    fn from_stored(raw: Option<&str>) -> Self {
        raw.and_then(|value| Self::parse(value).ok())
            .unwrap_or(Self::Mid)
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Smol => "smol",
            Self::Mid => "mid",
            Self::Top => "top",
        }
    }

    fn ladder(self, tiers: &crate::state::SubagentTiers) -> &crate::state::FallbackLadder {
        match self {
            Self::Smol => &tiers.smol,
            Self::Mid => &tiers.mid,
            Self::Top => &tiers.top,
        }
    }
}

/// A goldfish walks its own tier ladder when it is set; every other spawn, and an empty goldfish
/// ladder, walks the matching worker/scout tier ladder.
fn tier_ladder(
    tier: SubagentTier,
    goldfish: bool,
    settings: &crate::state::Settings,
) -> &crate::state::FallbackLadder {
    let own = tier.ladder(&settings.goldfish_tiers);
    if goldfish && !own.is_empty() {
        own
    } else {
        tier.ladder(&settings.subagent_tiers)
    }
}

fn delegate_label(role: &str) -> &'static str {
    if role == "scout" {
        "Scout"
    } else {
        "Worker"
    }
}

impl Supervisor {
    async fn spawn(
        &self,
        state: &AppState,
        caller: &SessionMeta,
        input: SpawnInput,
    ) -> Result<Value, Error> {
        let batch = input
            .batch
            .as_deref()
            .map(validate_batch_name)
            .transpose()?;
        if emberloop_core::steer::is_reviewer_role(&input.role) {
            if input.tier.is_some() {
                return Err(bad(REVIEWER_TIER_ERROR));
            }
            let child = spawn_reviewer(
                state,
                caller,
                &input.role,
                &input.ticket_path,
                &input.starting_point,
            )
            .await?;
            if let Some(batch) = &batch {
                register_batch_member(state, caller, &child.id, batch).await?;
            }
            if let Err(error) = self
                .review(
                    state,
                    &child,
                    &input.ticket_path,
                    &input.starting_point,
                    &input.text,
                )
                .await
            {
                if batch.is_some() {
                    abandon_batch_member(state, caller, &child.id).await;
                }
                return Err(error);
            }
            return Ok(json!({ "id": child.id, "role": input.role }));
        }
        if matches!(input.role.as_str(), "worker" | "scout" | GOLDFISH) {
            let role = input.role.clone();
            let (child, tier) =
                spawn_delegate(self, state, caller, input, batch.as_deref()).await?;
            return Ok(json!({ "id": child.id, "role": role, "tier": tier }));
        }
        Err(bad(
            "role must be spec, standards, worker, scout, or goldfish",
        ))
    }
}

fn validate_batch_name(raw: &str) -> Result<String, Error> {
    let name = raw.trim();
    if name.is_empty() || name.chars().count() > 64 || name.chars().any(|c| c.is_ascii_control()) {
        return Err(bad(
            "batch must be 1 to 64 characters with no control characters",
        ));
    }
    Ok(name.to_string())
}

async fn register_batch_member(
    state: &AppState,
    parent: &SessionMeta,
    child_id: &str,
    batch: &str,
) -> Result<(), Error> {
    let queue = state.steers.queue(&parent.id);
    queue
        .register_batch_member(batch, child_id, DEFAULT_BATCH_DEADLINE_MS)
        .await
        .map_err(|error| (StatusCode::CONFLICT, error))
}

/// A prompt that never reached its child leaves the barrier; releasing a sealed
/// batch here still publishes and wakes exactly once.
async fn abandon_batch_member(state: &AppState, parent: &SessionMeta, child_id: &str) {
    let released = state
        .steers
        .queue(&parent.id)
        .unregister_batch_member(child_id)
        .await;
    release_batch_entries(state, &parent.id, &released).await;
    if !released.is_empty() {
        wake_parent(state, &parent.id)
            .await
            .unwrap_or_else(|error| tracing::warn!(%error, "released batch entries remain queued"));
    }
}

impl Supervisor {
    async fn steer(
        &self,
        state: &AppState,
        caller: &SessionMeta,
        input: SteerInput,
    ) -> Result<Value, Error> {
        let child = child_of(state, &caller.id, &input.id).await?;
        ensure_not_one_shot(&child)?;
        let is_reviewer = child.reviewer.as_ref().is_some_and(|a| a.is_reviewer());
        if is_reviewer {
            if input.tier.is_some() {
                return Err(bad(REVIEWER_TIER_ERROR));
            }
            self.review(
                state,
                &child,
                &input.ticket_path,
                &input.starting_point,
                &input.text,
            )
            .await?;
            return Ok(json!({ "id": input.id }));
        }
        steer_delegate(self, state, &child, input).await
    }
}

async fn handle_result(state: &AppState, caller: &SessionMeta, id: String) -> Result<Value, Error> {
    child_of(state, &caller.id, &id).await?;
    let reports: Vec<_> = state
        .steers
        .queue(&caller.id)
        .entries()
        .await
        .into_iter()
        .filter(|entry| {
            entry
                .report
                .as_ref()
                .is_some_and(|report| report.session_id == id)
        })
        .collect();
    Ok(json!({
        "id": id,
        "active": state.steers.queue(&id).is_turn_active(),
        "reports": reports
    }))
}

fn bad(text: impl Into<String>) -> Error {
    (StatusCode::BAD_REQUEST, text.into())
}
fn internal(error: impl std::fmt::Display) -> Error {
    (StatusCode::INTERNAL_SERVER_ERROR, error.to_string())
}

async fn child_of(state: &AppState, parent: &str, id: &str) -> Result<SessionMeta, Error> {
    state
        .sessions
        .get(id)
        .await
        .filter(|child| {
            child
                .reviewer
                .as_ref()
                .is_some_and(|reviewer| reviewer.parent_id == parent)
        })
        .ok_or((
            StatusCode::NOT_FOUND,
            "Subagent not found under this parent".into(),
        ))
}

async fn spawn_reviewer(
    state: &AppState,
    parent: &SessionMeta,
    role: &str,
    ticket: &str,
    starting_point: &str,
) -> Result<SessionMeta, Error> {
    validate_assignment(state, parent, ticket, starting_point).await?;
    if let Some(child) = state
        .sessions
        .list(Some(&parent.project_id))
        .await
        .into_iter()
        .find(|child| {
            child
                .reviewer
                .as_ref()
                .is_some_and(|reviewer| reviewer.parent_id == parent.id && reviewer.role == role)
        })
    {
        return Ok(child);
    }
    let defaults = {
        let settings = state.settings.read().await;
        let ladder = if role == "spec" {
            &settings.spec_reviewer
        } else {
            &settings.standards_reviewer
        };
        primary_rung(ladder, &settings.default_model)
    };
    let title = if role == "spec" {
        "Spec reviewer"
    } else {
        "Standards reviewer"
    }
    .into();
    create_subagent_session(
        state,
        parent,
        title,
        ReviewerAssignment {
            parent_id: parent.id.clone(),
            role: role.into(),
            ticket_path: ticket.into(),
            starting_point: starting_point.into(),
            tier: None,
            persona: None,
        },
        defaults.model,
        Some(defaults.reasoning_effort.unwrap_or_default()),
    )
    .await
}

async fn spawn_delegate(
    supervisor: &Supervisor,
    state: &AppState,
    parent: &SessionMeta,
    input: SpawnInput,
    batch: Option<&str>,
) -> Result<(SessionMeta, &'static str), Error> {
    reject_reviewer_fields(&input.ticket_path, &input.starting_point)?;
    if input.text.trim().is_empty() {
        return Err(bad(format!(
            "text is required for {} subagents",
            input.role
        )));
    }
    let persona = checked_persona(state, parent, &input).await?;
    let tier = input
        .tier
        .as_deref()
        .map(SubagentTier::parse)
        .transpose()?
        .unwrap_or(SubagentTier::Mid);
    let (ladder, preset) = {
        let settings = state.settings.read().await;
        let raw = tier_ladder(tier, persona.is_some(), &settings);
        let ladder = ladder_or_default(raw, &settings.default_model);
        let preset = primary_rung(raw, &settings.default_model);
        (ladder, preset)
    };
    let default_title = match &persona {
        Some(persona) => format!("Goldfish ({persona})"),
        None => format!("{} ({})", delegate_label(&input.role), tier.as_str()),
    };
    let title = input
        .title
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .unwrap_or(&default_title)
        .to_string();
    let child = create_subagent_session(
        state,
        parent,
        title,
        ReviewerAssignment {
            parent_id: parent.id.clone(),
            role: input.role,
            ticket_path: String::new(),
            starting_point: String::new(),
            tier: Some(tier.as_str().into()),
            persona,
        },
        preset.model,
        Some(preset.reasoning_effort.unwrap_or_default()),
    )
    .await?;
    if let Some(batch) = batch {
        if let Err(error) = register_batch_member(state, parent, &child.id, batch).await {
            let _ = state.sessions.delete(&child.id).await;
            supervisor.forget(&child.id).await;
            return Err(error);
        }
    }
    if let Err(error) = supervisor
        .execute_subagent_prompt(state, &child.id, ladder, 0, input.text)
        .await
    {
        if batch.is_some() {
            abandon_batch_member(state, parent, &child.id).await;
        }
        return Err(error);
    }
    Ok((child, tier.as_str()))
}

/// The persona id of a goldfish spawn after proving it resolves now; `None` for other roles,
/// which take no persona.
async fn checked_persona(
    state: &AppState,
    parent: &SessionMeta,
    input: &SpawnInput,
) -> Result<Option<String>, Error> {
    let named = input
        .persona
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty());
    if input.role != GOLDFISH {
        return match named {
            Some(_) => Err(bad("persona is only valid for the goldfish role")),
            None => Ok(None),
        };
    }
    let Some(name) = named else {
        return Err(bad("persona is required for the goldfish role"));
    };
    let Some(project) = state.projects.get(&parent.project_id).await else {
        return Err(bad("the parent Session's project was not found"));
    };
    let found = crate::personas::available(state.global_skills.as_deref(), &project.root);
    if found.iter().any(|persona| persona.name == name) {
        return Ok(Some(name.to_string()));
    }
    let ids: Vec<&str> = found.iter().map(|persona| persona.name.as_str()).collect();
    Err(bad(format!(
        "unknown persona {name}; available personas: {}",
        if ids.is_empty() {
            "none".into()
        } else {
            ids.join(", ")
        }
    )))
}

async fn steer_delegate(
    supervisor: &Supervisor,
    state: &AppState,
    child: &SessionMeta,
    input: SteerInput,
) -> Result<Value, Error> {
    reject_reviewer_fields(&input.ticket_path, &input.starting_point)?;
    if input.text.trim().is_empty() {
        return Err(bad("text is required"));
    }
    let (switched_tier, active_meta, ladder, rung_index) =
        if let Some(raw_tier) = input.tier.as_deref() {
            let next_tier = SubagentTier::parse(raw_tier)?;
            let (ladder, preset) = {
                let settings = state.settings.read().await;
                let raw = tier_ladder(
                    next_tier,
                    child.reviewer.as_ref().is_some_and(|a| a.role == GOLDFISH),
                    &settings,
                );
                let ladder = ladder_or_default(raw, &settings.default_model);
                let preset = primary_rung(raw, &settings.default_model);
                (ladder, preset)
            };
            let mut meta = child.clone();
            let effort = Some(preset.reasoning_effort.unwrap_or_default());
            crate::session_setup::configure(state, &mut meta, Some(preset.model), effort).await?;
            if let Some(assignment) = meta.reviewer.as_mut() {
                let label = delegate_label(&assignment.role);
                if assignment
                    .tier
                    .as_deref()
                    .is_some_and(|old| meta.title == format!("{label} ({old})"))
                    || meta.title == label
                {
                    meta.title = format!("{label} ({})", next_tier.as_str());
                }
                assignment.tier = Some(next_tier.as_str().into());
            }
            state.sessions.save(&meta).await.map_err(internal)?;
            (Some(next_tier.as_str()), meta, ladder, 0)
        } else {
            let ladder = {
                let settings = state.settings.read().await;
                child
                    .reviewer
                    .as_ref()
                    .map(|a| ladder_for_assignment(&settings, a))
                    .unwrap_or_else(|| {
                        ladder_or_default(&settings.subagent_tiers.mid, &settings.default_model)
                    })
            };
            let idx = rung_index_for_meta(&ladder, child);
            (None, child.clone(), ladder, idx)
        };
    supervisor
        .execute_subagent_prompt(state, &active_meta.id, ladder, rung_index, input.text)
        .await?;
    Ok(match switched_tier {
        Some(tier) => json!({ "id": child.id, "tier": tier }),
        None => json!({ "id": child.id }),
    })
}

async fn validate_assignment(
    state: &AppState,
    session: &SessionMeta,
    ticket: &str,
    starting_point: &str,
) -> Result<(), Error> {
    if ticket.trim().is_empty()
        || starting_point.trim().is_empty()
        || starting_point.len() > 256
        || starting_point.contains(['\n', '\r'])
    {
        return Err(bad(
            "A ticket path and captured implementation starting point are required",
        ));
    }
    let project = state
        .projects
        .get(&session.project_id)
        .await
        .ok_or(bad("Project not found"))?;
    let root = tokio::fs::canonicalize(&project.root)
        .await
        .map_err(internal)?;
    let path = tokio::fs::canonicalize(root.join(ticket))
        .await
        .map_err(|_| bad("Ticket must be an existing file in the Project"))?;
    if !path.starts_with(&root) || !path.is_file() {
        return Err(bad("Ticket must be an existing file in the Project"));
    }
    Ok(())
}

impl Supervisor {
    async fn review(
        &self,
        state: &AppState,
        child: &SessionMeta,
        ticket: &str,
        starting_point: &str,
        text: &str,
    ) -> Result<(), Error> {
        validate_assignment(state, child, ticket, starting_point).await?;
        let mut meta = state
            .sessions
            .get(&child.id)
            .await
            .ok_or(bad("Reviewer disappeared"))?;
        let assignment = meta.reviewer.as_mut().ok_or(bad("Not a reviewer"))?;
        if state.steers.queue(&child.id).is_turn_active()
            && (assignment.ticket_path != ticket || assignment.starting_point != starting_point)
        {
            return Err((
                StatusCode::CONFLICT,
                "Wait for this review before changing its ticket or starting point".into(),
            ));
        }
        assignment.ticket_path = ticket.into();
        assignment.starting_point = starting_point.into();
        state.sessions.save(&meta).await.map_err(internal)?;
        let prompt = format!(
        "Review ticket: {ticket}\nImplementation starting point: {starting_point}\nInclude committed and uncommitted changes, including untracked files. The parent pauses edits during review.\n{text}\nSubmit your separate report with submit when finished. Keep this Session for follow-up reviews."
    );
        let ladder = {
            let settings = state.settings.read().await;
            let assignment = meta.reviewer.as_ref().ok_or(bad("Not a reviewer"))?;
            ladder_for_assignment(&settings, assignment)
        };
        let rung_index = rung_index_for_meta(&ladder, &meta);
        self.execute_subagent_prompt(state, &meta.id, ladder, rung_index, prompt)
            .await
    }
}

impl Supervisor {
    async fn submit(
        &self,
        state: &AppState,
        child: &SessionMeta,
        status: String,
        report: String,
        summary: String,
    ) -> Result<Value, Error> {
        let assignment = child
            .reviewer
            .as_ref()
            .ok_or(bad("Only subagent Sessions can submit"))?;
        let status = status.trim();
        if !matches!(status, "done" | "blocked") {
            return Err(bad("status must be done or blocked"));
        }
        for (name, text, limit) in [("report", &report, 12000), ("summary", &summary, 1000)] {
            let count = text.chars().count();
            if count > limit {
                return Err(bad(format!(
                    "{name} is {count} characters; shorten it to {limit} characters or less"
                )));
            }
        }
        let entry = deliver(
            state,
            &assignment.parent_id,
            SubagentReport {
                session_id: child.id.clone(),
                role: assignment.role.clone(),
                ticket_path: assignment.ticket_path.clone(),
                status: status.into(),
                report,
                summary: summary.split_whitespace().collect::<Vec<_>>().join(" "),
            },
        )
        .await?;
        submit::record_submit(self, &child.id).await;
        if entry.state == SteerState::Held {
            return Ok(json!({ "id": entry.id, "status": status, "heldInBatch": entry.batch }));
        }
        Ok(json!({ "id": entry.id, "status": status }))
    }
}

async fn notify_failure(
    state: &AppState,
    child: &SessionMeta,
    status: &str,
    message: &str,
) -> Result<(), Error> {
    let Some(assignment) = &child.reviewer else {
        return Ok(());
    };
    let (summary, report) = if assignment.is_reviewer() {
        (
            format!("{} reviewer {status}", assignment.role),
            format!(
                "Tell the user: {message}\nOpen reviewer Session {} to change its model or prompt it to continue. No automatic retry.",
                child.id
            ),
        )
    } else {
        (
            format!("{} {status}", assignment.role),
            format!(
                "Tell the user: {message}\nOpen subagent Session {} to change its model or prompt it to continue. No automatic retry.",
                child.id
            ),
        )
    };
    deliver(
        state,
        &assignment.parent_id,
        SubagentReport {
            session_id: child.id.clone(),
            role: assignment.role.clone(),
            ticket_path: assignment.ticket_path.clone(),
            status: status.into(),
            summary,
            report,
        },
    )
    .await?;
    Ok(())
}

async fn deliver(
    state: &AppState,
    parent: &str,
    report: SubagentReport,
) -> Result<SteerEntry, Error> {
    if state.sessions.get(parent).await.is_none() {
        return Err((StatusCode::NOT_FOUND, "Parent Session not found".into()));
    }
    let queue = state.steers.queue(parent);
    let mut entry = queue.enqueue_report(report).await.map_err(internal)?;
    let child = entry
        .report
        .as_ref()
        .map(|report| report.session_id.clone())
        .unwrap_or_default();
    let released = queue.complete_batch_member(&child).await;
    if !released.is_empty() {
        if let Some(current) = released.iter().find(|current| current.id == entry.id) {
            entry = current.clone();
        }
        release_batch_entries(state, parent, &released).await;
        wake_parent(state, parent)
            .await
            .unwrap_or_else(|error| tracing::warn!(%error, "released report remains queued"));
        return Ok(entry);
    }
    if entry.state == SteerState::Held {
        return Ok(entry);
    }
    publish_report(state, parent, &entry).await?;
    wake_parent(state, parent)
        .await
        .unwrap_or_else(|error| tracing::warn!(%error, "report remains queued"));
    Ok(entry)
}

async fn release_batch_entries(state: &AppState, parent: &str, released: &[SteerEntry]) {
    for entry in released.iter().filter(|entry| entry.report.is_some()) {
        if let Err(error) = publish_report(state, parent, entry).await {
            tracing::warn!(error = %error.1, "released batch report not published");
        }
    }
}

async fn publish_report(state: &AppState, parent: &str, entry: &SteerEntry) -> Result<(), Error> {
    let event = SessionEvent::steer_queued(parent, entry);
    let stored = state
        .get_event_log(parent)
        .await
        .map_err(internal)?
        .append(event)
        .await
        .map_err(internal)?;
    state.event_bus.publish(stored);
    Ok(())
}

async fn wake_parent(state: &AppState, id: &str) -> Result<(), String> {
    let queue = state.steers.queue(id);
    if queue.is_turn_active() {
        return Ok(());
    }
    state.driver.connect(id).await?;
    let waker = crate::driver::DriverWaker {
        driver: state.driver.as_ref(),
        session_id: id,
    };
    emberloop_core::steer::deliver_idle(&queue, &waker, &state.event_bus, id)
        .await
        .map(|_| ())
}

impl Supervisor {
    /// Restore queued report delivery and rebuild missing feed events after a crash,
    /// without automatically retrying interrupted reviewer work.
    pub async fn recover(&self, state: &AppState) -> Result<(), Error> {
        let sessions = state.sessions.list(None).await;
        let mut parents: std::collections::HashSet<String> =
            sessions.iter().map(|meta| meta.id.clone()).collect();
        parents.extend(
            sessions
                .into_iter()
                .filter_map(|meta| meta.reviewer.map(|assignment| assignment.parent_id)),
        );
        for parent in parents {
            if let Some(meta) = state.sessions.get(&parent).await {
                if meta.state == store::SessionState::Archived {
                    continue;
                }
                if let Err(error) = recover_parent(state, &parent).await {
                    tracing::warn!(parent = %parent, error = ?error, "startup reconciliation failed for a Session");
                }
            }
        }
        Ok(())
    }
}

async fn recover_parent(state: &AppState, parent: &str) -> Result<(), Error> {
    let queue = state.steers.queue(parent);
    let released = queue.reconcile_on_startup().await;
    let entries = queue.entries().await;
    if released.is_empty()
        && !entries
            .iter()
            .any(|entry| entry.report.is_some() && entry.state == SteerState::Pending)
    {
        return Ok(());
    }
    let log = state.get_event_log(parent).await.map_err(internal)?;
    let events = log
        .kind_tail(&EventKind::SteerQueued, usize::MAX)
        .await
        .map_err(internal)?;
    for entry in entries {
        if entry.report.is_some()
            && entry.state == SteerState::Pending
            && !events.iter().any(|event| event.data["id"] == entry.id)
        {
            publish_report(state, parent, &entry).await?;
        }
    }
    if queue.pending_len().await > 0 {
        wake_parent(state, parent)
            .await
            .unwrap_or_else(|error| tracing::warn!(%error, "report remains queued"));
    }
    Ok(())
}

impl Supervisor {
    pub async fn validate_defaults(
        &self,
        state: &AppState,
        settings: &crate::state::Settings,
    ) -> Result<(), Error> {
        let entries = state.models.entries().await;
        let current = state.settings.read().await.clone();
        for (ladder, previous, optional) in [
            (&settings.spec_reviewer, &current.spec_reviewer, false),
            (
                &settings.standards_reviewer,
                &current.standards_reviewer,
                false,
            ),
            (
                &settings.subagent_tiers.smol,
                &current.subagent_tiers.smol,
                false,
            ),
            (
                &settings.subagent_tiers.mid,
                &current.subagent_tiers.mid,
                false,
            ),
            (
                &settings.subagent_tiers.top,
                &current.subagent_tiers.top,
                false,
            ),
            (
                &settings.goldfish_tiers.smol,
                &current.goldfish_tiers.smol,
                true,
            ),
            (
                &settings.goldfish_tiers.mid,
                &current.goldfish_tiers.mid,
                true,
            ),
            (
                &settings.goldfish_tiers.top,
                &current.goldfish_tiers.top,
                true,
            ),
        ] {
            if ladder.is_empty() {
                if optional {
                    continue;
                }
                return Err(bad("Fallback ladder must include at least one model"));
            }
            if ladder == previous {
                continue;
            }
            for rung in ladder.rungs() {
                if previous.rungs().contains(rung) {
                    continue;
                }
                let entry = entries
                    .iter()
                    .find(|entry| entry.id == rung.model)
                    .ok_or_else(|| bad(format!("Unknown subagent model: {}", rung.model)))?;
                if let Some(effort) = &rung.reasoning_effort {
                    if !entry.efforts.contains(effort) {
                        return Err(bad(format!(
                            "{} does not support reasoning effort {effort}",
                            rung.model
                        )));
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Supervisor, DEFAULT_RETRY_BACKOFFS};

    #[test]
    fn the_default_retry_backoffs_are_two_and_five_seconds() {
        assert_eq!(
            DEFAULT_RETRY_BACKOFFS,
            [
                std::time::Duration::from_secs(2),
                std::time::Duration::from_secs(5),
            ]
        );
        assert_eq!(Supervisor::new().retry_backoffs, DEFAULT_RETRY_BACKOFFS);
    }
}
