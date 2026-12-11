//! The Session's history state behind one lock: splices, compressed blocks, the nudge gate and the
//! carried turns. `prepare` is the one pipeline; every other entry point is a step of it or a
//! write the caller makes after upstream accepted a request.

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use api::state::Settings;
use prompts::{
    render_text, PinnedPrompts, PromptVars, NUDGE_EMERGENCY, NUDGE_FIRST, NUDGE_PRESSURE,
    NUDGE_TIER2, NUDGE_TIER3,
};
use serde_json::{json, Value};

use crate::carry;
use crate::compressor::{
    foldable_runs, CompressCall, CompressPolicy, Compressor, CompressorStatus, DecompressCall,
    NativeCompressor, SearchReport,
};
use crate::marker;
use crate::nudge::{self, NudgeConfig, NudgeKind, NudgeState};
use crate::server::ProxyError;
use crate::splice::{turn_key, Splice, SpliceStore};
use crate::tokens::turns_tokens;
use crate::turnkeys;
use crate::wire::{
    extract_core_contents, inject_prompts_for_wire, inject_tools_for_wire, write_core_contents,
    WireKind,
};

/// One Session's history, guarded as a whole so a request, a fold and a steer cannot interleave.
pub(crate) struct History {
    splices: SpliceStore,
    compressor: Box<dyn Compressor>,
    nudge: NudgeState,
    /// Core turns of the last request the model saw, so a new harness conversation can carry them.
    last_history: Arc<Vec<Value>>,
    carried: Vec<Value>,
    misses: FoldMisses,
    nudge_file: PathBuf,
    spill: PathBuf,
}

pub(crate) struct Prepare<'a> {
    pub wire: WireKind,
    pub settings: &'a Settings,
    pub window: usize,
    pub pins: &'a PinnedPrompts,
    pub catalog: &'a str,
    pub rules: &'a str,
    pub global_rules: &'a str,
    pub role: Option<&'a str>,
    pub goldfish: Option<&'a GoldfishPersona>,
    pub last_input_tokens: u64,
}

pub(crate) struct PrepareOutcome {
    pub nudge: Option<NudgeReport>,
    /// The nudge gate as this request left it; the caller commits it on success.
    pub gate: Option<NudgeState>,
    pub preflight: Option<String>,
    /// Why no stored fold matched, when one was expected: the session log's only trace.
    pub unmatched: Option<String>,
    /// `Some(false)`: a preflight fold cleared the sticky flag. `Some(true)`: an Emergency nudge
    /// set it. `None`: unchanged.
    pub emergency: Option<bool>,
}

pub(crate) struct NudgeReport {
    pub kind: &'static str,
    pub tokens: u64,
    pub since_last: u64,
}

pub(crate) struct GoldfishPersona {
    pub id: String,
    pub global_skills: Option<PathBuf>,
    pub project_root: PathBuf,
}
#[derive(Default)]
struct FoldMisses(HashMap<String, (String, u32)>);

impl FoldMisses {
    fn observe(&mut self, misses: Vec<(String, String)>) -> Option<String> {
        let mut changed = Vec::new();
        let mut next = HashMap::with_capacity(misses.len());
        for (id, reason) in misses {
            let streak = match self.0.get(&id) {
                Some((last, streak)) if *last == reason => *streak + 1,
                Some((_, streak)) => {
                    changed.push(format!("{id}: {reason}"));
                    *streak + 1
                }
                None => {
                    changed.push(format!("{id}: {reason}"));
                    1
                }
            };
            next.insert(id, (reason, streak));
        }
        self.0 = next;
        (!changed.is_empty()).then(|| changed.join("\n"))
    }

    fn stuck(&self) -> Vec<(String, String)> {
        let mut stuck: Vec<(String, String)> = self
            .0
            .iter()
            .filter(|(_, (_, streak))| *streak >= 2)
            .map(|(id, (reason, _))| (id.clone(), reason.clone()))
            .collect();
        stuck.sort();
        stuck
    }

    fn notice(&self) -> Option<String> {
        let lines: Vec<String> = self
            .stuck()
            .into_iter()
            .map(|(id, reason)| {
                format!("Block {id} did not apply: its turns are back in context ({reason}). Do not fold them again; the proxy keeps retrying.")
            })
            .collect();
        (!lines.is_empty()).then(|| lines.join("\n"))
    }
}

impl History {
    /// Derives `nudge.json` beside the splices file, exactly as `SessionRuntime::new` does.
    pub(crate) fn open(spill: &Path, splices_file: &Path) -> Result<Self, ProxyError> {
        let nudge_file = splices_file.with_file_name("nudge.json");
        Ok(Self {
            splices: SpliceStore::open(splices_file),
            compressor: Box::new(NativeCompressor::new(spill).map_err(ProxyError::Compression)?),
            nudge: nudge::load(&nudge_file),
            last_history: Arc::new(Vec::new()),
            carried: Vec::new(),
            misses: FoldMisses::default(),
            nudge_file,
            spill: spill.to_path_buf(),
        })
    }

    /// The whole preparation of one request, in the order the history depends on: shapes first
    /// (tools, prompts), then the stored history (carried turns, folds, splices), then the
    /// preflight backstop and finally the nudge.
    pub(crate) fn prepare(
        &mut self,
        step: Prepare<'_>,
        request: &mut Value,
    ) -> Result<PrepareOutcome, ProxyError> {
        let Prepare {
            wire,
            settings,
            window,
            pins,
            catalog,
            role,
            global_rules,
            rules,
            goldfish,
            last_input_tokens,
        } = step;
        let request = crate::server::request_body_mut(request);

        if let Some(goldfish) = goldfish {
            // A goldfish gets its persona and an exact tool allowlist, never the Session prompts and
            // never the context tools: compression is off for it. Only the overflow fold stays.
            let persona = api::personas::resolve_persona(
                goldfish.global_skills.as_deref(),
                &goldfish.project_root,
                &goldfish.id,
            )
            .ok_or_else(|| ProxyError::Persona(goldfish.id.clone()))?;
            crate::wire::isolate_goldfish(wire, request, pins, &persona);
            crate::wire::inject_text_for_wire(wire, request, global_rules);
            crate::wire::inject_text_for_wire(wire, request, rules);
        } else {
            match role {
                Some(role) if emberloop_core::steer::is_reviewer_role(role) => {
                    // Reviewers keep write (non-source reports/notes if needed) and drop edit.
                    crate::wire::remove_edit_tool(request);
                }
                Some("scout") => {
                    crate::wire::remove_edit_tool(request);
                    crate::wire::remove_write_tool(request);
                }
                _ => {}
            }
            if settings.proxy_compression && settings.inject_tool {
                inject_tools_for_wire(wire, request, pins);
            }
            inject_prompts_for_wire(wire, request, pins, catalog, global_rules, rules);
        }
        let Some(mut contents) = extract_core_contents(wire, request) else {
            return Ok(PrepareOutcome {
                nudge: None,
                gate: None,
                preflight: None,
                unmatched: None,
                emergency: None,
            });
        };
        if !self.carried.is_empty() {
            contents = carry::join(self.carried.clone(), contents);
        }
        // A fold was chosen over the history as the model saw it, steers and proxy pairs included, so
        // its stored turns include them. The harness resends its own history without them: the block
        // is looked for ignoring the turns the splice store would put back.
        let spliced = self.splices.turns();
        let _ = self.compressor.apply_skipping(&mut contents, &spliced);
        let misses = self.compressor.missed_blocks(&contents, &spliced);
        let unmatched = self.misses.observe(misses);
        self.compressor.set_stuck(self.misses.stuck());
        let folded_call_ids = self.compressor.folded_call_ids();
        self.splices
            .apply_skipping(&mut contents, &folded_call_ids)?;
        if wire == WireKind::Google {
            crate::splice::sign_unsigned_calls(&mut contents);
        }
        crate::server::strip_forged_markers(&mut contents);
        // A goldfish reads one request and answers once: folding its history would rewrite the context
        // its reviewer persona was built for, and an over-window request should fail upstream instead.
        let preflight = if settings.proxy_compression && goldfish.is_none() {
            self.preflight(&mut contents, window, settings)?
        } else {
            None
        };
        let mut emergency = preflight.as_ref().map(|_| false);
        // The stored history is shared with the outgoing turns, which copy only when a nudge rides on
        // them. The nudge goes last, on the final contents, so its turn numbers match what compress sees.
        let history = Arc::new(contents);
        self.last_history = Arc::clone(&history);
        let mut outgoing = Cow::Borrowed(history.as_slice());
        let (nudge, gate) =
            if settings.proxy_compression && settings.inject_nudge && goldfish.is_none() {
                self.nudge(&mut outgoing, window, settings, pins, last_input_tokens)?
            } else {
                (None, None)
            };
        if nudge
            .as_ref()
            .is_some_and(|report| report.kind == NudgeKind::Emergency.name())
        {
            emergency = Some(true);
        }
        write_core_contents(wire, request, &outgoing);
        Ok(PrepareOutcome {
            nudge,
            gate,
            preflight,
            unmatched,
            emergency,
        })
    }

    /// The harness conversation started over: the fold blocks are archived, the splice store is
    /// cleared and the last history is carried into the next conversation.
    pub(crate) fn reset(&mut self) -> Result<(), ProxyError> {
        NativeCompressor::archive_blocks(&self.spill)?;
        self.compressor =
            Box::new(NativeCompressor::new(&self.spill).map_err(ProxyError::Compression)?);
        let last = std::mem::replace(&mut self.last_history, Arc::new(Vec::new()));
        if !last.is_empty() {
            self.carried = carry::sanitize(Arc::unwrap_or_clone(last));
        }
        self.splices.reset()?;
        self.shut_gate()?;
        Ok(())
    }

    /// Stores the gate a request observed. Called only once upstream has accepted the
    /// request, so a failed or cancelled one leaves the gate open for the retry.
    pub(crate) fn commit_gate(&mut self, observed: NudgeState) -> Result<(), ProxyError> {
        if self.nudge != observed {
            nudge::save(&self.nudge_file, &observed)?;
            self.nudge = observed;
        }
        Ok(())
    }

    /// Stores a proxy pair (or a steered turn set) against the tool result it answers.
    pub(crate) fn record_pair(
        &mut self,
        anchor: &str,
        turns: Vec<Value>,
        after: Option<String>,
    ) -> Result<(), ProxyError> {
        let marker = first_part_id(&turns, "functionCall")
            .map(|id| turnkeys::splice_marker(&id))
            .unwrap_or_else(|| turnkeys::splice_marker("unknown"));
        let splice = Splice::new(anchor, turns)
            .with_marker(marker)
            .with_after_turn(after);
        self.splices.insert(splice)?;
        Ok(())
    }

    /// Never fails: a steer with no tool result is dropped by its caller, as `inject_steer` does.
    pub(crate) fn record_steer(&mut self, anchor: &str, id: String, turn: Value) {
        let splice = Splice {
            id: format!("steer-{id}"),
            tool_result_id: anchor.to_string(),
            marker: String::new(),
            turns: vec![turn],
            append_parts: Vec::new(),
            after_turn: None,
        };
        let _ = self.splices.insert(splice);
    }

    /// The turn a proxy pair follows: the newest turn of the request that the harness resends. The
    /// transient nudge is skipped, because no later request carries it.
    pub(crate) fn anchor(contents: &[Value]) -> Option<String> {
        contents
            .iter()
            .rev()
            .find(|turn| !turnkeys::is_transient(turn))
            .and_then(turn_key)
    }

    pub(crate) fn fold(
        &mut self,
        contents: &mut Vec<Value>,
        calls: Vec<CompressCall>,
        policy: &CompressPolicy,
    ) -> Result<String, String> {
        self.compressor.set_distill(self.nudge.distilling());
        let folded = self.compressor.compress_batch(contents, calls, policy)?;
        self.shut_gate().map_err(|error| error.to_string())?;
        Ok(folded)
    }

    pub(crate) fn decompress(
        &mut self,
        contents: &mut Vec<Value>,
        call: DecompressCall,
    ) -> Result<String, String> {
        self.compressor.decompress(contents, call)
    }

    pub(crate) fn search(&self, query: &str, limit: usize) -> Result<SearchReport, String> {
        self.compressor.search_context(query, limit)
    }

    /// `args` of a successful compress call with each range's summary replaced by the block that
    /// stores it: the summary turn is the one carrier, the call keeps only its shape.
    pub(crate) fn hide_stored_summaries(&self, args: &Value) -> Value {
        let mut hidden = args.clone();
        if hidden.get("ranges").is_some() {
            if let Some(ranges) = hidden["ranges"].as_array_mut() {
                ranges.iter_mut().for_each(|range| self.hide_summary(range));
            }
        } else {
            self.hide_summary(&mut hidden);
        }
        hidden
    }

    fn hide_summary(&self, range: &mut Value) {
        let id = range
            .get("summary")
            .and_then(Value::as_str)
            .and_then(|summary| self.compressor.block_of_summary(summary));
        if let Some(id) = id {
            range["summary"] = Value::String(format!("(stored in block {id})"));
        }
    }
    pub(crate) fn status(&self) -> CompressorStatus {
        self.compressor.status()
    }

    /// A compress or a conversation restart clears the tier flags (ticket 20) and ends the
    /// sticky emergency truncation. The first-nudge gate stays shut, so the next fold waits
    /// for the growth step instead of firing on the step after the fold.
    fn shut_gate(&mut self) -> Result<(), ProxyError> {
        self.nudge.reset_after_compress();
        nudge::save(&self.nudge_file, &self.nudge)?;
        Ok(())
    }

    /// The reference's preflight backstop: input alone over the window is folded before
    /// forwarding. The model still chose nothing here; the proxy writes the summary and the
    /// originals stay in the spill dir for `decompress`.
    fn preflight(
        &mut self,
        contents: &mut Vec<Value>,
        window: usize,
        settings: &Settings,
    ) -> Result<Option<String>, ProxyError> {
        if window == 0 {
            return Ok(None);
        }
        let policy = crate::server::compress_policy(settings);
        let mut folded = None;
        for _ in 0..4 {
            if turns_tokens(contents) <= u64::try_from(window).unwrap_or(u64::MAX) {
                break;
            }
            let end =
                crate::compressor::compressible_end(contents, policy.preserve_recent_messages);
            let Some(run) = foldable_runs(contents, end)
                .into_iter()
                .find(|run| run.len() > 1)
            else {
                break;
            };
            let call = CompressCall {
                start: run.start,
                end: run.end,
                summary: format!(
                    "Preflight fold: the request exceeded the context window, so the proxy folded turns {}–{} automatically. The originals are in the session spill dir and `decompress` restores them.",
                    run.start,
                    run.end - 1
                ),
                topic: Some("preflight".to_string()),
            };
            match self
                .compressor
                .compress_batch(contents, vec![call], &policy)
            {
                Ok(text) => folded = Some(text),
                Err(_) => break,
            }
        }
        Ok(folded)
    }

    /// Decides on the first or next nudge and, when one fires, appends it to the outgoing contents as
    /// the last turn: an insert would push the harness's own turns and break the provider prefix cache.
    /// It is transient: no splice stores it, so a later request carries it only when the gate fires
    /// again. Runs on the final contents, after the compressor and the splices, so its turn numbers are
    /// the ones `compress` will use. A turn without a tool result gets no nudge. The gate is decided on
    /// a copy and returned for the caller to commit once upstream accepts the request.
    fn nudge(
        &mut self,
        contents: &mut Cow<'_, [Value]>,
        window: usize,
        settings: &Settings,
        pins: &PinnedPrompts,
        last_input_tokens: u64,
    ) -> Result<(Option<NudgeReport>, Option<NudgeState>), ProxyError> {
        if !has_tool_result(contents) {
            return Ok((None, None));
        }
        let preserve = settings.preserve_recent_messages as usize;
        let view = crate::server::compressible_view(contents, preserve);
        let (summary_tokens, summary_ranges) = crate::server::summary_view(contents, preserve);
        let tokens = match last_input_tokens {
            0 => turns_tokens(contents),
            used => used,
        };
        let active_blocks = self.compressor.status().active_blocks as u64;
        let config = NudgeConfig {
            max_context_limit_pct: u64::from(settings.max_context_limit),
            emergency_threshold_pct: u64::from(settings.emergency_threshold_percent),
            min_pressure_benefit_tokens: u64::from(settings.min_pressure_benefit_tokens),
            tier2_trigger: u64::from(settings.tier2_trigger),
            tier3_trigger: u64::from(settings.tier3_trigger),
            estimate: last_input_tokens == 0,
        };
        let mut gate = self.nudge.clone();
        let fired = gate.observe_summaries(
            tokens,
            u64::try_from(window).unwrap_or(0),
            (view.tokens, summary_tokens),
            active_blocks,
            &config,
        );
        let Some(fired) = fired else {
            return Ok((None, Some(gate)));
        };
        let id = match fired.kind {
            NudgeKind::First => NUDGE_FIRST,
            NudgeKind::Pressure => NUDGE_PRESSURE,
            NudgeKind::Emergency => NUDGE_EMERGENCY,
            NudgeKind::Tier2 => NUDGE_TIER2,
            NudgeKind::Tier3 => NUDGE_TIER3,
        };
        let vars = PromptVars {
            context_breakdown: view.breakdown,
            since_last_nudge: format!(
                "+{} since last nudge",
                crate::server::kilo(fired.since_last)
            ),
            compressible_ranges: if fired.kind == NudgeKind::Tier2 {
                format!("{summary_ranges}\n\n{}", view.ranges)
            } else {
                view.ranges
            },
            ..PromptVars::default()
        };
        let raw = pins.text(id).unwrap_or_default();
        let mut text = render_text(id, raw, &vars)?;
        if let Some(notice) = self.misses.notice() {
            text.push_str("\n\n");
            text.push_str(&notice);
        }
        // The nudge turn is proxy-only: a fold must not store it, and no wire may see it.
        contents.to_mut().push(turnkeys::nudge_turn(&text));
        let report = NudgeReport {
            kind: fired.kind.name(),
            tokens,
            since_last: fired.since_last,
        };
        Ok((Some(report), Some(gate)))
    }
}

/// A nudge needs a tool result somewhere in the history; the turn it rides is the last one, not
/// that result.
fn has_tool_result(contents: &[Value]) -> bool {
    contents.iter().any(|turn| {
        turn.get("parts")
            .and_then(Value::as_array)
            .is_some_and(|parts| {
                parts
                    .iter()
                    .any(|part| part.get("functionResponse").is_some())
            })
    })
}

fn first_part_id(turns: &[Value], kind: &str) -> Option<String> {
    turns
        .iter()
        .filter_map(|turn| turn.get("parts")?.as_array())
        .flatten()
        .find_map(|part| part.get(kind)?.get("id")?.as_str())
        .map(str::to_string)
}

/// The visible body of a request, with the sticky emergency truncation applied when it is set.
/// Neither function touches history state, so the send path never takes the lock.
pub(crate) fn outgoing_body<'a>(
    truncated: bool,
    wire: WireKind,
    request: &'a Value,
) -> Cow<'a, Value> {
    if !truncated {
        return Cow::Borrowed(request);
    }
    let mut body = request.clone();
    if let Some(mut contents) =
        extract_core_contents(wire, crate::server::request_body_mut(&mut body))
    {
        truncate_emergency(&mut contents);
        write_core_contents(wire, crate::server::request_body_mut(&mut body), &contents);
    }
    Cow::Owned(body)
}

pub(crate) fn truncate_emergency(contents: &mut [Value]) {
    for turn in contents.iter_mut() {
        let is_summary = turn
            .get("parts")
            .and_then(Value::as_array)
            .is_some_and(|parts| {
                parts.iter().any(|part| {
                    part.get("text")
                        .and_then(Value::as_str)
                        .is_some_and(|text| text.starts_with(marker::TOOL_OK))
                })
            });
        if is_summary {
            continue;
        }
        let mut truncated_raw = None;
        let Some(parts) = turn.get_mut("parts").and_then(Value::as_array_mut) else {
            continue;
        };
        for part in parts {
            let Some(response) = part.get("functionResponse") else {
                continue;
            };
            let Some(result) = response
                .get("response")
                .and_then(|response| response.get("result"))
                .and_then(Value::as_str)
            else {
                continue;
            };
            if result.len() <= 4_000 {
                continue;
            }
            let head: String = result.chars().take(2_000).collect();
            let tail: String = result
                .chars()
                .rev()
                .take(1_000)
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            let truncated = format!(
                "{head}\n\n[... emergency truncation: {} chars omitted from the visible tool output; the stored history and spill copy are unchanged ...]\n\n{tail}",
                result.len() - head.len() - tail.len()
            );
            let id = response
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            if let Some(slot) = part
                .get_mut("functionResponse")
                .and_then(|response| response.get_mut("response"))
                .and_then(|response| response.get_mut("result"))
            {
                *slot = json!(&truncated);
            }
            truncated_raw = Some((id, truncated));
        }
        if let Some((id, text)) = truncated_raw {
            if let Some(raw) = turn.get_mut(turnkeys::RAW) {
                crate::wire::set_raw_result_text(raw, &id, &text);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::path::PathBuf;

    use prompts::PromptStore;
    use tempfile::{tempdir, TempDir};

    fn history() -> (TempDir, History) {
        let dir = tempdir().unwrap();
        let history = History::open(dir.path(), &dir.path().join("splices.jsonl")).unwrap();
        (dir, history)
    }

    fn pins() -> PinnedPrompts {
        let dir = tempdir().unwrap();
        let store = PromptStore::new(dir.path().join("prompts"));
        PinnedPrompts::pin(&store, &PromptVars::default()).unwrap()
    }

    fn gate_file(dir: &TempDir) -> PathBuf {
        dir.path().join("nudge.json")
    }

    fn splices(dir: &TempDir) -> Vec<Value> {
        std::fs::read_to_string(dir.path().join("splices.jsonl"))
            .unwrap_or_default()
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn pair(call: &str) -> Vec<Value> {
        vec![
            json!({"role": "model", "parts": [{"functionCall": {"id": call, "name": "bash", "args": {}}}]}),
            json!({"role": "user", "parts": [{"functionResponse": {"id": call, "name": "bash", "response": {"result": "ok"}}}]}),
        ]
    }

    fn body(turns: Vec<Value>) -> Value {
        json!({ "contents": turns })
    }

    /// One preparation step with the settings and window these tests pin.
    fn step<'a>(pins: &'a PinnedPrompts, settings: &'a Settings) -> Prepare<'a> {
        Prepare {
            wire: WireKind::Google,
            settings,
            window: 0,
            pins,
            catalog: "",
            rules: "",
            global_rules: "",
            role: None,
            goldfish: None,
            last_input_tokens: 0,
        }
    }

    fn fired_gate() -> NudgeState {
        let mut gate = NudgeState::default();
        gate.observe_with(200_000, 1_000_000, 200_000, 0, &NudgeConfig::default());
        gate
    }

    fn heavy_conversation() -> Vec<Value> {
        json!([
            { "role": "user", "parts": [{ "text": "run it" }] },
            {
                "role": "model",
                "parts": [{ "functionCall": { "name": "bash", "id": "call_9", "args": {} } }]
            },
            {
                "role": "model",
                "parts": [{
                    "functionResponse": { "name": "bash", "id": "call_9", "response": { "output": "x".repeat(440_000) } }
                }]
            },
            { "role": "user", "parts": [{ "text": "next" }] },
            { "role": "model", "parts": [{ "text": "ok" }] },
            { "role": "user", "parts": [{ "text": "continue" }] }
        ])
        .as_array()
        .cloned()
        .unwrap()
    }

    #[test]
    fn prepare_runs_the_page_steps_in_order() {
        let (_dir, mut history) = history();
        let pins = pins();
        history.record_pair("call_1", pair("call_1"), None).unwrap();
        let harness = vec![
            json!({"role": "user", "parts": [{"text": "run it"}]}),
            json!({"role": "model", "parts": [{"functionCall": {"id": "call_1", "name": "bash", "args": {}}}]}),
            json!({"role": "user", "parts": [{"functionResponse": {"id": "call_1", "name": "bash", "response": {"result": "x".repeat(200_000)}}}]}),
            json!({"role": "model", "parts": [{"text": "ok"}]}),
            json!({"role": "user", "parts": [{"text": "go on"}]}),
        ];
        let mut request = body(harness.clone());
        let settings = Settings {
            preserve_recent_messages: 0,
            ..Default::default()
        };
        let outcome = history
            .prepare(
                Prepare {
                    wire: WireKind::Google,
                    settings: &settings,
                    window: 1_000_000,
                    pins: &pins,
                    catalog: "CATALOG",
                    rules: "",
                    global_rules: "",
                    role: None,
                    goldfish: None,
                    last_input_tokens: 200_000,
                },
                &mut request,
            )
            .unwrap();
        assert!(
            request["tools"].is_array(),
            "the compression tools are injected before the contents are read"
        );
        assert!(
            request["systemInstruction"].is_object(),
            "the pinned prompts land in the same step"
        );
        let contents = request["contents"].as_array().unwrap();
        assert_eq!(contents[0]["parts"][0]["text"], "run it");
        assert_eq!(contents[1]["parts"][0]["functionCall"]["id"], "call_1");
        assert_eq!(contents[2]["parts"][0]["functionResponse"]["id"], "call_1");
        let report = outcome.nudge.expect("the nudge fires on a heavy usage");
        assert_eq!(report.kind, "pressure");
        let last = contents.last().unwrap()["parts"]
            .as_array()
            .and_then(|parts| parts.last())
            .and_then(|part| part["text"].as_str())
            .unwrap();
        assert!(
            last.starts_with("⚠️ Context limit reached"),
            "the nudge is appended after the history is written back: {last}"
        );
        assert_eq!(outcome.emergency, None, "a first nudge sets no sticky flag");
        assert!(outcome.preflight.is_none(), "the request fits the window");
    }

    #[test]
    fn a_steer_anchors_after_the_last_tool_result() {
        let (dir, mut history) = history();
        let contents = vec![
            json!({"role": "user", "parts": [{"text": "run it"}]}),
            json!({"role": "user", "parts": [{"functionResponse": {"id": "call_2", "name": "bash", "response": {"result": "ok"}}}]}),
        ];
        assert_eq!(History::anchor(&contents), Some("call:call_2".into()));
        assert_eq!(
            History::anchor(&[json!({"role": "model", "parts": [{"text": "no user turn here"}]})]),
            None,
            "a model turn is never an anchor: the wire takes a stored model turn only after a user turn"
        );
        history.record_steer(
            "call_2",
            "s1".into(),
            json!({"role": "user", "parts": [{"text": "steer"}]}),
        );
        let stored = splices(&dir);
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0]["id"], "steer-s1");
        assert_eq!(stored[0]["tool_result_id"], "call_2");
        assert_eq!(stored[0]["turns"][0]["role"], "user");
        assert!(
            stored[0].get("after_turn").is_none(),
            "a steer rides the tool result it was anchored on"
        );
    }

    #[test]
    fn a_proxy_pair_is_stored_against_the_call_it_answers() {
        let (dir, mut history) = history();
        history
            .record_pair("call_7", pair("call_7"), Some("call:call_6".into()))
            .unwrap();
        let stored = splices(&dir);
        assert_eq!(stored[0]["id"], "call_7");
        assert_eq!(stored[0]["tool_result_id"], "call_7");
        assert_eq!(stored[0]["marker"], "emberloop-splice:call_7");
        assert_eq!(stored[0]["after_turn"], "call:call_6");
        assert_eq!(stored[0]["turns"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn a_streamed_round_stores_its_pair_and_extends_the_body() {
        let (dir, mut history) = history();
        let turns = pair("call_3");
        history.record_pair("call_3", turns.clone(), None).unwrap();
        let stored = splices(&dir);
        assert_eq!(stored[0]["turns"], json!(turns));
        let mut request = body(vec![json!({"role": "user", "parts": [{"text": "run it"}]})]);
        let mut contents = vec![json!({"role": "user", "parts": [{"text": "run it"}]})];
        contents.extend(turns);
        write_core_contents(WireKind::Google, &mut request, &contents);
        assert_eq!(
            request["contents"].as_array().unwrap().len(),
            3,
            "the streamed pair is written back into the request body"
        );
    }

    #[test]
    fn a_harness_anchored_round_stores_no_after_turn() {
        let (dir, mut history) = history();
        history.record_pair("call_5", pair("call_5"), None).unwrap();
        let stored = splices(&dir);
        assert_eq!(stored[0]["tool_result_id"], "call_5");
        assert!(
            stored[0].get("after_turn").is_none(),
            "the harness's own call is the anchor"
        );
    }

    #[test]
    fn reset_archives_blocks_and_carries_the_sanitized_history() {
        let (dir, mut history) = history();
        let pins = pins();
        let settings = Settings {
            ..Default::default()
        };
        let mut first = body(vec![
            json!({"role": "user", "parts": [{"text": "run it"}]}),
            json!({"role": "model", "parts": [{"text": "done"}]}),
        ]);
        history.prepare(step(&pins, &settings), &mut first).unwrap();
        history.reset().unwrap();
        let mut second = body(vec![json!({"role": "user", "parts": [{"text": "next"}]})]);
        history
            .prepare(step(&pins, &settings), &mut second)
            .unwrap();
        let carried = first["contents"].as_array().unwrap().clone();
        let contents = second["contents"].as_array().unwrap();
        assert_eq!(
            contents[..carried.len()],
            carried[..],
            "the reset history leads the next request"
        );
        assert_eq!(contents[carried.len()]["parts"][0]["text"], "next");
        let carried_files = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().contains("carri"))
            .count();
        assert_eq!(carried_files, 0, "carried history is memory only");
    }

    #[test]
    fn reset_leaves_no_splice_and_shuts_the_gate() {
        let (dir, mut history) = history();
        history.record_pair("call_1", pair("call_1"), None).unwrap();
        assert_eq!(splices(&dir).len(), 1);
        let observed = fired_gate();
        history.commit_gate(observed.clone()).unwrap();
        history.reset().unwrap();
        assert!(splices(&dir).is_empty(), "the splice store was cleared");
        let mut expected = observed;
        expected.reset_after_compress();
        assert_eq!(nudge::load(&gate_file(&dir)), expected);
    }

    #[test]
    fn a_fold_shuts_the_nudge_gate() {
        let (dir, mut history) = history();
        let observed = fired_gate();
        history.commit_gate(observed.clone()).unwrap();
        let mut contents: Vec<Value> = (0..6)
            .map(|index| {
                json!({"role": "model", "parts": [{"text": format!("turn {index} {}", "x".repeat(400))}]})
            })
            .collect();
        let call = CompressCall {
            start: 1,
            end: 3,
            summary: "s".repeat(400),
            topic: None,
        };
        let folded = history
            .fold(&mut contents, vec![call], &CompressPolicy::default())
            .unwrap();
        assert!(!folded.is_empty());
        let mut expected = observed;
        expected.reset_after_compress();
        assert_eq!(
            nudge::load(&gate_file(&dir)),
            expected,
            "the gate the fold reset is saved"
        );
    }

    #[test]
    fn commit_gate_writes_only_when_the_observed_gate_changed() {
        let (dir, mut history) = history();
        let observed = fired_gate();
        history.commit_gate(observed.clone()).unwrap();
        std::fs::remove_file(gate_file(&dir)).unwrap();
        history.commit_gate(observed).unwrap();
        assert!(
            !gate_file(&dir).exists(),
            "an unchanged gate writes nothing"
        );
    }

    #[test]
    fn a_nudge_after_a_later_user_prompt_moves_no_turn() {
        let (_dir, mut history) = history();
        let pins = pins();
        let turns = heavy_conversation();
        let mut contents = Cow::Borrowed(turns.as_slice());
        let settings = Settings {
            preserve_recent_messages: 1,
            ..Default::default()
        };
        let (report, _) = history
            .nudge(&mut contents, 1_000_000, &settings, &pins, 200_000)
            .unwrap();
        assert!(
            report.is_some(),
            "the first nudge fires on a heavy conversation"
        );
        assert_eq!(
            &contents[..turns.len()],
            turns.as_slice(),
            "the nudge moves no turn the harness sent"
        );
        assert_eq!(
            contents
                .iter()
                .filter(|turn| turn["_nudge"] == Value::Bool(true))
                .count(),
            1,
            "one nudge turn"
        );
        assert_eq!(
            contents.len(),
            turns.len() + 1,
            "the nudge adds exactly one turn"
        );
        assert!(
            contents.last().is_some_and(turnkeys::is_transient),
            "the nudge is the last turn"
        );
    }

    #[test]
    fn a_nudge_is_silent_when_the_latest_user_message_blocks_the_only_mass() {
        let (_dir, mut history) = history();
        let pins = pins();
        let settings = Settings {
            preserve_recent_messages: 2,
            ..Default::default()
        };
        // The 300000-character result sits after the latest user message at turn 2. Inside
        // 1..len-2 it would be counted, but no fold may cover the latest message, so the
        // range ends at turn 2 and holds too little mass to carry a nudge.
        let contents = vec![
            json!({"role": "user", "parts": [{"text": "first prompt"}]}),
            json!({"role": "model", "parts": [{"text": "a".repeat(2_000)}]}),
            json!({"role": "user", "parts": [{"text": "latest prompt"}]}),
            json!({"role": "model", "parts": [{"functionCall": {"name": "bash", "id": "call_1", "args": {}}}]}),
            json!({"role": "model", "parts": [{"functionResponse": {"name": "bash", "id": "call_1", "response": {"output": "x".repeat(300_000)}}}]}),
            json!({"role": "model", "parts": [{"text": "ok"}]}),
            json!({"role": "model", "parts": [{"text": "more"}]}),
        ];
        let mut outgoing = Cow::Borrowed(contents.as_slice());
        let (nudge, gate) = history
            .nudge(&mut outgoing, 100_000, &settings, &pins, 80_000)
            .unwrap();
        assert!(nudge.is_none(), "{:?}", nudge.map(|report| report.kind));
        assert!(gate.is_some());
        assert_eq!(outgoing.len(), 7, "no nudge turn was inserted");
        assert!(
            matches!(outgoing, Cow::Borrowed(_)),
            "without a nudge the turns are never copied"
        );

        // Control: the same mass with the latest message at the end is compressible, so a nudge
        // fires (emergency, as the usage is over 25 percent of this window).
        let control = vec![
            json!({"role": "user", "parts": [{"text": "first prompt"}]}),
            json!({"role": "model", "parts": [{"text": "a".repeat(2_000)}]}),
            json!({"role": "model", "parts": [{"functionCall": {"name": "bash", "id": "call_1", "args": {}}}]}),
            json!({"role": "model", "parts": [{"functionResponse": {"name": "bash", "id": "call_1", "response": {"output": "x".repeat(300_000)}}}]}),
            json!({"role": "model", "parts": [{"text": "ok"}]}),
            json!({"role": "model", "parts": [{"text": "more"}]}),
            json!({"role": "user", "parts": [{"text": "continue"}]}),
        ];
        let mut outgoing = Cow::Borrowed(control.as_slice());
        let (nudge, _) = history
            .nudge(&mut outgoing, 100_000, &settings, &pins, 80_000)
            .unwrap();
        assert_eq!(nudge.map(|report| report.kind), Some("emergency"));
    }

    #[test]
    fn emergency_truncation_shortens_tool_output_but_not_a_summary() {
        let big = "x".repeat(10_000);
        let mut contents = vec![
            json!({"role": "user", "parts": [{"text": "📦 [acp] Compressed turns 1–2"}]}),
            json!({"role": "model", "parts": [{"functionResponse": {"id": "c1", "name": "bash", "response": {"result": big}}}]}),
        ];
        truncate_emergency(&mut contents);
        assert_eq!(
            contents[0]["parts"][0]["text"],
            "📦 [acp] Compressed turns 1–2"
        );
        let result = contents[1]["parts"][0]["functionResponse"]["response"]["result"]
            .as_str()
            .unwrap();
        assert!(result.contains("emergency truncation"), "{}", result.len());
        assert!(result.len() < 4_000);
    }

    #[test]
    fn forged_markers_are_stripped_from_model_text() {
        let mut contents = vec![
            json!({"role": "model", "parts": [{"text": "📦 [acp] compress\nanswer"}]}),
            json!({"role": "user", "parts": [{"text": "📦 [acp] keep me"}]}),
        ];
        crate::server::strip_forged_markers(&mut contents);
        assert_eq!(contents[0]["parts"][0]["text"], "answer");
        assert_eq!(
            contents[1]["parts"][0]["text"], "📦 [acp] keep me",
            "only model text is cleaned"
        );
    }

    #[test]
    fn preflight_folds_until_the_request_fits_the_window() {
        let (_dir, mut history) = history();
        let mut contents = (0..12)
            .map(|index| {
                json!({"role": "model", "parts": [{"text": format!("turn {index} {}", "x".repeat(400))}]})
            })
            .collect::<Vec<_>>();
        let before = turns_tokens(&contents);
        let settings = Settings::default();
        let folded = history.preflight(&mut contents, 20, &settings).unwrap();
        assert!(folded.is_some());
        assert!(turns_tokens(&contents) < before);
        assert!(contents[1]["parts"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Preflight fold"));
    }

    #[test]
    fn preflight_folds_a_long_single_turn_whose_only_user_message_is_turn_zero() {
        let (_dir, mut history) = history();
        // One user prompt at turn 0 and a long agent tail: no fold may include turn 0, but the
        // tail after it is compressible, so the backstop must still fold it.
        let mut contents: Vec<Value> = (0..10)
            .map(|index| match index {
                0 => json!({"role": "user", "parts": [{"text": "start the task"}]}),
                _ => json!({"role": "model", "parts": [{"text": format!("step {index} {}", "x".repeat(400))}]}),
            })
            .collect();
        let before = turns_tokens(&contents);
        let settings = Settings {
            preserve_recent_messages: 2,
            ..Default::default()
        };
        let folded = history.preflight(&mut contents, 20, &settings).unwrap();
        assert!(folded.is_some(), "the backstop folds the tail after turn 0");
        assert!(turns_tokens(&contents) < before);
        assert_eq!(contents[0]["parts"][0]["text"], "start the task");
        assert!(contents[1]["parts"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Preflight fold"));
    }

    #[test]
    fn preflight_folds_the_old_turns_and_keeps_the_latest_user_message_verbatim() {
        let (_dir, mut history) = history();
        // The latest user prompt is turn 10, followed by a long model tail: a fold of everything but
        // the preserved tail would reach it.
        let mut contents: Vec<Value> = (0..14)
            .map(|index| match index {
                0 => json!({"role": "user", "parts": [{"text": "first prompt"}]}),
                10 => json!({"role": "user", "parts": [{"text": "latest prompt"}]}),
                _ => json!({"role": "model", "parts": [{"text": format!("step {index} with some text")}]}),
            })
            .collect();
        let settings = Settings::default();
        let folded = history.preflight(&mut contents, 20, &settings).unwrap();
        assert!(folded.is_some());
        assert!(contents.len() < 14);
        assert!(contents
            .iter()
            .any(|turn| turn["parts"][0]["text"] == "latest prompt"));
    }

    #[test]
    fn a_block_that_misses_twice_is_stuck_and_a_repeat_is_logged_once() {
        let mut misses = FoldMisses::default();
        let miss = || vec![("b1".to_string(), "turn 1 differs".to_string())];
        assert_eq!(misses.observe(miss()).unwrap(), "b1: turn 1 differs");
        assert!(misses.stuck().is_empty() && misses.notice().is_none());
        assert!(misses.observe(miss()).is_none());
        assert_eq!(misses.stuck(), miss());
        assert!(misses.notice().unwrap().contains("Block b1 did not apply"));
        assert!(misses.observe(Vec::new()).is_none());
        assert!(misses.stuck().is_empty());
    }

    #[test]
    fn a_folded_call_keeps_its_shape_and_loses_the_summary_text() {
        use crate::compressor::{CompressCall, CompressPolicy};
        let (_dir, mut history) = history();
        let mut contents: Vec<Value> = (0..4)
            .map(|index| json!({"role": "model", "parts": [{"text": format!("turn {index}")}]}))
            .collect();
        let call = |summary: &str| CompressCall {
            start: 0,
            end: 2,
            summary: summary.into(),
            topic: Some("t".into()),
        };
        history
            .fold(
                &mut contents,
                vec![call("long summary")],
                &CompressPolicy::default(),
            )
            .unwrap();
        let ranges =
            json!({"ranges": [{"start": 0, "end": 2, "summary": "long summary", "topic": "t"}]});
        let hidden = history.hide_stored_summaries(&ranges);
        assert_eq!(hidden["ranges"][0]["summary"], "(stored in block b1)");
        assert_eq!(hidden["ranges"][0]["topic"], "t");
        let single = json!({"start": 0, "end": 2, "summary": "long summary"});
        assert_eq!(
            history.hide_stored_summaries(&single)["summary"],
            "(stored in block b1)"
        );
        let unknown = json!({"start": 0, "end": 2, "summary": "never stored"});
        assert_eq!(history.hide_stored_summaries(&unknown), unknown);
    }
}
