//! The Craft MCP entries in `<config root>/mcp.json`.

use serde_json::Value;
use std::path::Path;
use tools::mcp_config;

/// Write the Craft entries into `<config root>/mcp.json` when absent; figcraft also gets its live-server env.
pub fn ensure(config_root: &Path) -> bool {
    let file = config_root.join("mcp.json");
    let mut config = match mcp_config::read(&file) {
        Ok(config) => config,
        Err(error) => {
            tracing::warn!(%error, path = %file.display(), "mcp.json is unreadable; leaving it alone");
            return false;
        }
    };
    match insert(&mut config, config_root) {
        None => false,
        Some(false) => enabled(&config),
        Some(true) => save(&file, &config) && enabled(&config),
    }
}

fn save(file: &Path, config: &Value) -> bool {
    match mcp_config::write(file, config) {
        Ok(()) => true,
        Err(error) => {
            tracing::warn!(%error, path = %file.display(), "cannot write mcp.json");
            false
        }
    }
}

fn insert(config: &mut Value, config_root: &Path) -> Option<bool> {
    let servers = config.as_object_mut().and_then(|root| {
        root.entry("mcpServers")
            .or_insert_with(|| serde_json::json!({}))
            .as_object_mut()
    });
    let Some(servers) = servers else {
        tracing::warn!("mcpServers in mcp.json is not an object; leaving it alone");
        return None;
    };
    let entry = servers
        .entry("figcraft")
        .or_insert_with(tools::figcraft::default_entry);
    let before = entry.clone();
    let env = entry
        .as_object_mut()?
        .entry("env")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()?;
    env.insert(
        "FIGCRAFT_LIVE_DIR".into(),
        serde_json::json!(config_root.join("figcraft/projects")),
    );
    env.insert(
        "FIGCRAFT_SERVER_DATA".into(),
        serde_json::json!(config_root.join("figcraft/server")),
    );
    let mut changed = *entry != before;
    for app in tools::craft::APPS {
        if !servers.contains_key(app.name) {
            servers.insert(app.name.to_string(), tools::craft::default_entry(app));
            changed = true;
        }
    }
    for name in ["figcraft", "texturecraft", "wordcraft"] {
        if let Some(entry) = servers.get_mut(name).and_then(Value::as_object_mut) {
            let args = entry.get("args");
            let roots_only = serde_json::json!([
                "mcp",
                "--automation-read-root",
                "{root}",
                "--automation-write-root",
                "{root}"
            ]);
            if args == Some(&serde_json::json!(["mcp"]))
                || (name == "figcraft" && args == Some(&roots_only))
            {
                entry.insert(
                    "args".into(),
                    serde_json::json!(tools::craft::mcp_args(name)),
                );
                changed = true;
            }
        }
    }
    Some(changed)
}

fn enabled(config: &Value) -> bool {
    config
        .pointer("/mcpServers/figcraft/enabled")
        .and_then(Value::as_bool)
        .unwrap_or(true)
}

/// Keep the native collaboration server alive for the daemon's lifetime.
pub async fn start(config_root: &Path) -> anyhow::Result<tokio::process::Child> {
    drop(std::net::TcpListener::bind("127.0.0.1:47900")?);
    let data = config_root.join("figcraft/server");
    std::fs::create_dir_all(&data)?;
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(data.join("server.log"))?;
    let mut child = tokio::process::Command::new("figcraft-server")
        .args(["serve", "--listen", "127.0.0.1:47900", "--data"])
        .arg(&data)
        .stdin(std::process::Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .kill_on_drop(true)
        .spawn()?;
    let mut readiness = tokio::time::interval(std::time::Duration::from_millis(25));
    for _ in 0..100 {
        if let Some(status) = child.try_wait()? {
            anyhow::bail!(
                "FigCraft server exited: {status}; see {}",
                data.join("server.log").display()
            );
        }
        if reqwest::get("http://127.0.0.1:47900/healthz")
            .await
            .is_ok_and(|r| r.status().is_success())
        {
            return Ok(child);
        }
        readiness.tick().await;
    }
    anyhow::bail!("FigCraft server did not become ready")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn ensure_adds_every_craft_entry_once_and_keeps_an_existing_one() {
        let dir = tempdir().unwrap();
        let config_root = dir.path();
        let file = config_root.join("mcp.json");
        std::fs::write(&file, r#"{"mcpServers":{"graph":{"command":"npx"}}}"#).unwrap();

        assert!(ensure(config_root));
        let config: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        let servers = config["mcpServers"].as_object().unwrap();
        assert!(servers.contains_key("graph"), "an existing server is kept");
        assert_eq!(config["mcpServers"]["figcraft"]["gated"], true);
        for app in tools::craft::APPS {
            assert_eq!(servers[app.name]["gated"], true, "{}", app.name);
            assert_eq!(servers[app.name]["command"], app.cli, "{}", app.name);
        }

        let first = std::fs::read_to_string(&file).unwrap();
        assert!(ensure(config_root));
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            first,
            "a second run writes nothing"
        );
    }

    #[test]
    fn ensure_gives_an_old_entry_the_automation_roots() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("mcp.json");
        std::fs::write(
            &file,
            r#"{"mcpServers":{"figcraft":{"command":"figcraft-cli","args":["mcp","--automation-read-root","{root}","--automation-write-root","{root}"]},"wordcraft":{"command":"wordcraft-cli","args":["mcp"]},"texturecraft":{"command":"texturecraft-cli","args":["mcp","--mine"]}}}"#,
        )
        .unwrap();

        assert!(ensure(dir.path()));
        let config: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(
            config["mcpServers"]["wordcraft"]["args"][3],
            "--automation-write-root"
        );
        assert_eq!(
            config["mcpServers"]["figcraft"]["args"][1],
            "--automation-read-root"
        );
        assert_eq!(
            config["mcpServers"]["figcraft"]["args"][5], "--automation-allow-server",
            "figcraft must be allowed to join the live server"
        );
        assert_eq!(
            config["mcpServers"]["texturecraft"]["args"],
            serde_json::json!(["mcp", "--mine"]),
            "an edited entry is kept"
        );
    }
}
