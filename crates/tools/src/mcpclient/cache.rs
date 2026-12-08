//! <config root>/mcp-cache/<server>.json: the tools a server listed last time, so
//! listing a Session's tools starts no server. Regenerable: delete a file to refresh it.
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use rmcp::model::Tool;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::Entry;

#[derive(Deserialize, Serialize)]
struct Cached {
    key: String,
    tools: Vec<Tool>,
}

/// The bytes `key` hashes: the entry fields and Project env that change a server's list,
/// plus the executable's mtime. `setup` is left out; its effect shows at the next connect.
fn material(entry: &Entry, project_env: &BTreeMap<String, String>) -> String {
    let command = entry.command.as_deref().unwrap_or_default();
    serde_json::json!({
        "command": entry.command,
        "args": entry.args,
        "env": entry.env,
        "project_env": project_env,
        "headers": entry.headers,
        "include": entry.include,
        "exclude": entry.exclude,
        "url": entry.url,
        "transport": entry.transport,
        "mtime": executable_mtime(command),
    })
    .to_string()
}

pub(super) fn key(entry: &Entry, project_env: &BTreeMap<String, String>) -> String {
    hex::encode(Sha256::digest(material(entry, project_env)))
}

/// The cached list for `server` under `key`; missing, unparsable or stale is `None`.
pub(super) fn load(dir: &Path, server: &str, key: &str) -> Option<Vec<Tool>> {
    let text = fs::read_to_string(dir.join(format!("{server}.json"))).ok()?;
    let cached: Cached = serde_json::from_str(&text).ok()?;
    (cached.key == key).then_some(cached.tools)
}

/// Writes `tools` for `server`, through a temp file and a rename.
pub(super) fn store(dir: &Path, server: &str, key: &str, tools: &[Tool]) {
    if let Err(error) = write(dir, server, key, tools) {
        eprintln!("mcp server {server:?}: cannot cache its tool list: {error}");
    }
}

/// Stores `tools` unless the file already holds this list; a connect that lists a new set
/// keeps the cache current.
pub(super) fn remember(dir: &Path, server: &str, key: &str, tools: &[Tool]) {
    if load(dir, server, key).as_deref() != Some(tools) {
        store(dir, server, key, tools);
    }
}

fn write(dir: &Path, server: &str, key: &str, tools: &[Tool]) -> std::io::Result<()> {
    let cached = Cached {
        key: key.to_string(),
        tools: tools.to_vec(),
    };
    let text = serde_json::to_string(&cached).map_err(std::io::Error::other)?;
    fs::create_dir_all(dir)?;
    let path = dir.join(format!("{server}.json"));
    let temp = path.with_extension(format!("tmp.{}", std::process::id()));
    fs::write(&temp, text)?;
    fs::rename(temp, path)
}

/// The mtime in seconds of `command`'s executable, or 0 when it does not resolve.
fn executable_mtime(command: &str) -> u64 {
    let Some(path) = resolve(command) else {
        return 0;
    };
    fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_secs())
}

/// A name with a `/` is used as is; a bare name resolves through `PATH`.
fn resolve(command: &str) -> Option<PathBuf> {
    if command.is_empty() {
        return None;
    }
    if command.contains('/') {
        return Some(PathBuf::from(command));
    }
    let dirs = std::env::var_os("PATH")?;
    std::env::split_paths(&dirs)
        .map(|dir| dir.join(command))
        .find(|candidate| candidate.is_file())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::{Duration, UNIX_EPOCH};

    use serde_json::{json, Map, Value};
    use tempfile::TempDir;

    use super::*;

    fn entry(value: Value) -> Entry {
        serde_json::from_value(value).expect("entry")
    }

    fn tool(name: &str) -> Tool {
        Tool::new(name.to_string(), format!("{name}."), Arc::new(Map::new()))
    }

    fn dir() -> TempDir {
        tempfile::tempdir().expect("tempdir")
    }

    #[test]
    fn a_missing_unparsable_or_mismatched_cache_is_a_miss() {
        let dir = dir();
        let path = dir.path().join("jobs.json");
        assert_eq!(load(dir.path(), "jobs", "k"), None, "missing file");

        fs::write(&path, "{not json").expect("write");
        assert_eq!(load(dir.path(), "jobs", "k"), None, "unparsable file");

        fs::write(&path, json!({"key": "other", "tools": []}).to_string()).expect("write");
        assert_eq!(load(dir.path(), "jobs", "k"), None, "another entry's list");
    }

    #[test]
    fn a_stored_list_loads_back_and_an_empty_list_is_a_hit() {
        let dir = dir();
        let tools = vec![tool("list_jobs"), tool("run_job")];
        store(dir.path(), "jobs", "k", &tools);
        assert_eq!(load(dir.path(), "jobs", "k"), Some(tools));

        store(dir.path(), "quiet", "k", &[]);
        assert_eq!(load(dir.path(), "quiet", "k"), Some(Vec::new()));
    }

    #[test]
    fn the_key_changes_with_every_keyed_field() {
        let base = json!({
            "command": "probe",
            "args": ["--a"],
            "env": {"A": "1"},
            "headers": {"x-key": "v"},
            "include": ["one"],
            "exclude": ["two"],
            "url": null,
            "transport": "http",
        });
        let variants = [
            ("command", json!({"command": "other-probe"})),
            ("args", json!({"args": ["--a", "--b"]})),
            ("env", json!({"env": {"A": "2"}})),
            ("headers", json!({"headers": {"x-key": "w"}})),
            ("include", json!({"include": []})),
            ("exclude", json!({"exclude": []})),
            ("url", json!({"url": "https://example.com/mcp"})),
            ("transport", json!({"transport": "sse"})),
        ];
        let first = key(&entry(base.clone()), &BTreeMap::new());
        for (field, change) in variants {
            let mut changed = base.clone();
            for (key, value) in change.as_object().expect("object") {
                changed[key] = value.clone();
            }
            assert_ne!(
                key(&entry(changed), &BTreeMap::new()),
                first,
                "changing {field} must miss the cache"
            );
        }
    }

    #[test]
    fn the_key_changes_with_the_executable_mtime() {
        let dir = dir();
        let binary: PathBuf = dir.path().join("probe");
        fs::write(&binary, "#!/bin/sh\n").expect("write");
        let entry = entry(json!({"command": binary.to_string_lossy()}));
        let before = key(&entry, &BTreeMap::new());

        let later = UNIX_EPOCH + Duration::from_secs(2_000_000_000);
        let file = fs::File::options().write(true).open(&binary).expect("open");
        file.set_times(fs::FileTimes::new().set_modified(later))
            .expect("mtime");
        assert_ne!(
            key(&entry, &BTreeMap::new()),
            before,
            "a rebuilt binary relists"
        );

        let missing = key(
            &self::entry(json!({"command": "/nonexistent/emberloop-probe"})),
            &BTreeMap::new(),
        );
        assert_eq!(
            missing,
            key(
                &self::entry(json!({"command": "/nonexistent/emberloop-probe"})),
                &BTreeMap::new()
            ),
            "an executable that does not resolve contributes a fixed 0"
        );
    }

    #[test]
    fn the_key_changes_with_the_project_env() {
        let entry = entry(json!({"command": "probe"}));
        assert_ne!(
            key(
                &entry,
                &BTreeMap::from([("A".to_string(), "1".to_string())])
            ),
            key(
                &entry,
                &BTreeMap::from([("A".to_string(), "2".to_string())])
            ),
            "a Project env change must miss the cache"
        );
    }

    #[test]
    fn the_transport_encoding_is_fixed() {
        let http = material(
            &entry(json!({"url": "https://example.com/mcp"})),
            &BTreeMap::new(),
        );
        assert!(http.contains("\"transport\":\"http\""), "{http}");
        let sse = material(
            &entry(json!({"url": "https://example.com/mcp", "transport": "sse"})),
            &BTreeMap::new(),
        );
        assert!(sse.contains("\"transport\":\"sse\""), "{sse}");
    }
}
