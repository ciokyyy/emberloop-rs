use serde_json::{Map, Value};
use std::path::Path;
use std::sync::Mutex;

static WRITE: Mutex<()> = Mutex::new(());

fn locked() -> std::sync::MutexGuard<'static, ()> {
    WRITE.lock().unwrap_or_else(|poison| poison.into_inner())
}

pub fn read(file: &Path) -> Result<Value, String> {
    match std::fs::read_to_string(file) {
        Ok(text) => serde_json::from_str(&text)
            .map_err(|error| format!("{} is not JSON: {error}", file.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(serde_json::json!({})),
        Err(error) => Err(format!("{}: {error}", file.display())),
    }
}

pub fn update<T>(
    file: &Path,
    change: impl FnOnce(&mut Map<String, Value>) -> Result<T, String>,
) -> Result<T, String> {
    let _guard = locked();
    let mut config = read(file)?;
    let servers = config
        .as_object_mut()
        .and_then(|root| {
            root.entry("mcpServers")
                .or_insert_with(|| serde_json::json!({}))
                .as_object_mut()
        })
        .ok_or_else(|| format!("{}: mcpServers is not an object", file.display()))?;
    let value = change(servers)?;
    write_locked(file, &config).map_err(|error| format!("{}: {error}", file.display()))?;
    Ok(value)
}

pub fn write(file: &Path, config: &Value) -> std::io::Result<()> {
    let _guard = locked();
    write_locked(file, config)
}

fn write_locked(file: &Path, config: &Value) -> std::io::Result<()> {
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(config)?;
    let tmp = file.with_extension(format!("tmp.{}", std::process::id()));
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::tempdir;

    #[test]
    fn an_update_keeps_other_entries_and_unknown_keys() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("mcp.json");
        std::fs::write(
            &file,
            json!({"theme": "dark", "mcpServers": {
                "keep": {"command": "x", "hand-written": true},
                "change": {"command": "old"}
            }})
            .to_string(),
        )
        .unwrap();

        update(&file, |servers| {
            servers.insert("change".into(), json!({"command": "new"}));
            servers.insert("added".into(), json!({"url": "https://box/mcp"}));
            Ok(())
        })
        .unwrap();

        let config: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(config["theme"], "dark");
        assert_eq!(config["mcpServers"]["keep"]["hand-written"], true);
        assert_eq!(config["mcpServers"]["change"]["command"], "new");
        assert_eq!(config["mcpServers"]["added"]["url"], "https://box/mcp");
    }

    #[test]
    fn a_failed_change_writes_nothing() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("mcp.json");
        let before = json!({"mcpServers": {"box": {"url": "https://box/mcp"}}});
        std::fs::write(&file, before.to_string()).unwrap();

        let outcome: Result<(), String> = update(&file, |_| Err("refused".into()));
        assert_eq!(outcome, Err("refused".into()));
        let config: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(config, before);
    }

    #[test]
    fn an_unreadable_file_is_an_error_and_stays_untouched() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("mcp.json");
        let broken = [0xff, 0xfe];
        std::fs::write(&file, broken).unwrap();

        assert!(read(&file).is_err());
        assert!(update(&file, |_| Ok(())).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), broken);
    }
}
