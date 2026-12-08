#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The daemon owns the shared MCP host: `mcp_tool_config` points a Session's tool process at it,
//! and the idle reaper stops a shared server nobody called for ten minutes.
use std::collections::BTreeMap;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::time::{Duration, Instant};

use emberloop_daemon::{mcp_tool_config, Config, Daemon};
use serde_json::json;
use tools::mcp_host::McpHost;

const FAKE_MCP: &str = r#"
import json, os, sys
open(os.environ["FAKE_MCP_PID_FILE"], "w").write(str(os.getpid()))
for line in sys.stdin:
    message = json.loads(line)
    method = message.get("method")
    if method == "initialize":
        result = {"protocolVersion": "2024-11-05", "capabilities": {"tools": {}}, "serverInfo": {"name": "fake", "version": "0"}}
    elif method == "tools/list":
        result = {"tools": [{"name": "ping", "description": "Ping.", "inputSchema": {"type": "object"}}]}
    elif method == "tools/call":
        result = {"content": [{"type": "text", "text": "pong"}], "isError": False}
    else:
        continue
    print(json.dumps({"jsonrpc": "2.0", "id": message["id"], "result": result}), flush=True)
"#;

fn config(dir: &Path) -> Config {
    Config {
        port: 0,
        host: "127.0.0.1".to_string(),
        data_root: dir.join("data"),
        config_root: dir.join("config"),
        global_skills: dir.join("home/.agents/skills"),
        upstream: None,
        allow_remote: false,
        idle_timeout: emberloop_daemon::idle::DEFAULT_IDLE_TIMEOUT,
        base_url: None,
    }
}

#[test]
fn mcp_tool_config_derives_the_host_url_from_the_session_url() {
    std::env::set_var(
        "EMBERLOOP_SESSION_URL",
        "http://127.0.0.1:9/api/sessions/s1",
    );
    let dir = tempfile::tempdir().unwrap();
    let config = mcp_tool_config(
        dir.path().to_path_buf(),
        dir.path().to_path_buf(),
        dir.path(),
        None,
        None,
    );
    std::env::remove_var("EMBERLOOP_SESSION_URL");
    assert_eq!(
        config.session_url.as_deref(),
        Some("http://127.0.0.1:9/api/sessions/s1")
    );
    assert_eq!(
        config.mcp_host_url.as_deref(),
        Some("http://127.0.0.1:9/api/sessions/s1/mcp")
    );
}

#[tokio::test]
async fn the_idle_reaper_stops_a_shared_server() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("fake-mcp.py");
    std::fs::write(&script, FAKE_MCP).unwrap();
    let pid_file = dir.path().join("server.pid");
    std::fs::create_dir_all(dir.path().join("config")).unwrap();
    std::fs::write(
        dir.path().join("config/mcp.json"),
        json!({"mcpServers": {"shared": {
            "command": "python3",
            "args": [script.display().to_string()],
            "env": {"FAKE_MCP_PID_FILE": pid_file.display().to_string()},
        }}})
        .to_string(),
    )
    .unwrap();
    let daemon = Daemon::open(config(dir.path())).await.unwrap();
    let root = dir.path().join("project");
    std::fs::create_dir_all(&root).unwrap();

    let answer = daemon
        .mcp_host
        .call(
            &root,
            &[],
            "shared.ping",
            &json!({}),
            None,
            &BTreeMap::new(),
        )
        .await
        .unwrap();
    assert_eq!(answer, "pong");
    assert_eq!(
        std::fs::read_dir(dir.path().join("data/mcp-host"))
            .unwrap()
            .count(),
        1,
        "a shared server writes one record"
    );
    let pid: i32 = std::fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(Path::new(&format!("/proc/{pid}")).exists());

    let stopped = daemon
        .mcp_host
        .stop_idle(Instant::now() + Duration::from_secs(700))
        .await;
    assert_eq!(stopped, 1);
    let mut ticks = tokio::time::interval(Duration::from_millis(25));
    for _ in 0..40 {
        if !Path::new(&format!("/proc/{pid}")).exists() {
            break;
        }
        ticks.tick().await;
    }
    assert!(!Path::new(&format!("/proc/{pid}")).exists());
    assert_eq!(
        std::fs::read_dir(dir.path().join("data/mcp-host"))
            .unwrap()
            .count(),
        0,
        "a stopped server leaves no record"
    );
}

fn boot_id() -> String {
    std::fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .unwrap()
        .trim()
        .to_string()
}

fn start_time(pid: u32) -> String {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
    let after_comm = &stat[stat.rfind(')').unwrap() + 1..];
    after_comm.split_whitespace().nth(19).unwrap().to_string()
}

#[tokio::test]
async fn adoption_kills_a_recorded_group_and_ignores_a_record_whose_start_time_differs() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let records = data.join("mcp-host");
    std::fs::create_dir_all(&records).unwrap();
    let mut orphan = std::process::Command::new("sleep")
        .arg("30")
        .process_group(0)
        .spawn()
        .unwrap();
    let mut alive = std::process::Command::new("sleep")
        .arg("30")
        .process_group(0)
        .spawn()
        .unwrap();
    let record = |pid: u32, start: &str| {
        json!({"pid": pid, "startTime": start, "bootId": boot_id()}).to_string()
    };
    std::fs::write(
        records.join(format!("{}.json", orphan.id())),
        record(orphan.id(), &start_time(orphan.id())),
    )
    .unwrap();
    std::fs::write(
        records.join(format!("{}.json", alive.id())),
        record(alive.id(), "1"),
    )
    .unwrap();

    McpHost::adopt_orphans(&data);

    let proc_dir = format!("/proc/{}", orphan.id());
    let mut ticks = tokio::time::interval(Duration::from_millis(25));
    let mut reaped = false;
    for _ in 0..40 {
        if !Path::new(&proc_dir).exists() {
            reaped = true;
            break;
        }
        ticks.tick().await;
    }
    assert!(
        reaped,
        "the recorded orphan is killed and reaped, not left as a zombie"
    );
    let _ = orphan.wait();
    assert!(
        alive.try_wait().unwrap().is_none(),
        "a record whose start time differs is left alone"
    );
    assert_eq!(
        std::fs::read_dir(&records).unwrap().count(),
        0,
        "every record is deleted"
    );
    let _ = alive.kill();
    let _ = alive.wait();
}
