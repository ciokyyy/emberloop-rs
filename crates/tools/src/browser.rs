//! The browser that `agent-browser` must use, exported into every shell.
//!
//! A Session's `HOME` is a fresh pi-home, so `agent-browser` looks for its browser in an empty
//! cache, finds nothing, and every command fails with "Chrome not found" until the model gives up.
//! Resolving one executable once and exporting it makes the browser work on the first call. Chrome
//! is the default engine; obscura is opt-in with `AGENT_BROWSER_ENGINE=obscura` (ADR 0055).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Obscura rejects `AGENT_BROWSER_ARGS`, so this cap belongs to the Chrome branch alone. A page with
/// a reactive loop then hits `--max-old-space-size` instead of growing until the machine swaps.
const DEFAULT_ARGS: &str = "--js-flags=--max-old-space-size=512 --disable-dev-shm-usage";

/// The daemon closes an idle browser after this long, so a model that forgets `close` still frees
/// the ~1.4 GB of Chromium processes. Verified: the whole process tree is gone seconds after the
/// last command.
const DEFAULT_IDLE_MS: &str = "300000";

/// Shell prelude lines. The obscura lines apply only when the env file set
/// `AGENT_BROWSER_ENGINE=obscura` and the binary is on `PATH`; `agent-browser` rejects Chrome args there.
pub fn env_prelude() -> String {
    prelude(obscura(), executable())
}

fn prelude(obscura: Option<&Path>, chrome: Option<&Path>) -> String {
    let mut chrome_lines = String::new();
    chrome_lines.push_str(": \"${AGENT_BROWSER_ENGINE:=chrome}\"; export AGENT_BROWSER_ENGINE\n");
    if let Some(path) = chrome {
        chrome_lines.push_str(&export_path("AGENT_BROWSER_EXECUTABLE_PATH", path));
    }
    chrome_lines.push_str(&format!(
        ": \"${{AGENT_BROWSER_ARGS:={DEFAULT_ARGS}}}\"; export AGENT_BROWSER_ARGS\n"
    ));
    let mut out = String::new();
    match obscura {
        Some(path) => {
            out.push_str("if [ \"${AGENT_BROWSER_ENGINE:-}\" = obscura ]; then\n");
            out.push_str(&export_path("AGENT_BROWSER_EXECUTABLE_PATH", path));
            out.push_str(
                ": \"${OBSCURA_ALLOW_PRIVATE_NETWORK:=1}\"; export OBSCURA_ALLOW_PRIVATE_NETWORK\nelse\n",
            );
            out.push_str(&chrome_lines);
            out.push_str("fi\n");
        }
        None => out.push_str(&chrome_lines),
    }
    out.push_str(&format!(
        ": \"${{AGENT_BROWSER_IDLE_TIMEOUT_MS:={DEFAULT_IDLE_MS}}}\"; export AGENT_BROWSER_IDLE_TIMEOUT_MS\n"
    ));
    out
}

/// `: "${NAME:=<path>}"; export NAME` keeps a value the User's env file already set.
fn export_path(name: &str, path: &Path) -> String {
    format!(
        ": \"${{{name}:={}}}\"; export {name}\n",
        escaped(&path.display().to_string())
    )
}

/// Inside the prelude's double quotes a path needs no quoting of its own; `agent-browser` wants a
/// plain path, so single quotes here would become part of the value.
fn escaped(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

pub fn executable() -> Option<&'static Path> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND.get_or_init(resolve).as_deref()
}

fn resolve() -> Option<PathBuf> {
    if let Some(explicit) = std::env::var_os("AGENT_BROWSER_EXECUTABLE_PATH").map(PathBuf::from) {
        if explicit.is_file() {
            return Some(explicit);
        }
    }
    caches()
        .iter()
        .find_map(|cache| playwright_in(cache))
        .or_else(|| homes().iter().find_map(|home| agent_browser_in(home)))
        .or_else(system_chrome)
}

/// Cache roots that hold Playwright's Chromium.
fn caches() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME") {
        out.push(PathBuf::from(xdg));
    }
    let mut homes = homes();
    homes.dedup();
    out.extend(homes.into_iter().map(|home| home.join(".cache")));
    out
}

/// The real home plus the Session home, plus the sibling homes beside it: a browser another
/// Session downloaded is a browser this Session does not have to download again.
fn homes() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    if let Some(home) = real_home() {
        out.push(home);
    }
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        if !out.contains(&home) {
            out.push(home.clone());
        }
        if let Some(parent) = home.parent() {
            if let Ok(entries) = std::fs::read_dir(parent) {
                for entry in entries.flatten() {
                    let dir = entry.path();
                    if dir != home && dir.is_dir() {
                        out.push(dir);
                    }
                }
            }
        }
    }
    out
}

fn real_home() -> Option<PathBuf> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let uid = std::fs::metadata("/proc/self").ok()?.uid();
        let passwd = std::fs::read_to_string("/etc/passwd").ok()?;
        if let Some(home) = home_for_uid(&passwd, uid) {
            return Some(home);
        }
    }
    std::env::var_os("HOME").map(PathBuf::from)
}

fn home_for_uid(passwd: &str, uid: u32) -> Option<PathBuf> {
    passwd.lines().find_map(|line| {
        let fields: Vec<&str> = line.split(':').collect();
        let home = fields.get(5)?;
        (fields.get(2)?.parse::<u32>().ok() == Some(uid) && !home.is_empty())
            .then(|| PathBuf::from(home))
    })
}

/// The Playwright headless shell when present (lighter than full Chromium), else Chromium; newest first.
fn playwright_in(cache: &Path) -> Option<PathBuf> {
    let root = cache.join("ms-playwright");
    let layouts: [(&str, [&str; 2], &str); 2] = [
        (
            "chromium_headless_shell-",
            [
                "chrome-headless-shell-linux64",
                "chrome-headless-shell-linux",
            ],
            "chrome-headless-shell",
        ),
        ("chromium-", ["chrome-linux64", "chrome-linux"], "chrome"),
    ];
    layouts.iter().find_map(|(prefix, subs, name)| {
        newest(&root, prefix)?.into_iter().find_map(|dir| {
            subs.iter()
                .map(|sub| dir.join(sub).join(name))
                .find(|exe| exe.is_file())
        })
    })
}

/// `<home>/.agent-browser/browsers/chrome-<version>/chrome`, newest version first.
fn agent_browser_in(home: &Path) -> Option<PathBuf> {
    let root = home.join(".agent-browser").join("browsers");
    newest(&root, "chrome-")?
        .into_iter()
        .map(|dir| dir.join("chrome"))
        .find(|exe| exe.is_file())
}

fn system_chrome() -> Option<PathBuf> {
    const NAMES: [&str; 5] = [
        "google-chrome",
        "google-chrome-stable",
        "chromium",
        "chromium-browser",
        "chrome",
    ];
    NAMES.iter().find_map(|name| system_binary(name))
}

fn system_binary(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|exe| exe.is_file())
}

/// Directories under `root` named `<prefix><version>`, newest version first.
fn newest(root: &Path, prefix: &str) -> Option<Vec<PathBuf>> {
    let mut found: Vec<(Vec<u64>, PathBuf)> = std::fs::read_dir(root)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            let key = version_key(name.strip_prefix(prefix)?);
            Some((key, entry.path()))
        })
        .collect();
    if found.is_empty() {
        return None;
    }
    found.sort_by(|a, b| b.0.cmp(&a.0));
    Some(found.into_iter().map(|(_, path)| path).collect())
}

fn version_key(s: &str) -> Vec<u64> {
    s.split(|c: char| !c.is_ascii_digit())
        .filter_map(|part| part.parse().ok())
        .collect()
}

/// Obscura ships as one binary the User installs, so `PATH` is the only source.
fn obscura() -> Option<&'static Path> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND.get_or_init(|| system_binary("obscura")).as_deref()
}

pub fn reap_orphans() -> usize {
    let browsers = headless_browsers();
    let mut doomed: Vec<i32> = browsers
        .iter()
        .filter(|(_, parent)| *parent == 1)
        .map(|(pid, _)| *pid)
        .collect();
    let mut next = 0;
    while next < doomed.len() {
        let parent = doomed[next];
        next += 1;
        doomed.extend(
            browsers
                .iter()
                .filter(|(_, other)| *other == parent)
                .map(|(pid, _)| *pid),
        );
    }
    for pid in &doomed {
        unsafe { libc::kill(*pid, libc::SIGKILL) };
    }
    doomed.len()
}

fn headless_browsers() -> Vec<(i32, i32)> {
    let Ok(dir) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    dir.flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse::<i32>().ok())
        .filter_map(|pid| {
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
            let cmdline = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
            is_headless_chrome(&cmdline).then_some((pid, parent_of(&stat)?))
        })
        .collect()
}

fn parent_of(stat: &str) -> Option<i32> {
    stat.rsplit_once(')')?
        .1
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}

fn is_headless_chrome(cmdline: &[u8]) -> bool {
    let args: Vec<&[u8]> = cmdline.split(|byte| *byte == 0).collect();
    let exe = String::from_utf8_lossy(args[0]);
    let name = exe.rsplit('/').next().unwrap_or_default();
    name.contains("headless-shell")
        || (name.contains("chrome") && args.iter().any(|arg| arg.starts_with(b"--headless")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_headless_chrome_with_a_dead_parent_is_an_orphan_browser() {
        assert_eq!(parent_of("12 (chrome (x)) S 1 12 12 0"), Some(1));
        assert!(is_headless_chrome(
            b"/c/chrome-headless-shell\0--no-sandbox\0"
        ));
        assert!(is_headless_chrome(b"/c/chrome\0--headless=new\0"));
        assert!(!is_headless_chrome(
            b"/usr/bin/chrome\0--user-data-dir=/x\0"
        ));
        assert!(!is_headless_chrome(b"sh\0-c\0chrome --headless\0"));
    }

    fn touch(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"x").unwrap();
    }

    #[test]
    fn picks_the_newest_playwright_chromium() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path();
        touch(&cache.join("ms-playwright/chromium-100/chrome-linux64/chrome"));
        touch(&cache.join("ms-playwright/chromium-1254/chrome-linux/chrome"));
        touch(&cache.join("ms-playwright/chromium_headless_shell-1254/shell"));
        assert!(playwright_in(cache)
            .unwrap()
            .ends_with("chromium-1254/chrome-linux/chrome"));
    }

    #[test]
    fn prefers_the_headless_shell_over_full_chromium() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path();
        touch(&cache.join("ms-playwright/chromium-1254/chrome-linux64/chrome"));
        touch(&cache.join(
            "ms-playwright/chromium_headless_shell-1254/chrome-headless-shell-linux64/chrome-headless-shell",
        ));
        assert!(playwright_in(cache).unwrap().ends_with(
            "chromium_headless_shell-1254/chrome-headless-shell-linux64/chrome-headless-shell"
        ));
    }

    #[test]
    fn picks_the_newest_agent_browser_chrome() {
        let dir = tempfile::tempdir().unwrap();
        touch(
            &dir.path()
                .join(".agent-browser/browsers/chrome-150.0.1/chrome"),
        );
        touch(
            &dir.path()
                .join(".agent-browser/browsers/chrome-157.0.8103.38/chrome"),
        );
        assert!(agent_browser_in(dir.path())
            .unwrap()
            .ends_with("chrome-157.0.8103.38/chrome"));
    }

    #[test]
    fn sorts_versions_numerically_not_lexically() {
        assert!(version_key("9.2.1") < version_key("10.0.0"));
    }

    fn exported(prelude: &str, engine: Option<&str>) -> String {
        let mut cmd = std::process::Command::new("sh");
        cmd.arg("-c")
            .arg(format!(
                "{prelude}echo \"$AGENT_BROWSER_ENGINE $AGENT_BROWSER_EXECUTABLE_PATH ${{AGENT_BROWSER_ARGS:-none}}\""
            ))
            .env_remove("AGENT_BROWSER_ENGINE")
            .env_remove("AGENT_BROWSER_EXECUTABLE_PATH")
            .env_remove("AGENT_BROWSER_ARGS");
        if let Some(engine) = engine {
            cmd.env("AGENT_BROWSER_ENGINE", engine);
        }
        String::from_utf8(cmd.output().unwrap().stdout).unwrap()
    }

    #[test]
    fn chrome_is_the_default_engine_and_obscura_is_opt_in() {
        let prelude = prelude(
            Some(Path::new("/usr/local/bin/obscura")),
            Some(Path::new("/chrome")),
        );
        assert!(prelude.contains("OBSCURA_ALLOW_PRIVATE_NETWORK:=1"));
        assert!(prelude.contains("AGENT_BROWSER_IDLE_TIMEOUT_MS:=300000"));
        let default = exported(&prelude, None);
        assert!(
            default.starts_with("chrome /chrome --js-flags="),
            "{default}"
        );
        let opted_in = exported(&prelude, Some("obscura"));
        assert_eq!(opted_in.trim(), "obscura /usr/local/bin/obscura none");
    }

    #[test]
    fn the_chrome_fallback_caps_the_heap_and_closes_an_idle_browser() {
        let prelude = prelude(None, Some(Path::new("/chrome-linux64/chrome")));
        assert!(prelude.contains("AGENT_BROWSER_EXECUTABLE_PATH:=/chrome-linux64/chrome"));
        assert!(prelude.contains("AGENT_BROWSER_ARGS:="));
        assert!(prelude.contains("max-old-space-size=512"));
        assert!(prelude.contains("AGENT_BROWSER_IDLE_TIMEOUT_MS:=300000"));
    }

    #[test]
    fn reads_the_home_field_of_the_matching_uid() {
        let passwd =
            "root:x:0:0:root:/root:/bin/bash\ndaemon:x:1:1:daemon:/usr/sbin:/usr/sbin/nologin";
        assert_eq!(home_for_uid(passwd, 0).unwrap(), Path::new("/root"));
        assert!(home_for_uid(passwd, 99).is_none());
    }
}
