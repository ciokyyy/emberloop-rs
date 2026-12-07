//! `git clone` for the Add project dialog's "Clone from GitHub" tab.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

const CLONE_TIMEOUT: Duration = Duration::from_secs(120);

/// The folder a repository clones into: its last path segment without `.git`.
pub fn repo_name(repo: &str) -> Option<String> {
    let repo = repo.trim().trim_end_matches('/');
    if repo.is_empty() || repo.starts_with('-') {
        return None;
    }
    let path = ["https://", "http://", "ssh://", "git://"]
        .iter()
        .find_map(|scheme| repo.strip_prefix(scheme))
        .unwrap_or(repo);
    let path = path.rsplit_once('@').map_or(path, |(_, rest)| rest);
    let path = path.replace(':', "/");
    let mut segments = path.split('/').filter(|segment| !segment.is_empty());
    let owner = segments.next()?;
    let last = segments.next_back().or(Some(owner))?;
    let name = last.strip_suffix(".git").unwrap_or(last);
    if owner == last || name.is_empty() || name == "." || name == ".." || name.starts_with('.') {
        return None;
    }
    Some(name.to_string())
}

/// `~` and `~/...` are the daemon user's home.
pub fn expand_home(location: &str) -> PathBuf {
    let location = location.trim();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if location == "~" {
        return home.unwrap_or_else(|| PathBuf::from(location));
    }
    match (location.strip_prefix("~/"), home) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(location),
    }
}

/// Clone into `target`, which must not exist yet, and answer its path.
pub async fn clone_into(repo: &str, target: &Path) -> Result<PathBuf, String> {
    clone_within(repo, target, CLONE_TIMEOUT).await
}

async fn clone_within(repo: &str, target: &Path, timeout: Duration) -> Result<PathBuf, String> {
    if repo_name(repo).is_none() {
        return Err(format!("Not a repository: {repo}"));
    }
    if target.symlink_metadata().is_ok() {
        return Err(format!("{} already exists", target.display()));
    }
    if let Some(parent) = target.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    let mut child = tokio::process::Command::new("git")
        .arg("clone")
        .arg("--")
        .arg(repo)
        .arg(target)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("cannot run git: {error}"))?;
    let (Some(mut stdout), Some(mut stderr)) = (child.stdout.take(), child.stderr.take()) else {
        let _ = child.kill().await;
        return Err("cannot read git output".to_string());
    };
    let mut out = Vec::new();
    let mut err = Vec::new();
    let collect = async {
        let (status, _, _) = tokio::join!(
            child.wait(),
            tokio::io::AsyncReadExt::read_to_end(&mut stdout, &mut out),
            tokio::io::AsyncReadExt::read_to_end(&mut stderr, &mut err),
        );
        status
    };
    let mut kept = match tokio::time::timeout(timeout, collect).await {
        Err(_) => {
            let _ = child.kill().await;
            Err(format!(
                "stopped after {} s, nothing kept",
                timeout.as_secs()
            ))
        }
        Ok(Err(error)) => Err(format!("cannot run git: {error}")),
        Ok(Ok(status)) if !status.success() => Err(git_failure(&err)),
        Ok(Ok(_)) => Ok(target.to_owned()),
    };
    if let Err(reason) = kept {
        kept = Err(match tokio::fs::remove_dir_all(target).await {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                format!("{reason}; could not remove {}: {error}", target.display())
            }
            _ => reason,
        });
    }
    kept
}

fn git_failure(stderr: &[u8]) -> String {
    let stderr = String::from_utf8_lossy(stderr);
    let line = stderr
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("git clone failed");
    format!("git clone failed: {}", line.trim())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn bare_repo(dir: &Path) -> PathBuf {
        let path = dir.join("origin.git");
        let status = std::process::Command::new("git")
            .args(["init", "--bare", "-q"])
            .arg(&path)
            .status()
            .unwrap();
        assert!(status.success());
        path
    }

    #[test]
    fn names_the_folder_from_the_repository() {
        assert_eq!(
            repo_name("https://github.com/yannelli/emberloop-rs.git").as_deref(),
            Some("emberloop-rs")
        );
        assert_eq!(
            repo_name("git@github.com:yannelli/emberloop-rs.git").as_deref(),
            Some("emberloop-rs")
        );
        assert_eq!(
            repo_name("https://github.com/yannelli/emberloop-rs/").as_deref(),
            Some("emberloop-rs")
        );
        assert_eq!(repo_name("-uhttps://example.com/x").as_deref(), None);
        assert_eq!(repo_name("https://github.com/").as_deref(), None);
        assert_eq!(repo_name("https://example.com/..").as_deref(), None);
    }

    #[tokio::test]
    async fn clones_into_a_new_folder_and_refuses_an_existing_one() {
        let dir = tempdir().unwrap();
        let repo = bare_repo(dir.path());
        let target = dir.path().join("projects").join("origin");

        clone_into(repo.to_str().unwrap(), &target).await.unwrap();
        assert!(target.join(".git").is_dir(), "clone has a git directory");

        let again = clone_into(repo.to_str().unwrap(), &target).await;
        assert!(again.unwrap_err().contains("already exists"));
    }

    #[tokio::test]
    async fn clone_cleanup_keeps_nothing_after_a_failure() {
        let dir = tempdir().unwrap();
        let missing = dir.path().join("missing.git");
        let target = dir.path().join("projects").join("missing");

        let error = clone_into(missing.to_str().unwrap(), &target)
            .await
            .unwrap_err();
        assert!(error.contains("git clone failed"), "{error}");
        assert!(!target.exists(), "failed clone left {}", target.display());

        let retry = clone_into(missing.to_str().unwrap(), &target)
            .await
            .unwrap_err();
        assert!(!retry.contains("already exists"), "{retry}");
        assert!(!target.exists());
    }

    #[tokio::test]
    async fn clone_cleanup_never_removes_an_existing_folder() {
        let dir = tempdir().unwrap();
        let repo = bare_repo(dir.path());
        let target = dir.path().join("projects").join("origin");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("keep.txt"), "keep").unwrap();

        let error = clone_into(repo.to_str().unwrap(), &target)
            .await
            .unwrap_err();
        assert!(error.contains("already exists"), "{error}");
        assert_eq!(
            std::fs::read_to_string(target.join("keep.txt")).unwrap(),
            "keep"
        );
    }

    #[tokio::test]
    async fn clone_cleanup_counts_a_broken_symlink_as_existing() {
        let dir = tempdir().unwrap();
        let target = dir.path().join("projects").join("gone");
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(dir.path().join("missing"), &target).unwrap();

        let error = clone_within(
            "https://github.com/example/x",
            &target,
            Duration::from_secs(5),
        )
        .await
        .unwrap_err();
        assert!(error.contains("already exists"), "{error}");
        assert!(target.symlink_metadata().is_ok(), "the symlink was removed");
    }

    #[tokio::test]
    async fn clone_cleanup_reports_a_timeout() {
        let dir = tempdir().unwrap();
        let repo = bare_repo(dir.path());
        let target = dir.path().join("projects").join("origin");

        let error = clone_within(repo.to_str().unwrap(), &target, Duration::from_millis(1))
            .await
            .unwrap_err();
        assert_eq!(error, "stopped after 0 s, nothing kept");
        assert!(
            !target.exists(),
            "timed out clone left {}",
            target.display()
        );
    }
}
