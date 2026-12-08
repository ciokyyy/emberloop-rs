#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The golden corpus for request preparation: four wires × four scenarios, captured from the
//! code as it prepared a request. The inputs below and the fixtures
//! are the contract.
//!
//! `cargo nextest run -p proxy --test golden_prepare --run-ignored ignored-only` rewrites the
//! fixtures.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use api::models::ModelCatalogue;
use api::state::Settings;
use emberloop_core::events::EventBus;
use emberloop_core::steer::SteerQueues;
use prompts::PromptStore;
use proxy::server::{prepare_for_test, PrepareStep, PreparedCorpus};
use proxy::wire::WireKind;
use proxy::{ProxyConfig, ProxyState};
use serde_json::{json, Value};
use store::{DataRoot, Project, ProjectsStore, SessionMeta, SessionsStore};
use tempfile::tempdir;

const SESSION: &str = "ses_corpus";
const PROJECT_ROOT: &str = "/corpus/project";
/// A result big enough for `ctx` to replace it with a handle (over `ctx::MIN_TOKENS`).
const OVERSIZED_CHARS: usize = 20_000;
/// Two results just under `ctx::MIN_TOKENS`, so about 6 000 tokens survive for the gate: over the
/// first nudge threshold and under the window.
const NUDGE_CHARS: usize = 12_000;

#[derive(Debug, Clone, Copy)]
struct Case {
    wire: WireKind,
    scenario: Scenario,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scenario {
    Fresh,
    AfterReset,
    AfterFold,
    FirstNudge,
}

const WIRES: [(&str, WireKind); 4] = [
    ("google", WireKind::Google),
    ("openai-chat", WireKind::OpenAiChat),
    ("anthropic", WireKind::Anthropic),
    ("openai-responses", WireKind::OpenAiResponses),
];

const SCENARIOS: [(&str, Scenario); 4] = [
    ("fresh", Scenario::Fresh),
    ("after-reset", Scenario::AfterReset),
    ("after-fold", Scenario::AfterFold),
    ("first-nudge", Scenario::FirstNudge),
];

fn cases() -> Vec<Case> {
    WIRES
        .iter()
        .flat_map(|(_, wire)| {
            SCENARIOS.iter().map(|(_, scenario)| Case {
                wire: *wire,
                scenario: *scenario,
            })
        })
        .collect()
}

fn wire_name(wire: WireKind) -> &'static str {
    WIRES
        .iter()
        .find(|(_, kind)| *kind == wire)
        .map(|(name, _)| *name)
        .unwrap()
}

fn scenario_name(scenario: Scenario) -> &'static str {
    SCENARIOS
        .iter()
        .find(|(_, kind)| *kind == scenario)
        .map(|(name, _)| *name)
        .unwrap()
}

fn fixture_dir(case: Case) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/prepare")
        .join(wire_name(case.wire))
        .join(scenario_name(case.scenario))
}

/// The nudge gates are pinned open so one small body reaches the first nudge the way a 75 000-token
/// body would under the defaults; the window stays above the body so preflight never folds first.
fn settings() -> Settings {
    Settings {
        ctx_spill_enabled: true,
        preserve_recent_messages: 0,
        max_context_limit: 100,
        emergency_threshold_percent: 100,
        ..Settings::default()
    }
}

fn window(scenario: Scenario) -> usize {
    match scenario {
        Scenario::FirstNudge => 10_000,
        _ => 1_000_000,
    }
}

async fn state(dir: &Path) -> ProxyState {
    let data_root = DataRoot::new(dir);
    let sessions = SessionsStore::load(data_root.clone()).await.unwrap();
    let projects = ProjectsStore::load(data_root.projects_file())
        .await
        .unwrap();
    projects
        .insert(Project {
            id: "proj_1".into(),
            name: "corpus".into(),
            root: PathBuf::from(PROJECT_ROOT),
            tools: Vec::new(),
            env: Default::default(),
        })
        .await
        .unwrap();
    sessions
        .insert(SessionMeta {
            id: SESSION.into(),
            project_id: "proj_1".into(),
            title: "corpus".into(),
            created_at: 1,
            updated_at: 1,
            ..SessionMeta::default()
        })
        .await
        .unwrap();
    let prompts = Arc::new(PromptStore::new(dir.join("prompts")));
    let models = Arc::new(ModelCatalogue::new(
        data_root.model_catalogue_file(),
        Vec::new(),
    ));
    ProxyState::new(
        ProxyConfig::new(b"corpus-secret"),
        sessions,
        projects,
        data_root,
        prompts,
        models,
        Arc::new(EventBus::new(64)),
        SteerQueues::default(),
        Arc::new(tokio::sync::RwLock::new(settings())),
    )
}

/// One turn of a wire body, before it is rendered in the wire's own shape.
enum Turn {
    Text(&'static str),
    Call {
        id: &'static str,
        name: &'static str,
    },
    Result {
        id: &'static str,
        name: &'static str,
        chars: usize,
    },
}

fn call(id: &'static str, name: &'static str) -> Turn {
    Turn::Call { id, name }
}

fn result(id: &'static str, name: &'static str, chars: usize) -> Turn {
    Turn::Result { id, name, chars }
}

fn history(scenario: Scenario) -> Vec<Turn> {
    match scenario {
        Scenario::Fresh => vec![
            Turn::Text("hello"),
            call("call_1", "bash"),
            result("call_1", "bash", 40),
        ],
        Scenario::AfterReset => vec![
            Turn::Text("hello"),
            call("call_1", "bash"),
            result("call_1", "bash", OVERSIZED_CHARS),
            Turn::Text("done"),
        ],
        Scenario::AfterFold => vec![
            Turn::Text("one"),
            Turn::Text("two"),
            call("call_1", "bash"),
            result("call_1", "bash", 40),
            Turn::Text("three"),
            call("call_2", "read"),
            result("call_2", "read", 40),
            Turn::Text("four"),
        ],
        Scenario::FirstNudge => vec![
            Turn::Text("hello"),
            call("call_1", "bash"),
            result("call_1", "bash", NUDGE_CHARS),
            call("call_2", "read"),
            result("call_2", "read", NUDGE_CHARS),
        ],
    }
}

fn filled(chars: usize) -> String {
    format!("line one of the output\n{}", "x".repeat(chars))
}

fn body(wire: WireKind, turns: &[Turn]) -> Value {
    match wire {
        WireKind::Google => json!({
            "model": "corpus",
            "contents": turns.iter().map(google_turn).collect::<Vec<_>>(),
        }),
        WireKind::OpenAiChat => json!({
            "model": "corpus",
            "messages": turns.iter().map(chat_message).collect::<Vec<_>>(),
        }),
        WireKind::Anthropic => json!({
            "model": "corpus",
            "max_tokens": 1024,
            "messages": turns.iter().map(anthropic_message).collect::<Vec<_>>(),
        }),
        WireKind::OpenAiResponses => json!({
            "model": "corpus",
            "input": turns.iter().map(responses_item).collect::<Vec<_>>(),
        }),
    }
}

fn google_turn(turn: &Turn) -> Value {
    match turn {
        Turn::Text(text) => json!({"role": "user", "parts": [{"text": text}]}),
        Turn::Call { id, name } => json!({"role": "model", "parts": [{"functionCall": {
            "id": id, "name": name, "args": {"command": "ls"},
        }}]}),
        Turn::Result { id, name, chars } => json!({"role": "user", "parts": [{"functionResponse": {
            "id": id, "name": name, "response": {"result": filled(*chars)},
        }}]}),
    }
}

fn chat_message(turn: &Turn) -> Value {
    match turn {
        Turn::Text(text) => json!({"role": "user", "content": text}),
        Turn::Call { id, name } => json!({"role": "assistant", "tool_calls": [{
            "id": id,
            "type": "function",
            "function": {"name": name, "arguments": "{\"command\":\"ls\"}"},
        }]}),
        Turn::Result { id, name, chars } => json!({
            "role": "tool", "tool_call_id": id, "name": name, "content": filled(*chars),
        }),
    }
}

fn anthropic_message(turn: &Turn) -> Value {
    match turn {
        Turn::Text(text) => json!({"role": "user", "content": [{"type": "text", "text": text}]}),
        Turn::Call { id, name } => json!({"role": "assistant", "content": [{
            "type": "tool_use", "id": id, "name": name, "input": {"command": "ls"},
        }]}),
        Turn::Result { id, name: _, chars } => json!({"role": "user", "content": [{
            "type": "tool_result", "tool_use_id": id, "content": filled(*chars),
        }]}),
    }
}

fn responses_item(turn: &Turn) -> Value {
    match turn {
        Turn::Text(text) => json!({"type": "message", "role": "user", "content": [
            {"type": "input_text", "text": text},
        ]}),
        Turn::Call { id, name } => json!({
            "type": "function_call", "call_id": id, "name": name,
            "arguments": "{\"command\":\"ls\"}",
        }),
        Turn::Result { id, name: _, chars } => json!({
            "type": "function_call_output", "call_id": id, "output": filled(*chars),
        }),
    }
}

fn script(scenario: Scenario, wire: WireKind) -> Vec<PrepareStep> {
    let body = body(wire, &history(scenario));
    match scenario {
        Scenario::Fresh | Scenario::FirstNudge => vec![PrepareStep::Request(body)],
        Scenario::AfterReset => vec![
            PrepareStep::Request(body.clone()),
            PrepareStep::Reset,
            PrepareStep::Request(body),
        ],
        Scenario::AfterFold => vec![
            PrepareStep::Request(body.clone()),
            PrepareStep::Fold {
                start: 0,
                end: 4,
                summary: "Folded the two opening turns and their tool round: the corpus records \
                          what prepare sends once a block is stored."
                    .into(),
            },
            PrepareStep::Request(body),
        ],
    }
}

async fn run(case: Case) -> PreparedCorpus {
    let dir = tempdir().unwrap();
    let state = state(dir.path()).await;
    prepare_for_test(
        &state,
        SESSION,
        case.wire,
        window(case.scenario),
        &settings(),
        &script(case.scenario, case.wire),
    )
    .await
    .unwrap()
}

fn read(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// `ctx` names each spilled original after a wall-clock millisecond, so the handle, its
/// placeholder and its `ctx.jsonl` line differ between two runs of the same code.
fn masked(text: &str, ctx: &[u8]) -> String {
    let mut out = text.to_string();
    for (index, line) in String::from_utf8_lossy(ctx).lines().enumerate() {
        let Ok(entry) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let Some(handle) = entry.get("handle").and_then(Value::as_str) else {
            continue;
        };
        out = out.replace(handle, &format!("HANDLE{index}"));
    }
    out
}

/// Object key order is not behaviour: `serde_json/preserve_order` arrives through the daemon's
/// `pi-ai`, so a `-p proxy` build sorts keys and a `--workspace` build keeps them. Every value is
/// compared with its keys sorted, so neither build decides what the corpus calls a change.
fn canonical(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<String> = map.keys().cloned().collect();
            keys.sort();
            let mut sorted = serde_json::Map::new();
            for key in keys {
                let nested = map.get(&key).cloned().map(canonical).unwrap();
                sorted.insert(key, nested);
            }
            Value::Object(sorted)
        }
        Value::Array(items) => Value::Array(items.into_iter().map(canonical).collect()),
        other => other,
    }
}

fn canonical_text(text: &str) -> String {
    match serde_json::from_str::<Value>(text) {
        Ok(value) => serde_json::to_string(&canonical(value)).unwrap(),
        Err(_) => text.to_string(),
    }
}

/// A JSONL file as one canonical line per record.
fn canonical_lines(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .lines()
        .map(canonical_text)
        .collect::<Vec<_>>()
        .join("\n")
}

fn compare(case: Case, corpus: &PreparedCorpus) {
    let dir = fixture_dir(case);
    let request = serde_json::to_string(&corpus.request).unwrap();
    let expected_request = read(&dir.join("request.json"));
    let expected_ctx = read(&dir.join("ctx.jsonl"));
    assert_eq!(
        masked(&canonical_text(&request), &corpus.ctx),
        masked(
            &canonical_text(&String::from_utf8_lossy(&expected_request)),
            &expected_ctx
        ),
        "request body for {case:?}; rerun the capture test only if the change is intended"
    );
    assert_eq!(
        masked(&canonical_lines(&corpus.ctx), &corpus.ctx),
        masked(&canonical_lines(&expected_ctx), &expected_ctx),
        "ctx.jsonl for {case:?}"
    );
    assert_eq!(
        canonical_lines(&corpus.splices),
        canonical_lines(&read(&dir.join("splices.jsonl"))),
        "splices.jsonl for {case:?}"
    );
    assert_eq!(
        canonical_text(&String::from_utf8_lossy(&corpus.nudge)),
        canonical_text(&String::from_utf8_lossy(&read(&dir.join("nudge.json")))),
        "nudge.json for {case:?}"
    );
    if case.scenario == Scenario::FirstNudge {
        assert!(
            !corpus.nudge.is_empty(),
            "the first-nudge case must fire a nudge for {case:?}"
        );
    }
}

#[tokio::test]
#[ignore = "capture: rewrites the fixtures from the current code; run by hand"]
async fn capture_the_golden_corpus() {
    for case in cases() {
        let corpus = run(case).await;
        let dir = fixture_dir(case);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("request.json"),
            format!("{}\n", serde_json::to_string(&corpus.request).unwrap()),
        )
        .unwrap();
        std::fs::write(dir.join("splices.jsonl"), &corpus.splices).unwrap();
        std::fs::write(dir.join("ctx.jsonl"), &corpus.ctx).unwrap();
        std::fs::write(dir.join("nudge.json"), &corpus.nudge).unwrap();
    }
}

#[tokio::test]
async fn prepare_matches_the_captured_corpus() {
    for case in cases() {
        let corpus = run(case).await;
        compare(case, &corpus);
    }
}
