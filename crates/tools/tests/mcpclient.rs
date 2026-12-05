#![allow(clippy::unwrap_used, clippy::expect_used)]
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tempfile::TempDir;
use tools::mcpclient::McpRegistry;
use tools::{ToolConfig, Toolbox};

struct Fixture {
    _dir: TempDir,
    root: PathBuf,
    mcp: PathBuf,
}

fn setup() -> Fixture {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("project");
    fs::create_dir(&root).expect("project root");
    let mcp = dir.path().join("mcp.json");
    Fixture {
        _dir: dir,
        root,
        mcp,
    }
}

/// A Toolbox whose `<config root>/mcp.json` holds `servers`.
fn toolbox_with(fixture: &Fixture, servers: Value) -> Arc<Toolbox> {
    fs::write(&fixture.mcp, json!({ "mcpServers": servers }).to_string()).expect("mcp config");
    let config = ToolConfig {
        mcp_file: Some(fixture.mcp.clone()),
        ..ToolConfig::new(&fixture.root, fixture.root.join("spill"))
    };
    Arc::new(Toolbox::new(config).expect("toolbox"))
}

fn fake(name: &str, extra: Value) -> Value {
    let mut entry = json!({ "command": env!("CARGO_BIN_EXE_fake-mcp") });
    let object = entry.as_object_mut().expect("object");
    for (key, value) in extra.as_object().expect("extra object") {
        object.insert(key.clone(), value.clone());
    }
    json!({ name: entry })
}

fn fake_tools(tools: &[(&str, &str)]) -> String {
    let list: Vec<Value> = tools
        .iter()
        .map(|(name, description)| {
            json!({"name": name, "description": description, "inputSchema": {"type": "object"}})
        })
        .collect();
    Value::Array(list).to_string()
}

fn starts(log: &Path) -> usize {
    fs::read_to_string(log)
        .map(|text| text.lines().count())
        .unwrap_or(0)
}

fn cached(fixture: &Fixture, server: &str) -> PathBuf {
    fixture
        .mcp
        .parent()
        .expect("config dir")
        .join("mcp-cache")
        .join(format!("{server}.json"))
}

fn logged_fake(log: &Path, tools: &[(&str, &str)]) -> Value {
    fake(
        "fake",
        json!({
            "env": {
                "FAKE_MCP_START_LOG": log.to_string_lossy(),
                "FAKE_MCP_TOOLS": fake_tools(tools),
            },
        }),
    )
}

#[tokio::test]
async fn figcraft_refuses_a_detached_document_without_a_live_server() {
    let fixture = setup();
    let toolbox = toolbox_with(&fixture, fake("figcraft", json!({})));
    let error = toolbox
        .call("figcraft.inspect_document", &json!({}))
        .await
        .unwrap_err();
    assert!(
        error.to_string().contains("FigCraft live server"),
        "{error}"
    );
}

#[tokio::test]
async fn a_server_starts_in_the_project_root() {
    let fixture = setup();
    let toolbox = toolbox_with(
        &fixture,
        fake(
            "fake",
            json!({"env": {"FAKE_MCP_TOOLS": fake_tools(&[("pwd", "Where am I?")])}}),
        ),
    );

    let output = toolbox.call("fake.pwd", &json!({})).await.expect("pwd");
    let expected = fs::canonicalize(&fixture.root).expect("canonical root");
    assert_eq!(
        output,
        expected.to_string_lossy(),
        "auto-index needs this cwd"
    );
}

#[tokio::test]
async fn setup_commands_run_before_the_server_starts() {
    let fixture = setup();
    let log = fixture.root.join("setup.log");
    let toolbox = toolbox_with(
        &fixture,
        fake(
            "graph",
            json!({
                "env": {"FAKE_MCP_SETUP_LOG": log.to_string_lossy()},
                "setup": [["config", "set", "auto_index", "true"],
                          ["config", "set", "ignore_worktrees", "true"]],
            }),
        ),
    );

    toolbox
        .call("graph.echo", &json!({"x": 1}))
        .await
        .expect("call after setup");
    let written = fs::read_to_string(&log).expect("setup log");
    assert_eq!(
        written, "set auto_index true\nset ignore_worktrees true\n",
        "each setup argv tail reaches the binary in order"
    );
}

/// A fake `npx` and a fake native `codebase-memory-mcp`, both the scripted server, in `dir`.
#[cfg(unix)]
fn fake_graph_binaries(dir: &Path) -> PathBuf {
    fs::create_dir_all(dir).expect("bin dir");
    let server = PathBuf::from(env!("CARGO_BIN_EXE_fake-mcp"));
    std::os::unix::fs::symlink(&server, dir.join("codebase-memory-mcp")).expect("native link");
    let npx = dir.join("npx");
    std::os::unix::fs::symlink(&server, &npx).expect("npx link");
    npx
}

#[cfg(unix)]
#[tokio::test]
async fn the_graph_setup_runs_once_for_a_cache_dir_across_sessions() {
    let fixture = setup();
    let log = fixture.root.join("setup.log");
    let cache = fixture.root.parent().expect("parent").join("cache");
    let servers = fake(
        "graph",
        json!({
            "env": {
                "FAKE_MCP_SETUP_LOG": log.to_string_lossy(),
                "CBM_CACHE_DIR": cache.to_string_lossy(),
            },
            "setup": [["config", "set", "auto_index", "true"]],
        }),
    );
    for _session in 0..2 {
        let toolbox = toolbox_with(&fixture, servers.clone());
        toolbox
            .call("graph.echo", &json!({"x": 1}))
            .await
            .expect("graph call");
    }
    let written = fs::read_to_string(&log).expect("setup log");
    assert_eq!(
        written, "set auto_index true\n",
        "setup ran once, not per Session"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn the_npx_fallback_launches_the_native_binary_when_it_is_installed() {
    let fixture = setup();
    let bin = fixture.root.parent().expect("parent").join("bin");
    let npx = fake_graph_binaries(&bin);
    let argv = fixture.root.parent().expect("parent").join("argv.log");
    fs::write(
        &fixture.mcp,
        json!({"mcpServers": {"graph": {
            "command": npx.to_string_lossy(),
            "args": ["-y", "codebase-memory-mcp@0.12.1"],
            "env": {"FAKE_MCP_ARGV_LOG": argv.to_string_lossy()},
            "include": ["echo"],
        }}})
        .to_string(),
    )
    .expect("mcp config");
    let config = ToolConfig {
        mcp_file: Some(fixture.mcp.clone()),
        bin_dirs: vec![bin],
        ..ToolConfig::new(&fixture.root, fixture.root.join("spill"))
    };
    let toolbox = Toolbox::new(config).expect("toolbox");
    toolbox
        .call("graph.echo", &json!({"x": 1}))
        .await
        .expect("graph call");
    let launched = fs::read_to_string(&argv).expect("argv log");
    assert_eq!(launched, "", "the native binary runs with no npx arguments");
}

#[cfg(unix)]
#[tokio::test]
async fn a_dropped_server_takes_its_process_group_with_it() {
    let fixture = setup();
    let pid_file = fixture.root.parent().expect("parent").join("child.pid");
    let toolbox = toolbox_with(
        &fixture,
        fake(
            "graph",
            json!({"env": {"FAKE_MCP_CHILD_PID_FILE": pid_file.to_string_lossy()}}),
        ),
    );
    toolbox
        .call("graph.echo", &json!({"x": 1}))
        .await
        .expect("graph call");
    let pid: i32 = fs::read_to_string(&pid_file)
        .expect("child pid")
        .trim()
        .parse()
        .expect("pid");
    drop(toolbox);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while !is_dead(pid) && std::time::Instant::now() < deadline {
        std::thread::yield_now();
    }
    let dead = is_dead(pid);
    let _ = std::process::Command::new("kill")
        .args(["-9", &pid.to_string()])
        .status();
    assert!(dead, "the server's child {pid} outlived its tool server");
}

/// Gone from /proc, or a zombie nobody reaped: the process has exited.
#[cfg(unix)]
fn is_dead(pid: i32) -> bool {
    match fs::read_to_string(format!("/proc/{pid}/stat")) {
        Err(_) => true,
        Ok(stat) => stat
            .rsplit_once(')')
            .and_then(|(_, rest)| rest.trim_start().chars().next())
            .is_some_and(|state| state == 'Z'),
    }
}

#[tokio::test]
async fn mcp_config_exposes_included_tools_only() {
    let fixture = setup();
    let toolbox = toolbox_with(
        &fixture,
        fake(
            "fake",
            json!({
                "include": ["echo"],
                "env": {"FAKE_MCP_TOOLS": fake_tools(&[("echo", "Echo."), ("secret", "Hide me.")])},
            }),
        ),
    );

    let tools = toolbox.mcp_tools().await.expect("tools");
    let names: Vec<&str> = tools.iter().map(|tool| tool.call_name.as_str()).collect();
    assert_eq!(names, vec!["fake.echo"], "got {names:?}");
    assert_eq!(tools[0].description, "Echo.");
}

#[tokio::test]
async fn a_cached_tool_list_lists_the_server_without_starting_it() {
    let fixture = setup();
    let log = fixture.root.parent().expect("parent").join("starts.log");
    let servers = logged_fake(&log, &[("ping", "Answer.")]);

    let first = toolbox_with(&fixture, servers.clone());
    let names: Vec<String> = first
        .mcp_tools()
        .await
        .expect("tools")
        .iter()
        .map(|tool| tool.call_name.clone())
        .collect();
    assert_eq!(names, vec!["fake.ping"], "the first listing connected");
    assert_eq!(starts(&log), 1, "a cold listing starts the server once");
    assert!(cached(&fixture, "fake").is_file(), "the list was cached");
    drop(first);

    let second = toolbox_with(&fixture, servers);
    let names: Vec<String> = second
        .mcp_tools()
        .await
        .expect("tools")
        .iter()
        .map(|tool| tool.call_name.clone())
        .collect();
    assert_eq!(names, vec!["fake.ping"], "a cached list still lists");
    assert_eq!(
        starts(&log),
        1,
        "the second listing answered from the cache"
    );
}

#[tokio::test]
async fn a_changed_entry_lists_the_server_again() {
    let fixture = setup();
    let log = fixture.root.parent().expect("parent").join("starts.log");
    let plain = logged_fake(&log, &[("ping", "Answer.")]);
    toolbox_with(&fixture, plain)
        .mcp_tools()
        .await
        .expect("tools");
    assert_eq!(starts(&log), 1);

    let mut changed = logged_fake(&log, &[("ping", "Answer.")]);
    changed["fake"]["args"] = json!(["--changed"]);
    let names: Vec<String> = toolbox_with(&fixture, changed)
        .mcp_tools()
        .await
        .expect("tools")
        .iter()
        .map(|tool| tool.call_name.clone())
        .collect();
    assert_eq!(names, vec!["fake.ping"], "the changed entry listed again");
    assert_eq!(starts(&log), 2, "a changed key is a cache miss");
}

#[tokio::test]
async fn a_connect_with_a_different_list_rewrites_the_cache() {
    let fixture = setup();
    let log = fixture.root.parent().expect("parent").join("starts.log");
    let servers = logged_fake(&log, &[("ping", "Answer.")]);
    toolbox_with(&fixture, servers.clone())
        .mcp_tools()
        .await
        .expect("tools");

    let path = cached(&fixture, "fake");
    let mut stale: Value =
        serde_json::from_str(&fs::read_to_string(&path).expect("cache")).expect("json");
    stale["tools"] = json!([
        {"name": "old", "description": "Gone.", "inputSchema": {"type": "object"}},
    ]);
    fs::write(&path, stale.to_string()).expect("stale cache");

    toolbox_with(&fixture, servers)
        .call("fake.ping", &json!({}))
        .await
        .expect("call");
    let rewritten: Value =
        serde_json::from_str(&fs::read_to_string(&path).expect("cache")).expect("json");
    assert_eq!(
        rewritten["tools"][0]["name"], "ping",
        "the connect stored the list the server answered with"
    );
    assert_eq!(starts(&log), 2, "the call started the server");
}

#[tokio::test]
async fn an_invalid_entry_lists_no_tools_even_with_a_stale_cache() {
    let fixture = setup();
    fs::create_dir_all(cached(&fixture, "web").parent().expect("cache dir")).expect("cache dir");
    fs::write(
        cached(&fixture, "web"),
        json!({"key": "stale", "tools": [
            {"name": "search", "description": "Old.", "inputSchema": {"type": "object"}},
        ]})
        .to_string(),
    )
    .expect("stale cache");

    let toolbox = toolbox_with(&fixture, json!({"web": {}}));
    let tools = toolbox.mcp_tools().await.expect("tools");
    assert!(
        tools.is_empty(),
        "an entry error is checked before the cache: {tools:?}"
    );
}

#[tokio::test]
async fn a_slow_first_listing_is_unlisted_and_caches_after_the_connect() {
    let fixture = setup();
    let log = fixture.root.parent().expect("parent").join("starts.log");
    let fast_log = fixture.root.parent().expect("parent").join("fast.log");
    let mut slow = logged_fake(&log, &[("ping", "Answer.")]);
    slow["fake"]["env"]["FAKE_MCP_DELAY_MS"] = json!("2500");
    slow["fake"]["summary"] = json!("Slow fake.");
    slow["fast"] = logged_fake(&fast_log, &[("pong", "Answer.")])["fake"].clone();
    let toolbox = toolbox_with(&fixture, slow);
    let listing = toolbox.mcp_tools_soon().await;

    let listed: Vec<&str> = listing
        .tools
        .iter()
        .map(|tool| tool.call_name.as_str())
        .collect();
    assert_eq!(listed, vec!["fast.pong"], "the fast server is listed");
    assert!(
        cached(&fixture, "fast").is_file(),
        "the fast listing wrote its cache"
    );
    let unlisted: Vec<&str> = listing
        .unlisted
        .iter()
        .map(|item| item.server.as_str())
        .collect();
    assert_eq!(unlisted, vec!["fake"], "the slow server is unlisted");
    assert!(
        listing.unlisted[0].error.is_none(),
        "a starting server is not a failure: {:?}",
        listing.unlisted[0]
    );
    assert_eq!(
        listing.servers.get("fake").map(String::as_str),
        Some("Slow fake."),
        "every enabled server keeps its summary"
    );

    toolbox
        .call("fake.ping", &json!({}))
        .await
        .expect("the call joins the connect that outlived the wait");
    assert!(
        cached(&fixture, "fake").is_file(),
        "the tracked connect stored its list"
    );
}

#[tokio::test]
async fn an_invalid_entry_is_unlisted_with_its_error() {
    let fixture = setup();
    let listing = toolbox_with(&fixture, json!({"web": {"summary": "Web."}}))
        .mcp_tools_soon()
        .await;
    assert_eq!(
        listing.servers.get("web").map(String::as_str),
        Some("Web."),
        "an invalid entry is still a listed server"
    );
    let unlisted = listing.unlisted.first().expect("unlisted");
    assert_eq!(unlisted.server, "web");
    assert!(
        unlisted
            .error
            .as_deref()
            .is_some_and(|error| error.contains("command")),
        "an invalid entry is unlisted with the reason: {unlisted:?}"
    );
}

#[tokio::test]
async fn a_zero_tool_cached_server_appears_in_servers() {
    let fixture = setup();
    let log = fixture.root.parent().expect("parent").join("starts.log");
    let mut empty = logged_fake(&log, &[]);
    empty["fake"]["summary"] = json!("Empty fake.");
    toolbox_with(&fixture, empty.clone())
        .mcp_tools()
        .await
        .expect("tools");
    assert!(cached(&fixture, "fake").is_file(), "the empty list cached");

    let listing = toolbox_with(&fixture, empty).mcp_tools_soon().await;
    assert!(
        listing.tools.is_empty(),
        "a zero-tool server lists no tools"
    );
    assert!(
        listing.unlisted.is_empty(),
        "a cached empty list is a hit: {:?}",
        listing.unlisted
    );
    assert_eq!(
        listing.servers.get("fake").map(String::as_str),
        Some("Empty fake."),
        "a zero-tool server still appears in servers()"
    );
    assert_eq!(starts(&log), 1, "the second listing started nothing");
}

#[tokio::test]
async fn mcp_call_reaches_the_server_and_returns_its_text() {
    let fixture = setup();
    let toolbox = toolbox_with(&fixture, fake("fake", json!({})));

    let out = toolbox
        .call("fake.echo", &json!({"x": 1}))
        .await
        .expect("call");
    assert_eq!(out, "echo:{\"x\":1}");

    let failed = toolbox.call("fake.broken", &json!({})).await;
    assert!(
        failed.unwrap_err().to_string().contains("boom"),
        "a tool error carries the server text"
    );
}

#[tokio::test]
async fn a_killed_server_is_started_again_for_the_next_call() {
    let fixture = setup();
    let toolbox = toolbox_with(
        &fixture,
        fake("fake", json!({"env": {"FAKE_MCP_EXIT_AFTER": "1"}})),
    );
    toolbox
        .call("fake.echo", &json!({"x": 1}))
        .await
        .expect("first call");
    let mut settle = tokio::time::interval(std::time::Duration::from_millis(25));
    for _ in 0..8 {
        settle.tick().await;
    }
    let out = toolbox
        .call("fake.echo", &json!({"x": 2}))
        .await
        .expect("a fresh server answers the next call");
    assert_eq!(out, "echo:{\"x\":2}");
}

#[tokio::test]
async fn a_killed_server_is_started_again_by_call_within() {
    let fixture = setup();
    fs::write(
        &fixture.mcp,
        json!({ "mcpServers": fake("fake", json!({"env": {"FAKE_MCP_EXIT_AFTER": "1"}})) })
            .to_string(),
    )
    .expect("mcp config");
    let registry = McpRegistry::load(&fixture.root, Some(&fixture.mcp), None);
    let budget = std::time::Duration::from_millis(2000);
    registry
        .call_within("fake.echo", &json!({"x": 1}), budget, budget)
        .await
        .expect("first call");
    let mut settle = tokio::time::interval(std::time::Duration::from_millis(25));
    for _ in 0..8 {
        settle.tick().await;
    }
    let out = registry
        .call_within("fake.echo", &json!({"x": 2}), budget, budget)
        .await
        .expect("a fresh server answers the next call");
    assert_eq!(out, "echo:{\"x\":2}");
}

#[tokio::test]
async fn a_stopped_idle_server_is_gone_and_the_next_call_starts_a_new_one() {
    let fixture = setup();
    let log = fixture.root.join("starts.log");
    let pid_file = fixture.root.join("child.pid");
    let entry = fake(
        "fake",
        json!({
            "env": {
                "FAKE_MCP_START_LOG": log.to_string_lossy(),
                "FAKE_MCP_CHILD_PID_FILE": pid_file.to_string_lossy(),
                "FAKE_MCP_TOOLS": fake_tools(&[("echo", "Echo.")]),
            }
        }),
    );
    fs::write(&fixture.mcp, json!({ "mcpServers": entry }).to_string()).expect("mcp config");
    let registry = McpRegistry::load(&fixture.root, Some(&fixture.mcp), None);
    registry.call("fake.echo", &json!({})).await.expect("call");
    assert_eq!(starts(&log), 1);

    let now = Instant::now() + Duration::from_secs(660);
    assert_eq!(registry.stop_idle(now, Duration::from_secs(600)).await, 1);
    let pid: u32 = fs::read_to_string(&pid_file)
        .expect("child pid")
        .trim()
        .parse()
        .expect("pid number");
    let mut settle = tokio::time::interval(Duration::from_millis(25));
    let mut stopped = false;
    for _ in 0..40 {
        settle.tick().await;
        if !Path::new(&format!("/proc/{pid}")).exists() {
            stopped = true;
            break;
        }
    }
    assert!(stopped, "the stopped server's process group is gone");
    assert_eq!(starts(&log), 1, "stopping starts nothing");
    registry
        .call("fake.echo", &json!({}))
        .await
        .expect("the next call starts a new server");
    assert_eq!(starts(&log), 2, "a new server answered");
}

#[tokio::test]
async fn entries_without_a_command_or_url_are_refused_and_unknown_servers_stay_unknown() {
    let fixture = setup();
    let toolbox = toolbox_with(&fixture, json!({ "web": {} }));

    let err = toolbox
        .call("web.search", &json!({}))
        .await
        .unwrap_err()
        .to_string();
    assert_eq!(err, "mcp server \"web\": give a command or a url");
    assert!(toolbox.mcp_tools().await.expect("tools").is_empty());

    let unknown = toolbox.call("nosuch.tool", &json!({})).await.unwrap_err();
    assert!(
        unknown.to_string().contains("unknown tool"),
        "got {unknown}"
    );
}

#[tokio::test]
async fn graph_calls_get_the_project_cbm_reports_for_this_root() {
    let fixture = setup();
    let projects = json!([
        {"name": "somewhere-else", "root_path": "/nope"},
        {"name": "the-project", "root_path": fixture.root.to_string_lossy()},
    ])
    .to_string();
    let toolbox = toolbox_with(
        &fixture,
        fake(
            "graph",
            json!({
                "include": ["search_graph"],
                "env": {
                    "FAKE_MCP_TOOLS": fake_tools(&[("search_graph", "Search the graph.")]),
                    "FAKE_MCP_PROJECTS": projects,
                },
            }),
        ),
    );

    let out = toolbox
        .call("graph.search_graph", &json!({"query": "auth"}))
        .await
        .expect("call");
    let arguments = out.strip_prefix("search_graph:").expect("tool name");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(arguments).expect("arguments"),
        json!({"project": "the-project", "query": "auth"})
    );
}

#[tokio::test]
async fn an_unindexed_root_falls_back_to_the_name_cbm_derives() {
    let fixture = setup();
    let expected = tools::graph::project_from_path(&fixture.root);
    let toolbox = toolbox_with(
        &fixture,
        fake(
            "graph",
            json!({
                "include": ["search_graph"],
                "env": {"FAKE_MCP_TOOLS": fake_tools(&[("search_graph", "Search the graph.")])},
            }),
        ),
    );

    let out = toolbox
        .call("graph.search_graph", &json!({"query": "auth"}))
        .await
        .expect("call");
    assert!(
        out.contains(&format!("\"project\":\"{expected}\"")),
        "{out}"
    );
}

#[tokio::test]
async fn execute_sees_mcp_tools_and_can_call_them() {
    let fixture = setup();
    let toolbox = toolbox_with(
        &fixture,
        fake(
            "graph",
            json!({
                "summary": "Code graph.",
                "include": ["search_graph", "trace_path"],
                "env": {
                    "FAKE_MCP_TOOLS": fake_tools(&[("search_graph", "Search the graph."),
                                                   ("trace_path", "Trace a path."),
                                                   ("detect_changes", "Hidden.")]),
                    "FAKE_MCP_PROJECTS": json!([{"name": "demo", "root_path": fixture.root.to_string_lossy()}]).to_string(),
                },
            }),
        ),
    );

    let out = toolbox
        .call(
            "execute",
            &json!({
                "code": "import tools\nprint(tools.servers())\nprint(tools.search_graph(query='auth'))\nprint(tools.search('graph'))"
            }),
        )
        .await
        .expect("execute");
    assert!(out.contains("graph"), "servers() lists graph: {out}");
    assert!(
        out.contains("\"project\":\"demo\""),
        "the project reaches the call: {out}"
    );
    assert!(out.contains("graph.search_graph"), "search finds it: {out}");
    assert!(!out.contains("detect_changes"), "excluded: {out}");
}

#[tokio::test]
async fn execute_gets_fast_server_tools_while_slow_server_starts_in_background() {
    let fixture = setup();
    let toolbox = toolbox_with(
        &fixture,
        json!({
            "slow": {
                "command": env!("CARGO_BIN_EXE_fake-mcp"),
                "env": {"FAKE_MCP_DELAY_MS": "2500"},
            },
            "fast": {
                "command": env!("CARGO_BIN_EXE_fake-mcp"),
                "env": {"FAKE_MCP_TOOLS": fake_tools(&[("ping", "Answer fast.")])},
            },
        }),
    );

    let started = std::time::Instant::now();
    let out = toolbox
        .call(
            "execute",
            &json!({"code": "import tools\nprint(tools.help('fast.ping'))\nprint(tools.call('fast.ping', x=1))"}),
        )
        .await
        .expect("execute");
    assert!(
        out.contains("Answer fast."),
        "execute listed the fast server's tool while the slow one started: {out}"
    );
    assert!(
        out.contains("ping:"),
        "the fast server's tool answered: {out}"
    );
    assert!(
        started.elapsed() < std::time::Duration::from_millis(2400),
        "execute waited {:?} for the slow server",
        started.elapsed()
    );
    toolbox
        .call("slow.echo", &json!({}))
        .await
        .expect("the slow server finished starting in the background");
}

#[tokio::test]
async fn execute_does_not_wait_for_a_slow_server_to_start() {
    let fixture = setup();
    let toolbox = toolbox_with(
        &fixture,
        fake("slow", json!({"env": {"FAKE_MCP_DELAY_MS": "2500"}})),
    );

    let started = std::time::Instant::now();
    let out = toolbox
        .call("execute", &json!({"code": "print(1 + 1)"}))
        .await
        .expect("execute");
    assert!(out.contains('2'), "script ran: {out}");
    assert!(
        started.elapsed() < std::time::Duration::from_millis(2400),
        "execute waited {:?} for the server",
        started.elapsed()
    );
    toolbox
        .call("slow.echo", &json!({}))
        .await
        .expect("the server keeps starting in the background");
}

#[tokio::test]
async fn a_broken_config_costs_the_mcp_tools_and_nothing_else() {
    let fixture = setup();
    fs::write(&fixture.mcp, "{not json").expect("mcp config");
    let config = ToolConfig {
        mcp_file: Some(fixture.mcp.clone()),
        ..ToolConfig::new(&fixture.root, fixture.root.join("spill"))
    };
    let toolbox = Arc::new(Toolbox::new(config).expect("toolbox"));

    assert!(toolbox.mcp_tools().await.is_err(), "the error surfaces");
    let err = toolbox
        .call("graph.search_graph", &json!({}))
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("mcp.json"), "got {err}");
    assert!(
        toolbox
            .call("bash", &json!({"command": "true"}))
            .await
            .is_ok(),
        "builtin tools still work"
    );
}

#[test]
fn project_names_follow_cbm() {
    assert_eq!(
        tools::graph::project_from_path(Path::new("/tmp/cbm-spike/tiny")),
        "tmp-cbm-spike-tiny"
    );
}
