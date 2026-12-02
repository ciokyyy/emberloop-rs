//! Submit enforcement: every subagent turn must end with an accepted `submit`.
use super::{deliver, prompt_child_raw, Supervisor, GOLDFISH};
use crate::state::AppState;
use emberloop_core::events::{EventKind, SessionEvent};
use emberloop_core::steer::SubagentReport;

pub(crate) const NUDGE_PROMPT: &str =
    "You ended without calling submit. Call submit(status, report, summary) now; do not do other work.";
const MAX_NUDGES: u32 = 3;
const REPORT_LIMIT: usize = 12000;

/// One subagent turn: how many nudges it took, whether a report was accepted, and its final text.
#[derive(Default)]
pub(super) struct SubmitGuard {
    nudges: u32,
    submitted: bool,
    text: String,
}

/// Every subagent turn starts a fresh obligation: spawn, steer and review all reach this.
pub(super) async fn begin_turn(supervisor: &Supervisor, child_id: &str) {
    supervisor
        .state
        .lock()
        .await
        .submits
        .insert(child_id.to_string(), SubmitGuard::default());
}

/// Only a delivery that left `submit` is an accepted report; a refused one leaves the turn open.
pub(super) async fn record_submit(supervisor: &Supervisor, child_id: &str) {
    if let Some(guard) = supervisor.state.lock().await.submits.get_mut(child_id) {
        guard.submitted = true;
    }
}

async fn forget(supervisor: &Supervisor, child_id: &str) {
    supervisor.state.lock().await.submits.remove(child_id);
}

/// The submit half of the one watcher: capture text, then enforce once the turn idles.
pub(super) async fn handle(supervisor: &Supervisor, state: &AppState, event: &SessionEvent) {
    if event.seq == 0 {
        return;
    }
    match event.kind {
        EventKind::AssistantChunk => remember_text(supervisor, event).await,
        EventKind::Status if super::recovery::is_refusal(event) => {}
        EventKind::Status => match event.data["state"].as_str().unwrap_or("") {
            "idle" => enforce(supervisor, state, &event.session_id).await,
            "cancelled" => forget(supervisor, &event.session_id).await,
            _ => {}
        },
        _ => {}
    }
}

/// The turn's text so far, cleared so a later rung's refusal does not repeat this one.
pub(super) async fn take_turn_text(supervisor: &Supervisor, child_id: &str) -> String {
    let mut inner = supervisor.state.lock().await;
    inner
        .submits
        .get_mut(child_id)
        .map(|guard| std::mem::take(&mut guard.text))
        .unwrap_or_default()
}

async fn remember_text(supervisor: &Supervisor, event: &SessionEvent) {
    let Some(text) = event.data["text"].as_str() else {
        return;
    };
    let mut inner = supervisor.state.lock().await;
    if let Some(guard) = inner.submits.get_mut(&event.session_id) {
        guard.text.push_str(text);
        let total = guard.text.chars().count();
        if total > REPORT_LIMIT {
            guard.text = guard.text.chars().skip(total - REPORT_LIMIT).collect();
        }
    }
}

/// Next nudge number for this turn; `None` once an accepted report or no open turn is left.
async fn next_nudge(supervisor: &Supervisor, child_id: &str) -> Option<u32> {
    let mut inner = supervisor.state.lock().await;
    let guard = inner.submits.get_mut(child_id)?;
    if guard.submitted {
        inner.submits.remove(child_id);
        return None;
    }
    guard.nudges += 1;
    Some(guard.nudges)
}

/// Whether the open turn already has an accepted report.
async fn is_submitted(supervisor: &Supervisor, child_id: &str) -> bool {
    let inner = supervisor.state.lock().await;
    inner
        .submits
        .get(child_id)
        .is_some_and(|guard| guard.submitted)
}

/// Its report is delivered, so the stop is quiet: no "stopped" report to the parent.
async fn stop_finished_goldfish(supervisor: &Supervisor, state: &AppState, child_id: &str) {
    if let Err(error) = supervisor.cancel(state, child_id, false).await {
        tracing::warn!(?error, "could not stop a goldfish after its report");
    }
}

async fn nudge(state: &AppState, child_id: &str) {
    if let Err(error) = prompt_child_raw(state, child_id, NUDGE_PROMPT.to_string()).await {
        tracing::warn!(?error, "could not nudge a subagent to submit");
    }
}

async fn enforce(supervisor: &Supervisor, state: &AppState, child_id: &str) {
    let Some(child) = state.sessions.get(child_id).await else {
        forget(supervisor, child_id).await;
        return;
    };
    let Some(assignment) = child.reviewer.clone() else {
        return;
    };
    let submitted = is_submitted(supervisor, child_id).await;
    match next_nudge(supervisor, child_id).await {
        None if submitted && assignment.role == GOLDFISH => {
            stop_finished_goldfish(supervisor, state, child_id).await;
        }
        None => {}
        Some(nudges) if nudges <= MAX_NUDGES => nudge(state, child_id).await,
        Some(_) => file_blocked(supervisor, state, &child, &assignment).await,
    }
}

/// The parent must never stay silent, so the bound ends in a report carrying the turn's own text.
async fn file_blocked(
    supervisor: &Supervisor,
    state: &AppState,
    child: &store::SessionMeta,
    assignment: &store::sessions::ReviewerAssignment,
) {
    let text = {
        let mut inner = supervisor.state.lock().await;
        inner
            .submits
            .remove(&child.id)
            .map(|guard| guard.text)
            .unwrap_or_default()
    };
    let body = text.trim();
    let report = SubagentReport {
        session_id: child.id.clone(),
        role: assignment.role.clone(),
        ticket_path: assignment.ticket_path.clone(),
        status: "blocked".into(),
        summary: format!("{} ended without a report", assignment.role),
        report: if body.is_empty() {
            "The subagent ended its turn without calling submit and left no final text.".into()
        } else {
            body.to_string()
        },
    };
    if let Err(error) = deliver(state, &assignment.parent_id, report).await {
        tracing::error!(
            ?error,
            "could not file a blocked report for a missing submit"
        );
    }
    if assignment.role == GOLDFISH {
        stop_finished_goldfish(supervisor, state, &child.id).await;
    }
}
