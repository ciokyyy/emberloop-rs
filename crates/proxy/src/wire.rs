use std::collections::{BTreeMap, HashMap, HashSet};

use prompts::PinnedPrompts;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::protect::is_system_item;
use crate::server::ProxyCall;
use crate::turnkeys;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WireKind {
    Google,
    OpenAiChat,
    Anthropic,
    OpenAiResponses,
}

impl WireKind {
    pub fn from_rest(rest: &str) -> Option<(Self, Option<String>)> {
        if rest.ends_with("/chat/completions") {
            return Some((Self::OpenAiChat, Some("openai/v1/chat/completions".into())));
        }
        if rest.ends_with("/responses") {
            return Some((Self::OpenAiResponses, Some("openai/v1/responses".into())));
        }
        if rest.ends_with("/messages") {
            return Some((Self::Anthropic, Some("anthropic/v1/messages".into())));
        }
        if let Some(model) = rest.strip_prefix("v1/models/") {
            return Some((Self::Google, Some(format!("google/v1beta/models/{model}"))));
        }
        if rest.contains(":streamGenerateContent") || rest.contains(":generateContent") {
            return Some((Self::Google, None));
        }
        None
    }
}

/// The system text of one request: pinned skill texts, the frozen catalog, then Global Rules, then Project Rules.
pub fn prompt_text(
    pins: &PinnedPrompts,
    catalog: &str,
    global_rules: &str,
    project_rules: &str,
) -> String {
    let ids = [
        prompts::POLICY,
        prompts::PONYTAIL,
        prompts::VOICE,
        prompts::SUPERPOWERS,
    ];
    let mut text = String::new();
    for id in ids {
        let Some(part) = pins.text(id).filter(|t| !t.trim().is_empty()) else {
            continue;
        };
        if !text.is_empty() {
            text.push_str("\n\n");
        }
        text.push_str(part);
    }
    append_prompt(&mut text, catalog.trim_end());
    append_prompt(&mut text, global_rules.trim());
    append_prompt(&mut text, project_rules.trim());
    text
}

fn append_prompt(text: &mut String, part: &str) {
    if part.is_empty() {
        return;
    }
    if !text.is_empty() {
        text.push_str("\n\n");
    }
    text.push_str(part);
}

pub fn inject_prompts_for_wire(
    wire: WireKind,
    request: &mut Value,
    pins: &PinnedPrompts,
    catalog: &str,
    global_rules: &str,
    project_rules: &str,
) {
    inject_text_for_wire(
        wire,
        request,
        &prompt_text(pins, catalog, global_rules, project_rules),
    );
}

pub fn inject_text_for_wire(wire: WireKind, request: &mut Value, text: &str) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    match wire {
        WireKind::Google => inject_google_prompt(request, text),
        WireKind::OpenAiChat => inject_chat_prompt(request, text),
        WireKind::Anthropic => inject_anthropic_prompt(request, text),
        WireKind::OpenAiResponses => inject_responses_prompt(request, text),
    }
}

fn inject_google_prompt(request: &mut Value, text: &str) {
    let part = json!({ "text": text });
    match request.get_mut("systemInstruction") {
        Some(Value::Object(instruction)) => match instruction.get_mut("parts") {
            Some(Value::Array(parts)) => parts.push(part),
            _ => {
                instruction.insert("parts".into(), json!([part]));
            }
        },
        _ => {
            request["systemInstruction"] = json!({ "parts": [part] });
        }
    }
}

fn inject_chat_prompt(request: &mut Value, text: &str) {
    let Some(messages) = request.get_mut("messages").and_then(Value::as_array_mut) else {
        request["messages"] = json!([{ "role": "system", "content": text }]);
        return;
    };
    if let Some(sys) = messages.iter_mut().find(|m| {
        matches!(
            m.get("role").and_then(Value::as_str),
            Some("system" | "developer")
        )
    }) {
        append_text_content(sys, text);
    } else {
        messages.insert(0, json!({ "role": "system", "content": text }));
    }
}

fn append_text_content(msg: &mut Value, text: &str) {
    match msg.get_mut("content") {
        Some(Value::String(existing)) => {
            if !existing.is_empty() {
                existing.push_str("\n\n");
            }
            existing.push_str(text);
        }
        Some(Value::Array(parts)) => {
            parts.push(json!({ "type": "text", "text": text }));
        }
        _ => {
            msg["content"] = json!(text);
        }
    }
}

/// Anthropic accepts at most this many `cache_control` breakpoints in one request.
const MAX_BREAKPOINTS: usize = 4;

fn breakpoints(value: &Value) -> usize {
    match value {
        Value::Object(map) => {
            usize::from(map.contains_key("cache_control"))
                + map.values().map(breakpoints).sum::<usize>()
        }
        Value::Array(items) => items.iter().map(breakpoints).sum(),
        _ => 0,
    }
}

/// The breakpoint a block appended after `last` takes over: a copy of `last`'s, only while the
/// request has room for one more. A proxy block never moves an existing breakpoint.
fn carried_breakpoint(request: &Value, last: Option<&Value>) -> Option<Value> {
    let cache = last?.get("cache_control")?;
    (breakpoints(request) < MAX_BREAKPOINTS).then(|| cache.clone())
}

fn inject_anthropic_prompt(request: &mut Value, text: &str) {
    let last_system = request
        .get("system")
        .and_then(Value::as_array)
        .and_then(|blocks| blocks.last());
    let carry = carried_breakpoint(request, last_system);
    match request.get_mut("system") {
        Some(Value::String(existing)) => {
            if !existing.is_empty() {
                existing.push_str("\n\n");
            }
            existing.push_str(text);
        }
        Some(Value::Array(blocks)) => {
            let mut block = json!({ "type": "text", "text": text });
            if let Some(cache) = carry {
                block["cache_control"] = cache;
            }
            blocks.push(block);
        }
        _ => {
            request["system"] = json!(text);
        }
    }
}

fn inject_responses_prompt(request: &mut Value, text: &str) {
    match request.get_mut("instructions") {
        Some(Value::String(existing)) => {
            if !existing.is_empty() {
                existing.push_str("\n\n");
            }
            existing.push_str(text);
        }
        _ => {
            request["instructions"] = json!(text);
        }
    }
}

pub fn inject_tools_for_wire(wire: WireKind, request: &mut Value, pins: &PinnedPrompts) {
    let specs = tool_specs(pins);
    match wire {
        WireKind::Google => inject_google_tools(request, &specs),
        WireKind::OpenAiChat => inject_chat_tools(request, &specs),
        WireKind::Anthropic => inject_anthropic_tools(request, &specs),
        WireKind::OpenAiResponses => inject_responses_tools(request, &specs),
    }
}

/// Remove only the edit declaration; reviewers still have shell and check tools.
pub fn remove_edit_tool(request: &mut Value) {
    remove_tools(request, is_edit_tool);
}

pub fn remove_write_tool(request: &mut Value) {
    remove_tools(request, is_write_tool);
}

/// Isolates a goldfish request: its system prompt becomes the persona plus the proxy policy, and
/// only the catalogue's `Role::Goldfish` tools stay declared. Every other name, built-in or not,
/// goes.
pub fn isolate_goldfish(wire: WireKind, request: &mut Value, pins: &PinnedPrompts, persona: &str) {
    remove_tools(request, outside_goldfish_allowlist);
    let mut text = persona.trim_end().to_string();
    if let Some(policy) = pins
        .text(prompts::POLICY_GOLDFISH)
        .filter(|t| !t.trim().is_empty())
    {
        text.push_str("\n\n");
        text.push_str(policy);
    }
    match wire {
        WireKind::Google => request["systemInstruction"] = json!({ "parts": [{ "text": text }] }),
        WireKind::OpenAiChat => {
            let messages = request.get_mut("messages").and_then(Value::as_array_mut);
            let mut system = vec![json!({ "role": "system", "content": text })];
            if let Some(messages) = messages {
                messages.retain(|m| {
                    !matches!(
                        m.get("role").and_then(Value::as_str),
                        Some("system" | "developer")
                    )
                });
                system.append(messages);
                *messages = system;
            } else {
                request["messages"] = json!(system);
            }
        }
        WireKind::Anthropic => request["system"] = json!(text),
        WireKind::OpenAiResponses => request["instructions"] = json!(text),
    }
}

fn outside_goldfish_allowlist(tool: &Value) -> bool {
    // A Google holder is judged by its declarations; `remove_tools` filters those itself.
    if tool.get("functionDeclarations").is_some() {
        return false;
    }
    // A goldfish declares only catalogue tools its role allows: `allows` alone would keep a
    // harness tool the catalogue does not know.
    !emberloop_core::toolset::get(tool_name(tool))
        .is_some_and(|entry| entry.allows(emberloop_core::toolset::Role::Goldfish))
}

fn remove_tools(request: &mut Value, matches_tool: fn(&Value) -> bool) {
    let Some(tools) = request.get_mut("tools").and_then(Value::as_array_mut) else {
        return;
    };
    for tool in tools.iter_mut() {
        if let Some(declarations) = tool
            .get_mut("functionDeclarations")
            .and_then(Value::as_array_mut)
        {
            declarations.retain(|declaration| !matches_tool(declaration));
        }
    }
    tools.retain(|tool| {
        !matches_tool(tool)
            && !tool
                .get("functionDeclarations")
                .and_then(Value::as_array)
                .is_some_and(Vec::is_empty)
    });
}

/// Bare tool name for filtering. Harnesses wrap MCP tools: `mcp__el__read` on most,
/// `mcp_el_read` on Antigravity; `el_` is a bare prefix.
fn strip_tool_prefix(name: &str) -> &str {
    let bare = name
        .strip_prefix("mcp__el__")
        .or_else(|| name.strip_prefix("mcp__el_"))
        .or_else(|| name.strip_prefix("mcp_el_"))
        .unwrap_or_else(|| name.rsplit("__").next().unwrap_or(name));
    bare.strip_prefix("el_").unwrap_or(bare)
}

fn tool_name(tool: &Value) -> &str {
    let name = tool
        .get("name")
        .or_else(|| tool.pointer("/function/name"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    strip_tool_prefix(name)
}

/// The names a request declares, in every wire shape, with the Google envelope unwrapped.
pub fn declared_tool_names(request: &Value) -> Vec<&str> {
    let body = request.get("request").unwrap_or(request);
    let mut names = Vec::new();
    let Some(tools) = body.get("tools").and_then(Value::as_array) else {
        return names;
    };
    for tool in tools {
        if let Some(list) = tool.get("functionDeclarations").and_then(Value::as_array) {
            names.extend(
                list.iter()
                    .filter_map(|declaration| declaration.get("name").and_then(Value::as_str)),
            );
            continue;
        }
        let name = tool
            .get("name")
            .or_else(|| tool.pointer("/function/name"))
            .and_then(Value::as_str);
        names.extend(name);
    }
    names
}

/// Bare name to declared wire name for this request's tools, per design D7. Only an unambiguous
/// bare name the harness did not declare itself, and no proxy tool, gets one.
pub fn tool_aliases(request: &Value) -> HashMap<String, String> {
    let declared = declared_tool_names(request);
    let known: HashSet<&str> = declared.iter().copied().collect();
    let mut candidates: HashMap<&str, Option<&str>> = HashMap::new();
    for full in declared.iter().copied() {
        let bare = strip_tool_prefix(full);
        if bare == full || known.contains(bare) || emberloop_core::toolset::is_proxy(bare) {
            continue;
        }
        match candidates.get_mut(bare) {
            None => {
                candidates.insert(bare, Some(full));
            }
            Some(current) if current.is_some_and(|name| name != full) => *current = None,
            Some(_) => {}
        }
    }
    candidates
        .into_iter()
        .filter_map(|(bare, full)| Some((bare.to_string(), full?.to_string())))
        .collect()
}

fn rewrite_name(item: &mut Value, f: &mut impl FnMut(&mut String)) {
    if let Some(Value::String(name)) = item.get_mut("name") {
        f(name);
    }
}

fn visit_google_candidates(value: &mut Value, f: &mut impl FnMut(&mut String)) {
    let candidates = match value {
        Value::Array(list) => list.as_mut_slice(),
        _ => {
            let Some(list) = value.get_mut("candidates").and_then(Value::as_array_mut) else {
                return;
            };
            list.as_mut_slice()
        }
    };
    for candidate in candidates {
        let parts = candidate
            .get_mut("content")
            .and_then(|content| content.get_mut("parts"))
            .and_then(Value::as_array_mut);
        for part in parts.into_iter().flatten() {
            if let Some(call) = part.get_mut("functionCall") {
                rewrite_name(call, f);
            }
        }
    }
}

fn visit_responses_item(item: &mut Value, f: &mut impl FnMut(&mut String)) {
    if item.get("type").and_then(Value::as_str) == Some("function_call") {
        rewrite_name(item, f);
    }
}

/// Every emitted tool name in one response, whichever wire carried it.
fn visit_response_tool_names(wire: WireKind, payload: &mut Value, mut f: impl FnMut(&mut String)) {
    match wire {
        WireKind::Anthropic => {
            if let Some(block) = payload.get_mut("content_block") {
                if block.get("type").and_then(Value::as_str) == Some("tool_use") {
                    rewrite_name(block, &mut f);
                }
            }
            let blocks = payload.get_mut("content").and_then(Value::as_array_mut);
            for block in blocks.into_iter().flatten() {
                if block.get("type").and_then(Value::as_str) == Some("tool_use") {
                    rewrite_name(block, &mut f);
                }
            }
        }
        WireKind::OpenAiChat => {
            let choices = payload.get_mut("choices").and_then(Value::as_array_mut);
            for choice in choices.into_iter().flatten() {
                for key in ["message", "delta"] {
                    let calls = choice
                        .get_mut(key)
                        .and_then(|message| message.get_mut("tool_calls"))
                        .and_then(Value::as_array_mut);
                    for call in calls.into_iter().flatten() {
                        if let Some(function) = call.get_mut("function") {
                            rewrite_name(function, &mut f);
                        }
                    }
                }
            }
        }
        WireKind::OpenAiResponses => {
            if let Some(item) = payload.get_mut("item") {
                visit_responses_item(item, &mut f);
            }
            let output = payload.get_mut("output").and_then(Value::as_array_mut);
            for item in output.into_iter().flatten() {
                visit_responses_item(item, &mut f);
            }
            let output = payload
                .get_mut("response")
                .and_then(|response| response.get_mut("output"))
                .and_then(Value::as_array_mut);
            for item in output.into_iter().flatten() {
                visit_responses_item(item, &mut f);
            }
        }
        WireKind::Google => {
            if let Some(candidates) = payload.get_mut("candidates") {
                visit_google_candidates(candidates, &mut f);
            }
            if let Some(response) = payload.get_mut("response") {
                visit_google_candidates(response, &mut f);
            }
        }
    }
}

/// Log every emitted name the request never declared, no alias rewrote and no proxy tool owns.
pub fn note_unknown_tool_names(
    wire: WireKind,
    payload: &mut Value,
    declared: &HashSet<String>,
    aliases: &HashMap<String, String>,
) {
    visit_response_tool_names(wire, payload, |name| {
        if declared.contains(name.as_str())
            || aliases.contains_key(name.as_str())
            || emberloop_core::toolset::is_proxy(name)
        {
            return;
        }
        tracing::debug!(tool = %name, ?wire, "proxy forwarded a tool name the request never declared");
    });
}

/// Rewrite every emitted tool name through `aliases`; true when one changed.
pub fn rewrite_response_tool_names(
    wire: WireKind,
    payload: &mut Value,
    aliases: &HashMap<String, String>,
) -> bool {
    let mut changed = false;
    visit_response_tool_names(wire, payload, |name| {
        let Some(declared) = aliases.get(name.as_str()) else {
            return;
        };
        tracing::debug!(bare = %name, declared = %declared, ?wire, "proxy normalized a bare tool name");
        *name = declared.clone();
        changed = true;
    });
    changed
}

fn is_edit_tool(tool: &Value) -> bool {
    matches!(tool_name(tool), "edit" | "Edit")
}

fn is_write_tool(tool: &Value) -> bool {
    matches!(tool_name(tool), "write" | "Write")
}

struct ToolSpec {
    name: &'static str,
    description: String,
    schema: &'static Value,
}

fn tool_specs(pins: &PinnedPrompts) -> Vec<ToolSpec> {
    emberloop_core::toolset::proxy()
        .filter_map(|entry| {
            Some(ToolSpec {
                name: entry.name,
                description: pins.text(entry.prompt).unwrap_or("").to_string(),
                schema: emberloop_core::toolset::schema_json(entry.name)?,
            })
        })
        .collect()
}

/// The Google dialect spells every JSON Schema type in capitals; nothing else changes.
fn google_schema(schema: &Value) -> Value {
    match schema {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, value)| {
                    let rendered = match (key.as_str(), value) {
                        ("type", Value::String(name)) => Value::String(name.to_uppercase()),
                        _ => google_schema(value),
                    };
                    (key.clone(), rendered)
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(google_schema).collect()),
        other => other.clone(),
    }
}

fn inject_google_tools(request: &mut Value, specs: &[ToolSpec]) {
    let declarations: Vec<Value> = specs
        .iter()
        .map(|s| {
            json!({
                "name": s.name,
                "description": s.description,
                "parameters": google_schema(s.schema),
            })
        })
        .collect();
    let Some(tools) = request.get_mut("tools") else {
        request["tools"] = json!([{ "functionDeclarations": declarations }]);
        return;
    };
    let Some(tools) = tools.as_array_mut() else {
        return;
    };
    if let Some(holder) = tools
        .iter_mut()
        .find(|tool| tool.get("functionDeclarations").is_some())
    {
        if let Some(arr) = holder
            .get_mut("functionDeclarations")
            .and_then(Value::as_array_mut)
        {
            push_missing_by_name(arr, declarations, |v| v.get("name")?.as_str());
        }
        return;
    }
    if tools.iter().all(|tool| tool.get("name").is_some()) {
        push_missing_by_name(tools, declarations, |v| v.get("name")?.as_str());
        return;
    }
    tools.push(json!({ "functionDeclarations": declarations }));
}

fn inject_chat_tools(request: &mut Value, specs: &[ToolSpec]) {
    let items: Vec<Value> = specs
        .iter()
        .map(|s| {
            json!({
                "type": "function",
                "function": {
                    "name": s.name,
                    "description": s.description,
                    "parameters": s.schema
                }
            })
        })
        .collect();
    ensure_tool_array(request, items, |v| v.get("function")?.get("name")?.as_str());
}

fn inject_anthropic_tools(request: &mut Value, specs: &[ToolSpec]) {
    let mut items: Vec<Value> = specs
        .iter()
        .map(|s| {
            json!({
                "name": s.name,
                "description": s.description,
                "input_schema": s.schema
            })
        })
        .collect();
    let last_tool = request
        .get("tools")
        .and_then(Value::as_array)
        .and_then(|tools| tools.last());
    let carry = carried_breakpoint(request, last_tool);
    if let (Some(cache), Some(last)) = (carry, items.last_mut()) {
        last["cache_control"] = cache;
    }
    ensure_tool_array(request, items, |v| v.get("name")?.as_str());
}

fn inject_responses_tools(request: &mut Value, specs: &[ToolSpec]) {
    let items: Vec<Value> = specs
        .iter()
        .map(|s| {
            json!({
                "type": "function",
                "name": s.name,
                "description": s.description,
                "parameters": s.schema
            })
        })
        .collect();
    ensure_tool_array(request, items, |v| v.get("name")?.as_str());
}

fn ensure_tool_array<F>(request: &mut Value, items: Vec<Value>, get_name: F)
where
    F: Fn(&Value) -> Option<&str>,
{
    let Some(tools) = request.get_mut("tools").and_then(Value::as_array_mut) else {
        request["tools"] = Value::Array(items);
        return;
    };
    push_missing_by_name(tools, items, get_name);
}

fn push_missing_by_name<F>(existing: &mut Vec<Value>, items: Vec<Value>, get_name: F)
where
    F: Fn(&Value) -> Option<&str>,
{
    for item in items {
        let Some(name) = get_name(&item) else {
            continue;
        };
        if !existing.iter().any(|t| get_name(t) == Some(name)) {
            existing.push(item);
        }
    }
}

fn items_key(wire: WireKind) -> &'static str {
    match wire {
        WireKind::Google => "contents",
        WireKind::OpenAiChat | WireKind::Anthropic => "messages",
        WireKind::OpenAiResponses => "input",
    }
}

/// The conversation turns, without system and developer items: those are protected and never
/// fold, so they are not turns at all. `write_core_contents` writes them back.
///
/// Every wire's turns pass `turnkeys::files_tool_results_under_user` on the way out, so a tool
/// result is a user turn here before it is stored, folded, carried or written to another wire.
pub fn extract_core_contents(wire: WireKind, request: &Value) -> Option<Vec<Value>> {
    let mut turns = match wire {
        WireKind::Google => request
            .get("contents")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter(|item| !is_system_item(item))
                    .cloned()
                    .collect()
            })?,
        WireKind::OpenAiChat => chat_to_core(request.get("messages")?.as_array()?)?,
        WireKind::Anthropic => anthropic_to_core(request.get("messages")?.as_array()?)?,
        WireKind::OpenAiResponses => responses_to_core(request.get("input")?.as_array()?)?,
    };
    turnkeys::files_tool_results_under_user(&mut turns);
    Some(turns)
}

/// Writes the turns back in the wire's shape. The request's system and developer items come first,
/// in their original order and byte for byte, so no write can drop or fold them.
pub fn write_core_contents(wire: WireKind, request: &mut Value, contents: &[Value]) {
    let shaped;
    let contents: &[Value] = if matches!(wire, WireKind::Google) {
        shaped = google_turns(contents);
        &shaped
    } else {
        contents
    };
    // Only a turn carrying the nudge mark needs a copy; the common request is written from the
    // caller's slice as it is.
    let owned;
    let contents: &[Value] = if contents.iter().any(turnkeys::is_transient) {
        owned = contents.iter().cloned().map(unmarked).collect::<Vec<_>>();
        &owned
    } else {
        contents
    };
    let key = items_key(wire);
    let mut out: Vec<Value> = request
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter(|item| is_system_item(item))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    out.extend(match wire {
        WireKind::Google => contents.to_vec(),
        WireKind::OpenAiChat => core_to_chat(contents),
        WireKind::Anthropic => core_to_anthropic(contents),
        WireKind::OpenAiResponses => core_to_responses(contents),
    });
    request[key] = Value::Array(out);
}

/// Shapes turns for Gemini's prompt cache; both rules are measured on `v1internal`.
/// - A summary right after a user turn gets a model "OK" between them. Adjacent user turns merge,
///   which rewrites turn 0 and misses even the system-and-tools cache (0% instead of ~33%).
/// - A nudge rides as a trailing part of the user turn before it, after any tool result. As its
///   own user turn it dropped the hit rate from 94% to 19%. A part before the result would sit
///   ahead of the cached prefix once stripped.
fn google_turns(contents: &[Value]) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::with_capacity(contents.len());
    for turn in contents {
        let after_user = out.last().is_some_and(|last| last["role"] == "user");
        if after_user && turnkeys::is_transient(turn) {
            let parts = turn["parts"].as_array().cloned().unwrap_or_default();
            if let Some(Value::Array(last)) = out.last_mut().map(|last| &mut last["parts"]) {
                last.extend(parts);
                continue;
            }
        }
        if after_user && crate::compressor::is_summary_turn(turn) {
            out.push(json!({"role": "model", "parts": [{"text": "OK"}]}));
        }
        out.push(turn.clone());
    }
    out
}

/// Drops the proxy's own turn marks; upstream must not see them.
fn unmarked(mut turn: Value) -> Value {
    turnkeys::strip_transient(&mut turn);
    turn
}

fn chat_to_core(messages: &[Value]) -> Option<Vec<Value>> {
    let mut turns = Vec::new();
    for msg in messages {
        if is_system_item(msg) {
            continue;
        }
        let role = msg.get("role").and_then(Value::as_str).unwrap_or("user");
        let core_role = if role == "assistant" { "model" } else { "user" };
        let parts = chat_msg_parts(msg, role);
        turns.push(json!({
            "role": core_role,
            "parts": parts,
            (turnkeys::RAW): msg
        }));
    }
    Some(turns)
}

fn chat_msg_parts(msg: &Value, role: &str) -> Vec<Value> {
    let mut parts = Vec::new();
    if role == "tool" {
        let id = msg
            .get("tool_call_id")
            .and_then(Value::as_str)
            .unwrap_or("");
        let text = content_as_string(msg.get("content"));
        parts.push(json!({
            "functionResponse": {
                "id": id,
                "name": msg.get("name").and_then(Value::as_str).unwrap_or("tool"),
                "response": { "result": text }
            }
        }));
        return parts;
    }
    let text = content_as_string(msg.get("content"));
    if !text.is_empty() {
        parts.push(json!({ "text": text }));
    }
    if let Some(calls) = msg.get("tool_calls").and_then(Value::as_array) {
        for call in calls {
            let id = call.get("id").and_then(Value::as_str).unwrap_or("call_1");
            let func = call.get("function").unwrap_or(call);
            let name = func.get("name").and_then(Value::as_str).unwrap_or("");
            let args = parse_args_field(func.get("arguments"));
            parts.push(json!({
                "functionCall": { "id": id, "name": name, "args": args }
            }));
        }
    }
    parts
}

fn core_to_chat(contents: &[Value]) -> Vec<Value> {
    let mut out = Vec::new();
    for turn in contents {
        // A turn read from this wire is replayed byte for byte, role included: the `_raw` copy
        // outranks the core role below, so a turn built for another wire would be written here in
        // that wire's shape. Only same-wire turns and stored originals carry `_raw`.
        if let Some(raw) = turn.get(turnkeys::RAW) {
            out.push(raw.clone());
            continue;
        }
        let role = turn.get("role").and_then(Value::as_str).unwrap_or("user");
        let Some(parts) = turn.get("parts").and_then(Value::as_array) else {
            continue;
        };
        if role == "model" {
            out.push(core_model_to_chat(parts));
        } else {
            out.extend(core_user_to_chat(parts));
        }
    }
    out
}

fn core_model_to_chat(parts: &[Value]) -> Value {
    let mut texts = Vec::new();
    let mut calls = Vec::new();
    for part in parts {
        if let Some(t) = part.get("text").and_then(Value::as_str) {
            texts.push(t);
        }
        if let Some(fc) = part.get("functionCall") {
            let id = fc.get("id").and_then(Value::as_str).unwrap_or("call_1");
            let name = fc.get("name").and_then(Value::as_str).unwrap_or("");
            let args = serde_json::to_string(fc.get("args").unwrap_or(&json!({})))
                .unwrap_or_else(|_| "{}".into());
            calls.push(json!({
                "id": id,
                "type": "function",
                "function": { "name": name, "arguments": args }
            }));
        }
    }
    let mut msg = json!({ "role": "assistant" });
    if !texts.is_empty() {
        msg["content"] = json!(texts.join("\n"));
    }
    if !calls.is_empty() {
        msg["tool_calls"] = Value::Array(calls);
    }
    msg
}

fn core_user_to_chat(parts: &[Value]) -> Vec<Value> {
    let mut out = Vec::new();
    let mut texts = Vec::new();
    let mut images = Vec::new();
    for part in parts {
        if let Some(fr) = part.get("functionResponse") {
            let id = fr.get("id").and_then(Value::as_str).unwrap_or("call_1");
            let content = response_text(fr);
            out.push(json!({
                "role": "tool",
                "tool_call_id": id,
                "content": content
            }));
        } else if let Some((mime, data)) = inline_image(part) {
            images.push(json!({ "type": "image_url", "image_url": { "url": format!("data:{mime};base64,{data}") } }));
        } else if let Some(t) = part.get("text").and_then(Value::as_str) {
            texts.push(t);
        }
    }
    if !images.is_empty() {
        // Text-only turns keep the joined string form; a turn with images needs the part array.
        let mut content: Vec<Value> = texts
            .iter()
            .map(|t| json!({ "type": "text", "text": t }))
            .collect();
        content.extend(images);
        out.push(json!({ "role": "user", "content": content }));
    } else if !texts.is_empty() {
        out.push(json!({
            "role": "user",
            "content": texts.join("\n\n")
        }));
    }
    out
}

fn inline_image(part: &Value) -> Option<(&str, &str)> {
    let image = part.get("inlineData")?;
    Some((
        image.get("mimeType")?.as_str()?,
        image.get("data")?.as_str()?,
    ))
}

fn anthropic_to_core(messages: &[Value]) -> Option<Vec<Value>> {
    let mut turns = Vec::new();
    // A tool result names no tool on the wire; it takes the name of the call it answers.
    let mut call_names = HashMap::new();
    for msg in messages {
        if is_system_item(msg) {
            continue;
        }
        let role = msg.get("role").and_then(Value::as_str).unwrap_or("user");
        let core_role = if role == "assistant" { "model" } else { "user" };
        let parts = anthropic_msg_parts(msg, &mut call_names);
        turns.push(json!({
            "role": core_role,
            "parts": parts,
            (turnkeys::RAW): msg
        }));
    }
    Some(turns)
}

fn anthropic_msg_parts(msg: &Value, call_names: &mut HashMap<String, String>) -> Vec<Value> {
    let mut parts = Vec::new();
    match msg.get("content") {
        Some(Value::String(text)) => {
            parts.push(json!({ "text": text }));
        }
        Some(Value::Array(blocks)) => {
            for block in blocks {
                match block.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        if let Some(t) = block.get("text").and_then(Value::as_str) {
                            parts.push(json!({ "text": t }));
                        }
                    }
                    Some("tool_use") => {
                        let id = block.get("id").and_then(Value::as_str).unwrap_or("toolu_1");
                        let name = block.get("name").and_then(Value::as_str).unwrap_or("");
                        call_names.insert(id.to_string(), name.to_string());
                        let input = block.get("input").cloned().unwrap_or_else(|| json!({}));
                        parts.push(json!({
                            "functionCall": { "id": id, "name": name, "args": input }
                        }));
                    }
                    Some("tool_result") => {
                        let id = block
                            .get("tool_use_id")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let name = call_names.get(id).map_or("tool", String::as_str);
                        let text = content_as_string(block.get("content"));
                        parts.push(json!({
                            "functionResponse": {
                                "id": id,
                                "name": name,
                                "response": { "result": text }
                            }
                        }));
                    }
                    _ => parts.push(opaque_part(block)),
                }
            }
        }
        _ => {}
    }
    parts
}

/// The content blocks of one Anthropic response in stream order, as the model sent them. A stream
/// is folded event by event: deltas append to their block (thinking, signature, text), and a
/// tool_use's streamed JSON is parsed when its block stops.
#[derive(Debug, Default)]
pub struct AnthropicBlocks {
    blocks: BTreeMap<u64, Value>,
    partial_json: BTreeMap<u64, String>,
}

impl AnthropicBlocks {
    pub fn observe(&mut self, event: &Value) {
        let index = event.get("index").and_then(Value::as_u64).unwrap_or(0);
        match event.get("type").and_then(Value::as_str) {
            Some("message_start") => *self = Self::default(),
            Some("content_block_start") => {
                if let Some(block) = event.get("content_block") {
                    self.blocks.insert(index, block.clone());
                }
            }
            Some("content_block_delta") => self.apply_delta(index, event.get("delta")),
            Some("content_block_stop") => self.close(index),
            _ => {}
        }
    }

    fn apply_delta(&mut self, index: u64, delta: Option<&Value>) {
        let Some(delta) = delta else {
            return;
        };
        let (field, fragment) = match delta.get("type").and_then(Value::as_str) {
            Some("input_json_delta") => {
                if let Some(text) = delta.get("partial_json").and_then(Value::as_str) {
                    self.partial_json.entry(index).or_default().push_str(text);
                }
                return;
            }
            Some("text_delta") => ("text", delta.get("text")),
            Some("thinking_delta") => ("thinking", delta.get("thinking")),
            Some("signature_delta") => ("signature", delta.get("signature")),
            _ => return,
        };
        let (Some(fragment), Some(map)) = (
            fragment.and_then(Value::as_str),
            self.blocks.get_mut(&index).and_then(Value::as_object_mut),
        ) else {
            return;
        };
        let slot = map
            .entry(field)
            .or_insert_with(|| Value::String(String::new()));
        if let Value::String(text) = slot {
            text.push_str(fragment);
        }
    }

    fn close(&mut self, index: u64) {
        let Some(json) = self.partial_json.remove(&index) else {
            return;
        };
        let input = serde_json::from_str(&json).unwrap_or_else(|_| json!({}));
        if let Some(map) = self.blocks.get_mut(&index).and_then(Value::as_object_mut) {
            map.insert("input".to_string(), input);
        }
    }

    pub fn content(&self) -> Vec<Value> {
        self.blocks.values().cloned().collect()
    }
}

/// The model turn an Anthropic proxy round adds. The response's blocks are kept as the turn's raw
/// message, so upstream receives them as the model sent them (thinking signatures included); a
/// harness call is left out, and a proxy call the blocks miss is added as its tool_use.
pub fn anthropic_model_turn(blocks: &[Value], calls: &[&ProxyCall]) -> Value {
    let mut content: Vec<Value> = blocks
        .iter()
        .filter(|block| !is_harness_call(block))
        .cloned()
        .collect();
    for call in calls {
        let present = content
            .iter()
            .any(|block| block.get("id").and_then(Value::as_str) == Some(call.id.as_str()));
        if !present {
            content.push(json!({
                "type": "tool_use",
                "id": call.id,
                "name": call.name,
                "input": call.args
            }));
        }
    }
    let message = json!({ "role": "assistant", "content": content });
    json!({
        "role": "model",
        "parts": anthropic_msg_parts(&message, &mut HashMap::new()),
        (turnkeys::RAW): message
    })
}

fn is_harness_call(block: &Value) -> bool {
    block.get("type").and_then(Value::as_str) == Some("tool_use")
        && block
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(|name| !emberloop_core::toolset::is_proxy(name))
}

/// Identity of a block the proxy does not model (thinking, images, unknown types): a digest of
/// the block without its breakpoint, so two turns differing only in such content are different
/// turns, while the breakpoint moving between resends is not.
fn opaque_part(block: &Value) -> Value {
    let mut block = block.clone();
    if let Some(map) = block.as_object_mut() {
        map.remove("cache_control");
    }
    let digest = Sha256::digest(block.to_string().as_bytes());
    json!({
        "opaque": {
            "type": block.get("type").and_then(Value::as_str).unwrap_or(""),
            "digest": hex::encode(digest)
        }
    })
}

fn core_to_anthropic(contents: &[Value]) -> Vec<Value> {
    let mut out = Vec::new();
    for turn in contents {
        // A turn read from this wire is replayed byte for byte, role included: the `_raw` copy
        // outranks the core role below, so a turn built for another wire would be written here in
        // that wire's shape — a `tool_result` under `assistant` is the 400 this rule prevents.
        // Only same-wire turns and stored originals carry `_raw`.
        if let Some(raw) = turn.get(turnkeys::RAW) {
            out.push(raw.clone());
            continue;
        }
        let role = turn.get("role").and_then(Value::as_str).unwrap_or("user");
        let anth_role = if role == "model" { "assistant" } else { "user" };
        let Some(parts) = turn.get("parts").and_then(Value::as_array) else {
            continue;
        };
        let mut blocks = Vec::new();
        for part in parts {
            if let Some((mime, data)) = inline_image(part) {
                blocks.push(json!({ "type": "image", "source": { "type": "base64", "media_type": mime, "data": data } }));
            } else if let Some(t) = part.get("text").and_then(Value::as_str) {
                blocks.push(json!({ "type": "text", "text": t }));
            } else if let Some(fc) = part.get("functionCall") {
                blocks.push(json!({
                    "type": "tool_use",
                    "id": fc.get("id").and_then(Value::as_str).unwrap_or("toolu_1"),
                    "name": fc.get("name").and_then(Value::as_str).unwrap_or(""),
                    "input": fc.get("args").cloned().unwrap_or_else(|| json!({}))
                }));
            } else if let Some(fr) = part.get("functionResponse") {
                blocks.push(json!({
                    "type": "tool_result",
                    "tool_use_id": fr.get("id").and_then(Value::as_str).unwrap_or("toolu_1"),
                    "content": response_text(fr)
                }));
            }
        }
        if !blocks.is_empty() {
            out.push(json!({ "role": anth_role, "content": blocks }));
        }
    }
    out
}

fn responses_to_core(items: &[Value]) -> Option<Vec<Value>> {
    let mut turns = Vec::new();
    for item in items {
        if is_system_item(item) {
            continue;
        }
        let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");
        if item_type == "function_call" {
            let id = item
                .get("call_id")
                .or_else(|| item.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("call_1");
            let name = item.get("name").and_then(Value::as_str).unwrap_or("");
            let args = parse_args_field(item.get("arguments"));
            turns.push(json!({
                "role": "model",
                "parts": [{ "functionCall": { "id": id, "name": name, "args": args } }],
                (turnkeys::RAW): item
            }));
        } else if item_type == "function_call_output" {
            let id = item
                .get("call_id")
                .and_then(Value::as_str)
                .unwrap_or("call_1");
            let output = content_as_string(item.get("output"));
            turns.push(json!({
                "role": "user",
                "parts": [{
                    "functionResponse": {
                        "id": id,
                        "name": "tool",
                        "response": { "result": output }
                    }
                }],
                (turnkeys::RAW): item
            }));
        } else {
            let role = item.get("role").and_then(Value::as_str).unwrap_or("user");
            let core_role = if role == "assistant" { "model" } else { "user" };
            let text = content_as_string(item.get("content"));
            turns.push(json!({
                "role": core_role,
                "parts": [{ "text": text }],
                (turnkeys::RAW): item
            }));
        }
    }
    Some(turns)
}

fn core_to_responses(contents: &[Value]) -> Vec<Value> {
    let mut out = Vec::new();
    for turn in contents {
        // A turn read from this wire is replayed byte for byte, role included: the `_raw` copy
        // outranks the core role below, so a turn built for another wire would be written here in
        // that wire's shape. Only same-wire turns and stored originals carry `_raw`.
        if let Some(raw) = turn.get(turnkeys::RAW) {
            out.push(raw.clone());
            continue;
        }
        let role = turn.get("role").and_then(Value::as_str).unwrap_or("user");
        let resp_role = if role == "model" { "assistant" } else { "user" };
        let Some(parts) = turn.get("parts").and_then(Value::as_array) else {
            continue;
        };
        for part in parts {
            if let Some((mime, data)) = inline_image(part) {
                let url = format!("data:{mime};base64,{data}");
                out.push(json!({ "role": resp_role, "content": [{ "type": "input_image", "image_url": url }] }));
            } else if let Some(t) = part.get("text").and_then(Value::as_str) {
                out.push(json!({ "role": resp_role, "content": t }));
            } else if let Some(fc) = part.get("functionCall") {
                let args = serde_json::to_string(fc.get("args").unwrap_or(&json!({})))
                    .unwrap_or_else(|_| "{}".into());
                out.push(json!({
                    "type": "function_call",
                    "call_id": fc.get("id").and_then(Value::as_str).unwrap_or("call_1"),
                    "name": fc.get("name").and_then(Value::as_str).unwrap_or(""),
                    "arguments": args
                }));
            } else if let Some(fr) = part.get("functionResponse") {
                out.push(json!({
                    "type": "function_call_output",
                    "call_id": fr.get("id").and_then(Value::as_str).unwrap_or("call_1"),
                    "output": response_text(fr)
                }));
            }
        }
    }
    out
}

pub fn extract_proxy_call_from_payload(payload: &Value) -> Option<ProxyCall> {
    if let Some(call) = anthropic_call_in(payload) {
        return Some(call);
    }
    if let Some(call) = chat_call_in(payload) {
        return Some(call);
    }
    if let Some(call) = responses_call_in(payload) {
        return Some(call);
    }
    None
}

fn anthropic_call_in(payload: &Value) -> Option<ProxyCall> {
    let content = payload.get("content")?.as_array()?;
    for block in content {
        if block.get("type").and_then(Value::as_str) != Some("tool_use") {
            continue;
        }
        let name = block
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !emberloop_core::toolset::is_proxy(name) {
            continue;
        }
        let id = block
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("toolu_1")
            .to_string();
        let args = block.get("input").cloned().unwrap_or_else(|| json!({}));
        let part = json!({ "functionCall": { "id": id, "name": name, "args": args } });
        return Some(ProxyCall {
            name: name.to_string(),
            id,
            part,
            args,
        });
    }
    None
}

fn chat_call_in(payload: &Value) -> Option<ProxyCall> {
    let choices = payload.get("choices")?.as_array()?;
    for choice in choices {
        let msg = choice.get("message").or_else(|| choice.get("delta"))?;
        let calls = msg.get("tool_calls")?.as_array()?;
        for call in calls {
            let func = call.get("function").unwrap_or(call);
            let name = func.get("name").and_then(Value::as_str).unwrap_or_default();
            if !emberloop_core::toolset::is_proxy(name) {
                continue;
            }
            let id = call
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("call_1")
                .to_string();
            let args = parse_args_field(func.get("arguments"));
            let part = json!({ "functionCall": { "id": id, "name": name, "args": args } });
            return Some(ProxyCall {
                name: name.to_string(),
                id,
                part,
                args,
            });
        }
    }
    None
}

fn responses_call_in(payload: &Value) -> Option<ProxyCall> {
    let output = payload
        .get("response")
        .and_then(|r| r.get("output"))
        .or_else(|| payload.get("output"))?
        .as_array()?;
    for item in output {
        if item.get("type").and_then(Value::as_str) != Some("function_call") {
            continue;
        }
        let name = item.get("name").and_then(Value::as_str).unwrap_or_default();
        if !emberloop_core::toolset::is_proxy(name) {
            continue;
        }
        let id = item
            .get("call_id")
            .or_else(|| item.get("id"))
            .and_then(Value::as_str)
            .unwrap_or("call_1")
            .to_string();
        let args = parse_args_field(item.get("arguments"));
        let part = json!({ "functionCall": { "id": id, "name": name, "args": args } });
        return Some(ProxyCall {
            name: name.to_string(),
            id,
            part,
            args,
        });
    }
    None
}

fn content_as_string(val: Option<&Value>) -> String {
    match val {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|b| {
                b.get("text")
                    .or_else(|| b.get("content"))
                    .and_then(Value::as_str)
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Some(other) if !other.is_null() => other.to_string(),
        _ => String::new(),
    }
}

pub(crate) fn parse_args_field(val: Option<&Value>) -> Value {
    match val {
        Some(Value::String(s)) => serde_json::from_str(s).unwrap_or_else(|_| json!({})),
        Some(v) if v.is_object() => v.clone(),
        _ => json!({}),
    }
}

pub(crate) fn response_text(fr: &Value) -> String {
    fr.get("response")
        .map(|r| {
            let res = r.get("result").and_then(Value::as_str).unwrap_or("");
            if let Some(splice) = r.get("splice").and_then(Value::as_str) {
                format!("{res}\n[{splice}]")
            } else {
                res.to_string()
            }
        })
        .unwrap_or_default()
}

/// Rewrites a raw tool result's text where its own wire keeps it: `output` on a Responses
/// `function_call_output`, a `tool_result` block on an Anthropic message, `content` on a chat
/// message. Adding `content` to a Responses item makes the backend reject the whole request.
pub(crate) fn set_raw_result_text(raw: &mut Value, id: &str, text: &str) {
    let Some(map) = raw.as_object_mut() else {
        return;
    };
    match map.get("type").and_then(Value::as_str) {
        Some("function_call_output") => {
            // An image-carrying output is a parts array; the core text carries the placeholder.
            if let Some(slot) = map.get_mut("output").filter(|output| output.is_string()) {
                *slot = json!(text);
            }
        }
        _ => {
            if map.get("tool_call_id").and_then(Value::as_str) == Some(id) {
                map.insert("content".into(), json!(text));
                return;
            }
            let Some(blocks) = map.get_mut("content").and_then(Value::as_array_mut) else {
                return;
            };
            for block in blocks {
                if block.get("type").and_then(Value::as_str) != Some("tool_result") {
                    continue;
                }
                if block.get("tool_use_id").and_then(Value::as_str) == Some(id) {
                    block["content"] = json!(text);
                }
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use prompts::{PromptStore, PromptVars};

    #[test]
    fn steer_images_reach_every_wire_as_image_parts() {
        let turn = json!({"role": "user", "parts": [
            {"text": "look"},
            {"inlineData": {"mimeType": "image/png", "data": "AAAA"}}
        ]});
        let contents = vec![turn];

        let mut chat = json!({"messages": []});
        write_core_contents(WireKind::OpenAiChat, &mut chat, &contents);
        assert_eq!(
            chat["messages"][0]["content"][1]["image_url"]["url"],
            "data:image/png;base64,AAAA"
        );

        let mut anthropic = json!({"messages": []});
        write_core_contents(WireKind::Anthropic, &mut anthropic, &contents);
        assert_eq!(
            anthropic["messages"][0]["content"][1]["source"]["data"],
            "AAAA"
        );

        let mut responses = json!({"input": []});
        write_core_contents(WireKind::OpenAiResponses, &mut responses, &contents);
        assert_eq!(
            responses["input"][1]["content"][0]["image_url"],
            "data:image/png;base64,AAAA"
        );
    }

    #[test]
    fn write_borrows_the_turns_and_strips_only_the_nudge_mark() {
        let nudge = turnkeys::nudge_turn("keep the budget");
        let contents = vec![
            json!({"role": "user", "parts": [{"text": "a"}]}),
            nudge.clone(),
        ];

        let mut chat = json!({"messages": []});
        write_core_contents(WireKind::OpenAiChat, &mut chat, &contents);
        assert_eq!(chat["messages"][0]["content"], "a");
        assert_eq!(chat["messages"][1]["content"], "keep the budget");
        assert!(!chat.to_string().contains(turnkeys::NUDGE));

        let mut google = json!({"contents": []});
        write_core_contents(WireKind::Google, &mut google, &contents);
        assert_eq!(google["contents"][0]["parts"][1]["text"], "keep the budget");
        assert!(!google.to_string().contains(turnkeys::NUDGE));

        assert_eq!(contents[1], nudge, "the caller's turns keep their mark");
    }

    #[test]
    fn text_only_chat_turns_keep_the_string_form() {
        let turn = json!({"role": "user", "parts": [{"text": "a"}, {"text": "b"}]});
        let mut chat = json!({"messages": []});
        write_core_contents(WireKind::OpenAiChat, &mut chat, &[turn]);
        assert_eq!(chat["messages"][0]["content"], "a\n\nb");
    }

    #[test]
    fn the_catalog_follows_the_pinned_prompts_without_a_graph_skill() {
        let dir = tempfile::tempdir().unwrap();
        let pins =
            PinnedPrompts::pin(&PromptStore::new(dir.path()), &PromptVars::default()).unwrap();
        let text = prompt_text(&pins, "", "", "");
        assert!(!text.contains("Codebase memory"));
        assert!(prompt_text(&pins, "- a: b", "", "").ends_with("\n\n- a: b"));
    }

    #[test]
    fn rules_order() {
        let dir = tempfile::tempdir().unwrap();
        let pins =
            PinnedPrompts::pin(&PromptStore::new(dir.path()), &PromptVars::default()).unwrap();
        let text = prompt_text(&pins, "- a: b", "GLOBAL RULES", "PROJECT RULES");
        assert!(
            text.ends_with("- a: b\n\nGLOBAL RULES\n\nPROJECT RULES"),
            "{text}"
        );
        assert_eq!(
            prompt_text(&pins, "", "  ", " "),
            prompt_text(&pins, "", "", "")
        );
    }

    #[test]
    fn whitespace_only_text_adds_no_system_part() {
        let mut request = json!({});
        inject_text_for_wire(WireKind::Google, &mut request, " \n ");
        assert_eq!(request, json!({}));
    }

    // The hand-written table as it stood before the catalogue owned it:
    // name, prompt id, and the JSON-dialect schema. Frozen on purpose.
    const FROZEN: [(&str, &str, &str); 4] = [
        (
            "compress",
            "compress",
            r#"{"type":"object","properties":{"ranges":{"type":"array","description":"Every range to fold, numbered against the conversation as it is now","items":{"type":"object","properties":{"start":{"type":"integer","description":"First turn index to fold"},"end":{"type":"integer","description":"Turn index after the last folded turn"},"summary":{"type":"string","description":"Summary of the folded turns, the only record kept"},"topic":{"type":"string","description":"Optional short topic"}},"required":["start","end","summary"]}}},"required":["ranges"]}"#,
        ),
        (
            "decompress",
            "decompress",
            r#"{"type":"object","properties":{"blockId":{"type":"string","description":"Block id returned by compress"},"toFile":{"type":"string","description":"Plain file name under the session spill dir"},"full":{"type":"boolean","description":"Accepted for parity; phase 1 has one tier"}},"required":["blockId"]}"#,
        ),
        (
            "search_context",
            "search_context",
            r#"{"type":"object","properties":{"query":{"type":"string","description":"Words to find, case-insensitive"},"limit":{"type":"integer","description":"Maximum results"}},"required":["query"]}"#,
        ),
        (
            "acp_status",
            "acp_status.description",
            r#"{"type":"object","properties":{},"required":[]}"#,
        ),
    ];

    fn frozen_declarations(pins: &PinnedPrompts) -> Vec<(String, String, Value)> {
        FROZEN
            .iter()
            .map(|(name, prompt, schema)| {
                (
                    (*name).to_string(),
                    pins.text(prompt).unwrap_or("").to_string(),
                    serde_json::from_str(schema).unwrap(),
                )
            })
            .collect()
    }

    #[test]
    fn proxy_tool_declarations_are_byte_identical_to_the_hand_written_table() {
        let dir = tempfile::tempdir().unwrap();
        let pins =
            PinnedPrompts::pin(&PromptStore::new(dir.path()), &PromptVars::default()).unwrap();
        let rows = frozen_declarations(&pins);
        assert_eq!(rows.len(), 4);

        let mut google = json!({});
        inject_tools_for_wire(WireKind::Google, &mut google, &pins);
        let declarations: Vec<Value> = rows
            .iter()
            .map(|(name, description, schema)| {
                json!({
                    "name": name,
                    "description": description,
                    "parameters": google_schema(schema),
                })
            })
            .collect();
        assert_eq!(
            google["tools"][0]["functionDeclarations"],
            Value::Array(declarations)
        );

        for wire in [
            WireKind::OpenAiChat,
            WireKind::Anthropic,
            WireKind::OpenAiResponses,
        ] {
            let mut request = json!({});
            inject_tools_for_wire(wire, &mut request, &pins);
            let tools = request["tools"].as_array().unwrap();
            assert_eq!(tools.len(), rows.len(), "{wire:?}");
            for (tool, (name, description, schema)) in tools.iter().zip(&rows) {
                let parameters = json!({
                    "type": "object",
                    "properties": schema["properties"],
                    "required": schema["required"],
                });
                let expected = match wire {
                    WireKind::OpenAiChat => json!({
                        "type": "function",
                        "function": {"name": name, "description": description, "parameters": parameters},
                    }),
                    WireKind::Anthropic => json!({
                        "name": name,
                        "description": description,
                        "input_schema": parameters,
                    }),
                    _ => json!({
                        "type": "function",
                        "name": name,
                        "description": description,
                        "parameters": parameters,
                    }),
                };
                assert_eq!(tool, &expected, "{wire:?}");
            }
        }
    }

    #[test]
    fn google_schema_only_uppercases_type_values() {
        let schema = json!({
            "type": "object",
            "properties": {
                "rows": {
                    "type": "array",
                    "description": "a type of row",
                    "items": {"type": "object", "properties": {"n": {"type": "integer"}}},
                },
            },
            "required": ["rows"],
        });
        assert_eq!(
            google_schema(&schema),
            json!({
                "type": "OBJECT",
                "properties": {
                    "rows": {
                        "type": "ARRAY",
                        "description": "a type of row",
                        "items": {"type": "OBJECT", "properties": {"n": {"type": "INTEGER"}}},
                    },
                },
                "required": ["rows"],
            })
        );
    }

    fn breakpoint() -> Value {
        json!({ "type": "ephemeral" })
    }

    #[test]
    fn anthropic_prompt_block_follows_every_existing_system_block_untouched() {
        let mut request = json!({"system": [
            {"type": "text", "text": "x-anthropic-billing-header: cc_version=1"},
            {"type": "text", "text": "You are Claude Code.", "cache_control": breakpoint()}
        ]});
        let before = request["system"].as_array().unwrap().clone();
        inject_anthropic_prompt(&mut request, "OURS");
        let after = request["system"].as_array().unwrap();
        assert_eq!(after.len(), 3);
        assert_eq!(&after[..2], &before[..]);
        assert_eq!(after[2]["text"], json!("OURS"));
    }

    #[test]
    fn anthropic_prompt_block_carries_the_last_breakpoint_when_the_last_block_has_one() {
        let mut request = json!({"system": [
            {"type": "text", "text": "identity"},
            {"type": "text", "text": "claude code", "cache_control": breakpoint()}
        ]});
        inject_anthropic_prompt(&mut request, "OURS");
        assert_eq!(
            request["system"][2],
            json!({"type": "text", "text": "OURS", "cache_control": breakpoint()})
        );
    }

    #[test]
    fn anthropic_prompt_block_has_no_breakpoint_when_the_last_block_has_none() {
        let mut request = json!({"system": [
            {"type": "text", "text": "identity", "cache_control": breakpoint()},
            {"type": "text", "text": "claude code"}
        ]});
        inject_anthropic_prompt(&mut request, "OURS");
        assert_eq!(
            request["system"][2],
            json!({"type": "text", "text": "OURS"})
        );
    }

    #[test]
    fn anthropic_prompt_block_never_makes_a_fifth_breakpoint() {
        // Four breakpoints already: the last system block has one, but a fifth is refused upstream.
        let mut request = json!({
            "system": [{"type": "text", "text": "a", "cache_control": breakpoint()}],
            "tools": [{"name": "Bash", "input_schema": {}, "cache_control": breakpoint()}],
            "messages": [
                {"role": "user", "content": [{"type": "text", "text": "b", "cache_control": breakpoint()}]},
                {"role": "assistant", "content": [{"type": "text", "text": "c", "cache_control": breakpoint()}]}
            ]
        });
        inject_anthropic_prompt(&mut request, "OURS");
        assert_eq!(
            request["system"][1],
            json!({"type": "text", "text": "OURS"})
        );
    }

    #[test]
    fn anthropic_prompt_as_a_string_is_appended_to_it() {
        let mut request = json!({"system": "identity"});
        inject_anthropic_prompt(&mut request, "OURS");
        assert_eq!(request["system"], json!("identity\n\nOURS"));
    }

    #[test]
    fn anthropic_tools_keep_claudes_tools_in_order_and_never_duplicate() {
        let dir = tempfile::tempdir().unwrap();
        let pins =
            PinnedPrompts::pin(&PromptStore::new(dir.path()), &PromptVars::default()).unwrap();
        let specs = tool_specs(&pins);
        let claude = json!([
            {"name": "Bash", "input_schema": {"type": "object"}},
            {"name": "mcp__el__read", "input_schema": {"type": "object"}}
        ]);
        let mut request = json!({ "tools": claude.clone() });
        inject_anthropic_tools(&mut request, &specs);
        inject_anthropic_tools(&mut request, &specs);
        let tools = request["tools"].as_array().unwrap();
        assert_eq!(&tools[..2], claude.as_array().unwrap().as_slice());
        let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
        assert_eq!(names.len(), 2 + specs.len());
        assert_eq!(
            names.iter().filter(|n| **n == "compress").count(),
            1,
            "{names:?}"
        );
    }

    #[test]
    fn anthropic_proxy_tools_carry_the_last_breakpoint_of_claudes_tools() {
        let dir = tempfile::tempdir().unwrap();
        let pins =
            PinnedPrompts::pin(&PromptStore::new(dir.path()), &PromptVars::default()).unwrap();
        let specs = tool_specs(&pins);
        let mut request = json!({"tools": [
            {"name": "Bash", "input_schema": {}},
            {"name": "Read", "input_schema": {}, "cache_control": breakpoint()}
        ]});
        inject_anthropic_tools(&mut request, &specs);
        let tools = request["tools"].as_array().unwrap();
        assert!(tools[1].get("cache_control").is_some());
        let last = tools.last().unwrap();
        assert_eq!(last["cache_control"], breakpoint());
        assert_eq!(
            tools
                .iter()
                .filter(|t| t.get("cache_control").is_some())
                .count(),
            2
        );
    }

    #[test]
    fn anthropic_turns_with_only_thinking_keep_their_identity() {
        let a = anthropic_to_core(&[json!({"role": "assistant", "content": [
            {"type": "thinking", "thinking": "plan A", "signature": "sig-a"}
        ]})])
        .unwrap();
        let b = anthropic_to_core(&[json!({"role": "assistant", "content": [
            {"type": "thinking", "thinking": "plan B", "signature": "sig-b"}
        ]})])
        .unwrap();
        assert!(!turnkeys::same_turn(&a[0], &b[0]));
    }

    #[test]
    fn anthropic_turns_with_only_images_keep_their_identity() {
        let image = |data: &str| {
            json!({"role": "user", "content": [
                {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": data}}
            ]})
        };
        let a = anthropic_to_core(&[image("AAAA")]).unwrap();
        let b = anthropic_to_core(&[image("BBBB")]).unwrap();
        assert!(!turnkeys::same_turn(&a[0], &b[0]));
    }

    #[test]
    fn anthropic_turn_identity_ignores_where_the_breakpoint_sits() {
        let plain = json!({"role": "user", "content": [
            {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "AAAA"}}
        ]});
        let marked = json!({"role": "user", "content": [
            {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "AAAA"},
             "cache_control": breakpoint()}
        ]});
        let a = anthropic_to_core(&[plain]).unwrap();
        let b = anthropic_to_core(&[marked]).unwrap();
        assert!(turnkeys::same_turn(&a[0], &b[0]));
    }

    #[test]
    fn anthropic_tool_results_take_the_name_of_their_tool_use() {
        let core = anthropic_to_core(&[
            json!({"role": "assistant", "content": [
                {"type": "tool_use", "id": "t1", "name": "read", "input": {"path": "a"}}
            ]}),
            json!({"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "t1", "content": "file"}
            ]}),
        ])
        .unwrap();
        assert_eq!(
            core[1]["parts"][0]["functionResponse"]["name"],
            json!("read")
        );
    }

    #[test]
    fn anthropic_call_in_finds_a_proxy_call_after_thinking() {
        let payload = json!({"type": "message", "content": [
            {"type": "thinking", "thinking": "plan", "signature": "sig"},
            {"type": "text", "text": "compacting"},
            {"type": "tool_use", "id": "toolu_9", "name": "compress", "input": {"ranges": []}}
        ]});
        let call = anthropic_call_in(&payload).unwrap();
        assert_eq!(call.name, "compress");
        assert_eq!(call.id, "toolu_9");
    }

    #[test]
    fn anthropic_call_in_ignores_harness_tools_and_prefixed_names() {
        let payload = json!({"content": [
            {"type": "tool_use", "id": "t1", "name": "mcp__el__compress", "input": {}},
            {"type": "tool_use", "id": "t2", "name": "Bash", "input": {}}
        ]});
        assert!(anthropic_call_in(&payload).is_none());
    }

    #[test]
    fn reviewer_filter_removes_only_edit_across_all_tool_shapes() {
        for tools in [
            json!([{"functionDeclarations":[{"name":"mcp__el__edit"},{"name":"bash"},{"name":"write"}]}]),
            // Antigravity names MCP tools with one underscore: `mcp_el_edit`.
            json!([{"functionDeclarations":[{"name":"mcp_el_edit"},{"name":"bash"},{"name":"write"}]}]),
            json!([{"type":"function","function":{"name":"mcp__el__edit"}}, {"type":"function","function":{"name":"bash"}}, {"type":"function","function":{"name":"write"}}]),
            json!([{"type":"function","name":"el_edit"},{"name":"bash"},{"name":"write"}]),
            json!([{"name":"Edit","input_schema":{}},{"name":"Bash"},{"name":"Write"}]),
        ] {
            let mut request = json!({"tools":tools});
            remove_edit_tool(&mut request);
            let tools = request["tools"].to_string().to_lowercase();
            assert!(!tools.contains("edit"));
            assert!(tools.contains("bash"));
            assert!(tools.contains("write"));
        }
        let mut request = json!({"tools":[{"functionDeclarations":[{"name":"edit"}]}]});
        remove_edit_tool(&mut request);
        assert_eq!(request["tools"], json!([]));
    }

    #[test]
    fn scout_filter_removes_write_across_all_tool_shapes() {
        for tools in [
            json!([{"functionDeclarations":[{"name":"mcp__el__write"},{"name":"bash"},{"name":"read"}]}]),
            json!([{"functionDeclarations":[{"name":"mcp_el_write"},{"name":"bash"},{"name":"read"}]}]),
            json!([{"type":"function","function":{"name":"mcp__el__write"}}, {"type":"function","function":{"name":"bash"}}, {"type":"function","function":{"name":"read"}}]),
            json!([{"type":"function","name":"el_write"},{"name":"bash"},{"name":"read"}]),
            json!([{"name":"Write","input_schema":{}},{"name":"Bash"},{"name":"Read"}]),
        ] {
            let mut request = json!({"tools":tools});
            remove_write_tool(&mut request);
            let tools = request["tools"].to_string().to_lowercase();
            assert!(!tools.contains("write"));
            assert!(tools.contains("bash"));
            assert!(tools.contains("read"));
        }
        let mut request = json!({"tools":[{"functionDeclarations":[{"name":"write"}]}]});
        remove_write_tool(&mut request);
        assert_eq!(request["tools"], json!([]));
    }

    #[test]
    fn goldfish_isolation_declares_exactly_the_allowlist_and_only_the_persona_prompt() {
        let dir = tempfile::tempdir().unwrap();
        let pins =
            PinnedPrompts::pin(&PromptStore::new(dir.path()), &PromptVars::default()).unwrap();
        // Which catalogue tools a goldfish keeps and which it loses is the catalogue's answer, so
        // this test cannot drift from it; the capitalised names are the harness's own.
        let keep: Vec<&str> = emberloop_core::toolset::ALL
            .iter()
            .filter(|entry| entry.surface != emberloop_core::toolset::Surface::Internal)
            .filter(|entry| entry.allows(emberloop_core::toolset::Role::Goldfish))
            .map(|entry| entry.name)
            .collect();
        let drop: Vec<&str> = emberloop_core::toolset::ALL
            .iter()
            .filter(|entry| !entry.allows(emberloop_core::toolset::Role::Goldfish))
            .map(|entry| entry.name)
            .collect();
        let google = |names: Vec<&str>| json!([{"functionDeclarations": names.iter().map(|n| json!({"name": n})).collect::<Vec<_>>()}]);
        let chat = |names: Vec<&str>| {
            Value::Array(
                names
                    .iter()
                    .map(|n| json!({"type":"function","function":{"name":n}}))
                    .collect(),
            )
        };
        let flat = |names: Vec<&str>| {
            Value::Array(
                names
                    .iter()
                    .map(|n| json!({"name": n, "input_schema": {}}))
                    .collect(),
            )
        };
        // The harness mangles allowed names too: `mcp__el__read`, `el_grep`.
        let mut all: Vec<&str> = drop.to_vec();
        all.extend(keep);
        all.extend(["Read", "Bash", "WebFetch"]);
        all.extend(["mcp__el__read", "el_grep", "mcp_el_read", "mcp_el_grep"]);
        all.extend(["mcp_el_edit", "mcp_el_write", "mcp_el_execute"]);
        let shapes = [
            (WireKind::Google, "systemInstruction", google(all.clone())),
            (WireKind::OpenAiChat, "messages", chat(all.clone())),
            (WireKind::Anthropic, "system", flat(all.clone())),
            (WireKind::OpenAiResponses, "instructions", flat(all.clone())),
        ];
        let persona = "You are a goldfish reviewer.\n";
        let expected = format!(
            "You are a goldfish reviewer.\n\n{}",
            pins.text(prompts::POLICY_GOLDFISH).unwrap()
        );
        let marker = "HARNESS-SYSTEM-MARKER";
        for (wire, key, tools) in shapes {
            let mut request = json!({"tools": tools, "messages": [
                {"role": "user", "content": "hi"}
            ]});
            match wire {
                WireKind::Google => {
                    request["systemInstruction"] = json!({"parts":[{"text": marker}]})
                }
                WireKind::OpenAiChat => {
                    request["messages"] = json!([
                        {"role": "system", "content": marker},
                        {"role": "developer", "content": marker},
                        {"role": "user", "content": "hi"}
                    ])
                }
                _ => request[key] = json!(marker),
            }
            isolate_goldfish(wire, &mut request, &pins, persona);

            let tools = request["tools"].as_array().unwrap().clone();
            let declared: Vec<Value> = tools
                .iter()
                .flat_map(
                    |t| match t.get("functionDeclarations").and_then(Value::as_array) {
                        Some(list) => list.clone(),
                        None => vec![t.clone()],
                    },
                )
                .collect();
            let mut names: Vec<String> = declared
                .iter()
                .map(|t| tool_name(t).trim_start_matches("el_").to_string())
                .collect();
            names.sort();
            names.dedup();
            let mut want: Vec<String> = emberloop_core::toolset::ALL
                .iter()
                .filter(|entry| entry.allows(emberloop_core::toolset::Role::Goldfish))
                .filter(|entry| entry.surface != emberloop_core::toolset::Surface::Internal)
                .map(|entry| entry.name.to_string())
                .collect();
            want.sort();
            assert_eq!(names, want, "{wire:?}");

            let text = match wire {
                WireKind::Google => request["systemInstruction"]["parts"][0]["text"]
                    .as_str()
                    .unwrap()
                    .to_string(),
                WireKind::OpenAiChat => {
                    let messages = request["messages"].as_array().unwrap();
                    assert_eq!(messages.len(), 2, "{wire:?}");
                    messages[0]["content"].as_str().unwrap().to_string()
                }
                _ => request[key].as_str().unwrap().to_string(),
            };
            assert_eq!(text, expected, "{wire:?}");
            for absent in ["hashline", "execute", "compress", "background", "bash"] {
                assert!(!text.contains(absent), "{wire:?} carried {absent}");
            }
            assert!(!request.to_string().contains(marker), "{wire:?}");
            for id in [prompts::PONYTAIL, prompts::VOICE, prompts::SUPERPOWERS] {
                let part = pins.text(id).unwrap_or_default().trim();
                assert!(part.is_empty() || !text.contains(part), "{wire:?} {id}");
            }
        }
        // Antigravity declares MCP tools as `mcp_el_<tool>`: the allowlisted ones must survive.
        let mut agy = json!({"tools": google(vec![
            "mcp_el_read",
            "mcp_el_grep",
            "mcp_el_edit",
            "mcp_el_execute",
            "mcp_el_bash",
        ])});
        isolate_goldfish(WireKind::Google, &mut agy, &pins, persona);
        assert_eq!(
            agy["tools"][0]["functionDeclarations"],
            json!([{"name": "mcp_el_read"}, {"name": "mcp_el_grep"}])
        );
    }

    #[test]
    fn the_tool_tables_live_in_the_catalogue() {
        // G3, G4, G5: one home for a tool name, and none of these modules keeps a list beside it.
        // Each needle is spelled through `concat!` so this test's own text is not a hit.
        const TABLES: [&str; 2] = [concat!("GOLDFISH", "_TOOLS"), concat!("PROXY", "_TOOLS")];
        for (file, source) in [
            ("wire.rs", include_str!("wire.rs")),
            ("server.rs", include_str!("server.rs")),
        ] {
            for table in TABLES {
                assert!(
                    !source.contains(table),
                    "{file} names {table}; ask `emberloop_core::toolset` instead"
                );
            }
        }
    }

    #[test]
    fn tool_aliases_maps_every_wire_name_shape_to_its_declared_name() {
        let shapes = [
            (
                json!({"tools": [{"name": "mcp__el__read", "input_schema": {}}]}),
                "mcp__el__read",
            ),
            (
                json!({"tools": [{"type": "function", "function": {"name": "mcp__el__read"}}]}),
                "mcp__el__read",
            ),
            (
                json!({"tools": [{"type": "function", "name": "mcp__el__read"}]}),
                "mcp__el__read",
            ),
            (
                json!({"request": {"tools": [{"functionDeclarations": [{"name": "mcp_el_read"}]}]}}),
                "mcp_el_read",
            ),
        ];
        for (request, declared) in shapes {
            let aliases = tool_aliases(&request);
            assert_eq!(
                aliases.get("read").map(String::as_str),
                Some(declared),
                "{request}"
            );
        }
    }

    #[test]
    fn tool_aliases_keeps_declared_bare_ambiguous_and_proxy_names_out() {
        let request = json!({"tools": [
            {"name": "read"},
            {"name": "mcp__el__grep"},
            {"name": "mcp_el_grep"},
            {"name": "mcp__el__compress"},
            {"name": "mcp__el__decompress"},
            {"name": "el_search_context"},
            {"name": "el_acp_status"},
            {"name": "bash"}
        ]});
        let aliases = tool_aliases(&request);
        assert!(!aliases.contains_key("read"), "{aliases:?}");
        assert!(!aliases.contains_key("grep"), "{aliases:?}");
        assert!(!aliases.contains_key("compress"), "{aliases:?}");
        assert!(!aliases.contains_key("search_context"), "{aliases:?}");
        assert!(!aliases.contains_key("decompress"), "{aliases:?}");
        assert!(!aliases.contains_key("acp_status"), "{aliases:?}");
        assert!(!aliases.contains_key("bash"), "{aliases:?}");
    }

    #[test]
    fn rewrite_response_tool_names_covers_all_four_wires() {
        let aliases = HashMap::from([
            ("read".to_string(), "mcp__el__read".to_string()),
            ("grep".to_string(), "el_grep".to_string()),
        ]);
        let cases = [
            (
                WireKind::Anthropic,
                json!({"content": [
                    {"type": "text", "text": "x"},
                    {"type": "tool_use", "id": "t1", "name": "read", "input": {}}
                ]}),
                "/content/1/name",
                "mcp__el__read",
            ),
            (
                WireKind::Anthropic,
                json!({"type": "content_block_start", "index": 0, "content_block": {"type": "tool_use", "id": "t1", "name": "grep"}}),
                "/content_block/name",
                "el_grep",
            ),
            (
                WireKind::OpenAiChat,
                json!({"choices": [{"message": {"tool_calls": [{"function": {"name": "read"}}]}}]}),
                "/choices/0/message/tool_calls/0/function/name",
                "mcp__el__read",
            ),
            (
                WireKind::OpenAiChat,
                json!({"choices": [{"delta": {"tool_calls": [{"function": {"name": "grep"}}]}}]}),
                "/choices/0/delta/tool_calls/0/function/name",
                "el_grep",
            ),
            (
                WireKind::OpenAiResponses,
                json!({"output": [{"type": "function_call", "name": "read"}]}),
                "/output/0/name",
                "mcp__el__read",
            ),
            (
                WireKind::OpenAiResponses,
                json!({"type": "response.output_item.added", "item": {"type": "function_call", "name": "grep"}}),
                "/item/name",
                "el_grep",
            ),
            (
                WireKind::OpenAiResponses,
                json!({"type": "response.completed", "response": {"output": [{"type": "function_call", "name": "read"}]}}),
                "/response/output/0/name",
                "mcp__el__read",
            ),
            (
                WireKind::Google,
                json!({"candidates": [{"content": {"parts": [{"functionCall": {"name": "grep"}}]}}]}),
                "/candidates/0/content/parts/0/functionCall/name",
                "el_grep",
            ),
            (
                WireKind::Google,
                json!({"response": {"candidates": [{"content": {"parts": [{"functionCall": {"name": "read"}}]}}]}}),
                "/response/candidates/0/content/parts/0/functionCall/name",
                "mcp__el__read",
            ),
        ];
        for (wire, mut payload, pointer, want) in cases {
            assert!(
                rewrite_response_tool_names(wire, &mut payload, &aliases),
                "{wire:?} did not rewrite {pointer}"
            );
            assert_eq!(
                payload.pointer(pointer).and_then(Value::as_str),
                Some(want),
                "{wire:?}"
            );
            assert!(
                !rewrite_response_tool_names(wire, &mut payload, &aliases),
                "{wire:?} rewrote {pointer} twice"
            );
        }
    }

    #[test]
    fn rewrite_response_tool_names_leaves_unaliased_names_alone() {
        let aliases = HashMap::from([("read".to_string(), "mcp__el__read".to_string())]);
        let mut payload = json!({"content": [
            {"type": "tool_use", "id": "t1", "name": "bash"},
            {"type": "text", "text": "read"}
        ]});
        assert!(!rewrite_response_tool_names(
            WireKind::Anthropic,
            &mut payload,
            &aliases
        ));
        assert_eq!(payload["content"][0]["name"], "bash");
        assert_eq!(payload["content"][1]["text"], "read");
        assert!(!rewrite_response_tool_names(
            WireKind::Anthropic,
            &mut payload,
            &HashMap::new()
        ));
    }

    /// A Google history files its tool results under `model`; every other wire must take them as a
    /// user turn, or Anthropic answers `400 messages.1: tool_result blocks can only be in user
    /// messages` (D7, CUJ 1).
    #[test]
    fn a_tool_result_is_a_user_turn_on_every_wire() {
        let google = json!({"contents": [
            {"role": "user", "parts": [{"text": "look"}]},
            {"role": "model", "parts": [{"functionCall": {"id": "c1", "name": "read", "args": {}}}]},
            {"role": "model", "parts": [{"functionResponse": {"id": "c1", "name": "read", "response": {"result": "ok"}}}]},
        ]});
        let contents = extract_core_contents(WireKind::Google, &google).expect("google contents");

        let mut anthropic = json!({"messages": []});
        write_core_contents(WireKind::Anthropic, &mut anthropic, &contents);
        let result = &anthropic["messages"][2];
        assert_eq!(result["role"], "user");
        assert_eq!(result["content"][0]["type"], "tool_result");
        assert_eq!(result["content"][0]["tool_use_id"], "c1");
        assert_no_assistant_tool_result(WireKind::Anthropic, &anthropic);

        let mut chat = json!({"messages": []});
        write_core_contents(WireKind::OpenAiChat, &mut chat, &contents);
        assert_eq!(chat["messages"][2]["role"], "tool");
        assert_eq!(chat["messages"][2]["tool_call_id"], "c1");
        assert_no_assistant_tool_result(WireKind::OpenAiChat, &chat);

        let mut responses = json!({"input": []});
        write_core_contents(WireKind::OpenAiResponses, &mut responses, &contents);
        assert_eq!(responses["input"][2]["type"], "function_call_output");
        assert_eq!(responses["input"][2]["call_id"], "c1");
        assert_no_assistant_tool_result(WireKind::OpenAiResponses, &responses);

        let mut back = json!({"contents": []});
        write_core_contents(WireKind::Google, &mut back, &contents);
        assert_eq!(back["contents"][2]["role"], "user");
    }

    /// The ingress rule changes nothing a well-formed body already satisfies, so a Session's bytes
    /// stay stable on every wire.
    #[test]
    fn a_well_formed_history_passes_ingress_unchanged() {
        let google = json!({"contents": [
            {"role": "user", "parts": [{"text": "look"}]},
            {"role": "model", "parts": [{"functionCall": {"id": "c1", "name": "read", "args": {}}}]},
            {"role": "user", "parts": [{"functionResponse": {"id": "c1", "name": "read", "response": {"result": "ok"}}}]},
        ]});
        let contents = extract_core_contents(WireKind::Google, &google).expect("google contents");
        let mut once = json!({"contents": []});
        write_core_contents(WireKind::Google, &mut once, &contents);
        assert_eq!(once, google);

        let again = extract_core_contents(WireKind::Google, &once).expect("google contents");
        assert_eq!(again, contents);
        let mut twice = json!({"contents": []});
        write_core_contents(WireKind::Google, &mut twice, &again);
        assert_eq!(twice, once);
    }

    fn assert_no_assistant_tool_result(wire: WireKind, body: &Value) {
        let key = match wire {
            WireKind::OpenAiChat | WireKind::Anthropic => "messages",
            _ => "input",
        };
        for item in body[key].as_array().expect("items") {
            let role = item.get("role").and_then(Value::as_str).unwrap_or("");
            if !matches!(role, "assistant" | "model") {
                continue;
            }
            let blocks = item
                .get("content")
                .or_else(|| item.get("parts"))
                .and_then(Value::as_array);
            let carries_result = blocks.is_some_and(|blocks| {
                blocks.iter().any(|block| {
                    block["type"] == "tool_result" || block.get("functionResponse").is_some()
                })
            });
            assert!(
                !carries_result,
                "{wire:?} files a tool result under {role}: {item}"
            );
        }
    }

    #[test]
    fn google_keeps_turn_zero_apart_from_a_summary_and_folds_a_nudge_into_the_last_user_turn() {
        let summary = json!({"role": "user", "parts": [{"text": crate::marker::summary(1, 2, "b1", None, "s")}]});
        let result = json!({"role": "user", "parts": [{"functionResponse": {"id": "c", "name": "t", "response": {}}}]});
        let contents = vec![
            json!({"role": "user", "parts": [{"text": "task"}]}),
            summary.clone(),
            result,
            turnkeys::nudge_turn("nudge"),
        ];
        let mut request = json!({"contents": []});
        write_core_contents(WireKind::Google, &mut request, &contents);
        let out = request["contents"].as_array().unwrap();
        let roles: Vec<_> = out
            .iter()
            .map(|turn| turn["role"].as_str().unwrap())
            .collect();
        assert_eq!(roles, ["user", "model", "user", "user"]);
        assert_eq!(out[2], summary);
        assert!(out[3]["parts"][0].get("functionResponse").is_some());
        assert_eq!(out[3]["parts"][1]["text"], "nudge");
    }
}
