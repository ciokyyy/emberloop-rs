#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Contract between the tool descriptions in the Prompt Store and the MCP input schemas.
//! Pure: no process, no sleep, no harness.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use emberloop_core::toolset::{self, Advertise, Availability, Entry, Role, Surface};
use rmcp::model::Tool;
use serde_json::{Map, Value};
use tools::{McpServer, ToolConfig, Toolbox};

/// The descriptions the daemon hands the server: every `tool.<name>.description` id.
fn prompt_descriptions() -> HashMap<String, String> {
    prompts::PROMPT_IDS
        .iter()
        .filter_map(|id| {
            let name = id.strip_prefix("tool.")?.strip_suffix(".description")?;
            Some((name.to_string(), prompts::default_text(id).to_string()))
        })
        .collect()
}

fn server() -> McpServer {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("project");
    std::fs::create_dir(&root).expect("root");
    let toolbox = Toolbox::new(ToolConfig::new(&root, dir.path().join("spill"))).expect("toolbox");
    McpServer::new(Arc::new(toolbox))
}

fn advertised() -> Vec<Tool> {
    server().with_descriptions(prompt_descriptions()).tools()
}

/// A Goldfish Session has no `execute`, so it keeps `find` at the top level.
fn goldfish_advertised() -> Vec<Tool> {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("project");
    std::fs::create_dir(&root).expect("root");
    let config = ToolConfig {
        subagent_role: Some("goldfish".into()),
        ..ToolConfig::new(&root, dir.path().join("spill"))
    };
    let toolbox = Toolbox::new(config).expect("toolbox");
    McpServer::new(Arc::new(toolbox))
        .with_descriptions(prompt_descriptions())
        .tools()
}

#[test]
fn find_is_top_level_only_without_execute() {
    let standard: BTreeSet<String> = advertised()
        .into_iter()
        .map(|tool| tool.name.to_string())
        .collect();
    assert!(standard.contains("execute"), "{standard:?}");
    assert!(!standard.contains("find"), "{standard:?}");
    let goldfish: BTreeSet<String> = goldfish_advertised()
        .into_iter()
        .map(|tool| tool.name.to_string())
        .collect();
    assert!(goldfish.contains("find"), "{goldfish:?}");
    assert!(!goldfish.contains("execute"), "{goldfish:?}");
}

fn schema(tool: &Tool) -> Value {
    Value::Object(Map::clone(&tool.input_schema))
}

fn description(tool: &Tool) -> String {
    tool.description.as_deref().unwrap_or_default().to_string()
}

fn properties(value: &Value, out: &mut Vec<(String, Value)>) {
    match value {
        Value::Object(map) => {
            if let Some(Value::Object(props)) = map.get("properties") {
                for (name, schema) in props {
                    out.push((name.clone(), schema.clone()));
                    properties(schema, out);
                }
            }
            for (key, child) in map {
                if key != "properties" {
                    properties(child, out);
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|item| properties(item, out)),
        _ => {}
    }
}

fn enum_values(value: &Value, out: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            if let Some(Value::Array(values)) = map.get("enum") {
                out.extend(values.iter().filter_map(Value::as_str).map(str::to_string));
            }
            map.values().for_each(|child| enum_values(child, out));
        }
        Value::Array(items) => items.iter().for_each(|item| enum_values(item, out)),
        _ => {}
    }
}

fn code_spans(text: &str) -> Vec<String> {
    let mut spans = Vec::new();
    let mut in_fence = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        for (index, part) in line.split('`').enumerate() {
            if index % 2 == 1 {
                spans.push(part.to_string());
            }
        }
    }
    spans
}

fn is_parameter_word(span: &str) -> bool {
    !span.is_empty() && span.chars().all(|c| c.is_ascii_lowercase() || c == '_')
}

#[test]
fn every_advertised_tool_has_a_prompt_store_description() {
    for tool in advertised().into_iter().chain(goldfish_advertised()) {
        let id = format!("tool.{}.description", tool.name);
        assert!(
            prompts::PROMPT_IDS.contains(&id.as_str()),
            "{} has no prompt id {id}",
            tool.name
        );
        assert!(
            !description(&tool).trim().is_empty(),
            "{} has an empty description",
            tool.name
        );
    }
}

#[test]
fn backticked_words_in_tool_text_are_real_parameters_values_or_tools() {
    let tools: Vec<Tool> = advertised()
        .into_iter()
        .chain(goldfish_advertised())
        .collect();
    let tool_names: BTreeSet<String> = tools.iter().map(|t| t.name.to_string()).collect();
    let mut failures = Vec::new();
    for tool in &tools {
        let schema = schema(tool);
        let mut names: BTreeSet<String> = tool_names.clone();
        let mut props = Vec::new();
        properties(&schema, &mut props);
        names.extend(props.into_iter().map(|(name, _)| name));
        enum_values(&schema, &mut names);
        for span in code_spans(&description(tool)) {
            if is_parameter_word(&span) && !names.contains(&span) {
                failures.push(format!(
                    "{}: `{span}` is not a parameter, value or tool",
                    tool.name
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn every_top_level_parameter_is_named_in_its_tool_text() {
    let mut failures = Vec::new();
    for tool in advertised().into_iter().chain(goldfish_advertised()) {
        let schema = schema(&tool);
        let text = description(&tool);
        for name in schema
            .get("properties")
            .and_then(Value::as_object)
            .into_iter()
            .flat_map(|props| props.keys())
        {
            if !code_spans(&text).iter().any(|span| span == name) {
                failures.push(format!(
                    "{}: parameter `{name}` is not named in its text",
                    tool.name
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn every_timeout_states_its_unit_in_seconds() {
    let mut failures = Vec::new();
    for tool in advertised() {
        let mut props = Vec::new();
        properties(&schema(&tool), &mut props);
        for (name, prop) in props {
            if name != "timeout" {
                continue;
            }
            let described = prop
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if !described.to_ascii_lowercase().contains("second") {
                failures.push(format!(
                    "{}: timeout has no unit in its description",
                    tool.name
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_bare_server_advertises_the_prompt_store_defaults() {
    for tool in server().tools() {
        let id = format!("tool.{}.description", tool.name);
        assert_eq!(
            description(&tool),
            prompts::default_text(&id),
            "{} must not carry its own description text",
            tool.name
        );
    }
}

#[test]
fn read_path_names_every_form_read_accepts() {
    let tools = advertised();
    let read = tools.iter().find(|tool| tool.name == "read").expect("read");
    let path = schema(read)["properties"]["path"]["description"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    for form in ["directory", "URL", "el://skills", "el://docs"] {
        assert!(path.contains(form), "read path text lacks {form}: {path}");
    }
}

#[test]
fn every_enum_value_is_named_in_its_tool_text() {
    let mut failures = Vec::new();
    for tool in advertised().into_iter().chain(goldfish_advertised()) {
        let mut values = BTreeSet::new();
        enum_values(&schema(&tool), &mut values);
        let spans = code_spans(&description(&tool));
        for value in values {
            if !spans.contains(&value) {
                failures.push(format!(
                    "{}: enum value `{value}` is not named in its text",
                    tool.name
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn bash_names_each_route_the_gate_refuses_and_the_tool_it_sends_to() {
    let tools = advertised();
    let bash = tools.iter().find(|tool| tool.name == "bash").expect("bash");
    let text = description(bash);
    let spans = code_spans(&text);
    for (command, marker, tool) in [
        ("sed -i 's/a/b/' notes.txt", "sed -i", "edit"),
        ("perl -i -pe 's/a/b/' notes.txt", "perl -i", "edit"),
        (
            "awk -i inplace '{print}' notes.txt",
            "awk -i inplace",
            "edit",
        ),
        ("python3 -c 'print(1)'", "python3 -c", "execute"),
        ("python3 <<'PY'\nprint(1)\nPY", "heredoc", "execute"),
        ("echo hi > out.txt", "redirect", "write"),
        ("echo hi | tee out.txt", "tee", "write"),
        ("nohup sleep 1", "nohup", "background"),
        ("sleep 5 &", "&", "background"),
    ] {
        let rule = tools::intercept::blocked(command)
            .unwrap_or_else(|| panic!("{command} is not refused"));
        assert_eq!(rule.tool, tool, "{command}");
        assert!(
            text.contains(marker),
            "bash text lacks {marker:?} for {command}: {text}"
        );
        assert!(
            spans.iter().any(|span| span == tool),
            "bash text does not name `{tool}`: {text}"
        );
    }
}

#[test]
fn the_no_rewrite_rule_lives_only_in_the_policy() {
    let copies = ["fall back to a Python", "Python file I/O", "shell rewrite"];
    for tool in advertised() {
        let text = description(&tool);
        for copy in copies {
            assert!(
                !text.contains(copy),
                "{} repeats the policy's no-rewrite rule: {copy:?}",
                tool.name
            );
        }
    }
}

#[test]
fn the_spawn_schema_advertises_a_goldfish_with_a_persona() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("project");
    std::fs::create_dir(&root).expect("root");
    let mut config = ToolConfig::new(&root, dir.path().join("spill"));
    config.session_url = Some("http://127.0.0.1/api/sessions/s1".into());
    let server = McpServer::new(Arc::new(Toolbox::new(config).expect("toolbox")));
    let tools = server.with_descriptions(prompt_descriptions()).tools();
    let spawn = tools
        .iter()
        .find(|tool| tool.name == "spawn")
        .expect("spawn");
    let schema = schema(spawn);
    let mut values = BTreeSet::new();
    enum_values(&schema, &mut values);
    assert!(values.contains("goldfish"), "{values:?}");
    assert!(
        schema["properties"]["persona"].is_object(),
        "spawn has no persona property: {schema}"
    );
    assert_eq!(
        schema["properties"]["batch"]["type"], "string",
        "spawn has no batch property: {schema}"
    );
}

/// Every catalogue row, in table order; the role test below asserts the set.
const CATALOGUE: [&str; 21] = [
    "spawn",
    "steer",
    "stop",
    "result",
    "submit",
    "read",
    "grep",
    "edit",
    "bash",
    "background",
    "write",
    "find",
    "websearch",
    "skill_search",
    "retry_call",
    "execute",
    "compress",
    "decompress",
    "search_context",
    "acp_status",
    "build",
];

/// Captured from `Toolbox::denied_reason` (5 roles × 21 names) before the catalogue replaced it.
const LEGACY_DENIED: [(Role, &[&str]); 5] = [
    (Role::Elephant, &[]),
    (
        Role::Reviewer,
        &["spawn", "steer", "stop", "result", "edit", "build"],
    ),
    (
        Role::Scout,
        &["spawn", "steer", "stop", "result", "edit", "write", "build"],
    ),
    (Role::Worker, &["spawn", "steer", "stop", "result", "build"]),
    (
        Role::Goldfish,
        &[
            "spawn",
            "steer",
            "stop",
            "result",
            "edit",
            "bash",
            "background",
            "write",
            "skill_search",
            "retry_call",
            "execute",
            "compress",
            "decompress",
            "search_context",
            "acp_status",
            "build",
        ],
    ),
];

fn names(tools: &[Tool]) -> BTreeSet<String> {
    tools.iter().map(|tool| tool.name.to_string()).collect()
}

fn expected_advertised(state: Availability) -> BTreeSet<String> {
    toolset::mcp()
        .filter(|entry| toolset::available(entry.name, state))
        .filter(|entry| match entry.advertise {
            Advertise::Always => true,
            Advertise::Never => false,
            Advertise::WhenMissing(other) => !toolset::available(other, state),
        })
        .map(|entry| entry.name.to_string())
        .collect()
}

#[test]
fn every_catalogue_entry_has_a_prompt_id() {
    let mut failures = Vec::new();
    for entry in toolset::ALL
        .iter()
        .filter(|e| e.surface != Surface::Internal)
    {
        if !prompts::PROMPT_IDS.contains(&entry.prompt) {
            failures.push(format!(
                "{} has no prompt id {:?}",
                entry.name, entry.prompt
            ));
        } else if prompts::default_text(entry.prompt).trim().is_empty() {
            failures.push(format!("{} has an empty default text", entry.name));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_catalogue_role_mask_matches_the_legacy_deny_table() {
    let mut failures = Vec::new();
    for (role, denied) in LEGACY_DENIED {
        for name in CATALOGUE {
            let allowed = toolset::allows(name, role);
            let legacy_allowed = !denied.contains(&name);
            if allowed != legacy_allowed {
                failures.push(format!(
                    "{role:?} {name}: catalogue allows={allowed}, denied_reason allowed={legacy_allowed}"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn every_catalogue_schema_parses_and_advertises_under_its_rule() {
    let mut failures = Vec::new();
    for entry in toolset::mcp() {
        match toolset::schema_json(entry.name) {
            None => failures.push(format!("{} has no parsed schema", entry.name)),
            Some(schema) if schema["type"] != "object" || !schema["properties"].is_object() => {
                failures.push(format!("{} schema is not an object schema", entry.name));
            }
            Some(_) => {}
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));

    let plain = Availability {
        role: Role::Elephant,
        session: false,
    };
    let standard = names(&advertised());
    assert_eq!(standard, expected_advertised(plain));
    assert!(
        !standard.contains("find"),
        "find hides while execute is there"
    );

    let goldfish = names(&goldfish_advertised());
    let goldfish_state = Availability {
        role: Role::Goldfish,
        ..plain
    };
    assert_eq!(goldfish, expected_advertised(goldfish_state));
    assert!(
        goldfish.contains("find"),
        "a goldfish has no execute: {goldfish:?}"
    );
}

#[tokio::test]
async fn build_is_never_advertised() {
    let build: &Entry = toolset::get("build").expect("build is a catalogue row");
    assert_eq!(build.surface, Surface::Internal);
    assert_eq!(build.advertise, Advertise::Never);
    assert!(!names(&advertised()).contains("build"));
    assert!(!toolset::proxy().any(|entry| entry.name == "build"));

    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("project");
    std::fs::create_dir(&root).expect("root");
    let toolbox = Toolbox::new(ToolConfig::new(&root, dir.path().join("spill"))).expect("toolbox");
    let error = toolbox
        .call_inner("build", &Value::Null)
        .await
        .expect_err("build needs a Session");
    assert!(
        error.to_string().contains("requires a daemon Session"),
        "{error}"
    );
}

#[tokio::test]
async fn a_switched_off_tool_is_refused_on_every_path() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("project");
    std::fs::create_dir(&root).expect("root");
    let config = ToolConfig {
        subagent_role: Some("goldfish".into()),
        ..ToolConfig::new(&root, dir.path().join("spill"))
    };
    let toolbox = Toolbox::new(config).expect("toolbox");
    let args = serde_json::json!({"code": "print(1)"});
    for error in [
        toolbox
            .call("execute", &args)
            .await
            .expect_err("goldfish lacks execute"),
        toolbox
            .call_inner("execute", &args)
            .await
            .expect_err("goldfish lacks execute"),
    ] {
        assert_eq!(
            error.to_string(),
            "execute is unavailable to goldfish Sessions"
        );
    }
}

#[test]
fn no_crate_keeps_a_second_tool_table() {
    const GOLDFISH_TABLE: &str = concat!("GOLDFISH", "_TOOLS");
    let lib = include_str!("../src/lib.rs");
    assert!(
        !lib.contains(GOLDFISH_TABLE),
        "tools/src/lib.rs keeps a goldfish table; `toolset::allows(name, Role::Goldfish)` is the gate"
    );
}

fn execute_only(subagent_role: Option<&str>) -> Vec<Tool> {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("project");
    std::fs::create_dir(&root).expect("root");
    let config = ToolConfig {
        project_env: [("EL_EXECUTE_ONLY".to_string(), "1".to_string())].into(),
        subagent_role: subagent_role.map(str::to_string),
        session_url: Some("http://127.0.0.1:1".to_string()),
        ..ToolConfig::new(&root, dir.path().join("spill"))
    };
    let toolbox = Toolbox::new(config).expect("toolbox");
    McpServer::new(Arc::new(toolbox))
        .with_descriptions(prompt_descriptions())
        .tools()
}

#[test]
fn execute_only_declares_execute_and_a_subagent_submit_alone() {
    let main = execute_only(None);
    assert_eq!(names(&main), BTreeSet::from(["execute".to_string()]));
    let text = description(&main[0]);
    assert!(text.contains("tools.help"), "{text}");
    assert!(text.contains("tools.edit"), "{text}");

    let worker = execute_only(Some("worker"));
    assert_eq!(
        names(&worker),
        BTreeSet::from(["execute".to_string(), "submit".to_string()])
    );

    let goldfish = execute_only(Some("goldfish"));
    assert!(names(&goldfish).contains("read"), "{:?}", names(&goldfish));
}

#[test]
fn execute_demands_an_intent_comment_as_the_first_line() {
    for tools in [advertised(), execute_only(None)] {
        let execute = tools
            .iter()
            .find(|tool| tool.name == "execute")
            .expect("execute");
        let text = description(execute);
        assert!(
            text.contains("Start every `code` with one `# ` comment line"),
            "{text}"
        );
    }
}
