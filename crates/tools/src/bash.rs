use std::fs;
use std::process::Stdio;
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;
use tokio::io::AsyncReadExt;

use crate::greprewrite;
use crate::intercept;
use crate::tag::{content_hash, line_count};
use crate::{ToolError, ToolResult, Toolbox};

const DEFAULT_TIMEOUT_SECS: u64 = 120;
const MAX_TIMEOUT_SECS: u64 = 600;
const VIEW_LINES: usize = 10;
const REWRITE_TIMEOUT: Duration = Duration::from_millis(500);

#[derive(Deserialize)]
struct BashArgs {
    command: String,
    #[serde(default)]
    timeout: Option<u64>,
    #[serde(default)]
    background: bool,
}

pub async fn run(toolbox: &Toolbox, args: &Value) -> ToolResult<String> {
    let args: BashArgs = serde_json::from_value(args.clone())?;
    if args.command.trim().is_empty() {
        return Err(ToolError::msg("command is required"));
    }
    if toolbox.is_scout() {
        if let Some(reason) = intercept::scout_blocked(&args.command) {
            return Err(ToolError::msg(format!(
                "Blocked: {reason}\nCommand not run: {}",
                args.command.trim()
            )));
        }
    }
    if let Some(rule) = intercept::blocked(&args.command) {
        return Err(ToolError::msg(format!(
            "Blocked: {}\nCommand not run: {}\nUse the {} tool instead.",
            rule.message,
            args.command.trim(),
            rule.tool
        )));
    }
    if args.background {
        return toolbox
            .background()
            .spawn(
                &grep_to_rg(&args.command, greprewrite::rg_on_path()),
                &toolbox.env_prelude(),
            )
            .await;
    }
    let timeout = toolbox.call_secs(args.timeout, DEFAULT_TIMEOUT_SECS, MAX_TIMEOUT_SECS);
    let output = foreground(toolbox, &args.command, timeout).await?;
    feed_views(toolbox, &args.command, &output);
    Ok(output)
}

fn grep_to_rg(command: &str, rg: bool) -> String {
    match rg.then(|| greprewrite::rewrite(command)).flatten() {
        Some(rewritten) => rewritten,
        None => command.to_string(),
    }
}

async fn prepare(command: &str, rg: bool) -> String {
    let command = grep_to_rg(command, rg);
    let rewritten = rtk_rewrite(&command).await;
    if !rg && rewritten.contains("rtk rg") {
        command
    } else {
        rewritten
    }
}

/// Asks `rtk rewrite` for the token-compressed form of the command. Exit 0 or 3 means rtk has one
/// and prints it; anything else (rtk missing, a timeout, an empty answer) leaves the command as
/// written.
async fn rtk_rewrite(command: &str) -> String {
    let trimmed = command.trim();
    if trimmed.is_empty() || trimmed == "rtk" || trimmed.starts_with("rtk ") {
        return command.to_string();
    }
    let asked = tokio::process::Command::new("rtk")
        .arg("rewrite")
        .arg(trimmed)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output();
    let Ok(Ok(asked)) = tokio::time::timeout(REWRITE_TIMEOUT, asked).await else {
        return command.to_string();
    };
    if !matches!(asked.status.code(), Some(0) | Some(3)) {
        return command.to_string();
    }
    let rewritten = String::from_utf8_lossy(&asked.stdout).trim().to_string();
    if rewritten.is_empty() {
        command.to_string()
    } else {
        rewritten
    }
}

pub(crate) async fn foreground(
    toolbox: &Toolbox,
    command: &str,
    timeout_secs: u64,
) -> ToolResult<String> {
    let command = prepare(command, greprewrite::rg_on_path()).await;
    let mut cmd = tokio::process::Command::new("sh");
    cmd.arg("-c")
        .arg(format!("{}exec 2>&1\n{command}", toolbox.env_prelude()))
        .current_dir(toolbox.root())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    toolbox.apply_session_env(&mut cmd);
    #[cfg(unix)]
    cmd.process_group(0);
    let mut child = cmd.spawn()?;
    let pid = child.id().unwrap_or(0);
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| ToolError::msg("failed to capture bash stdout"))?;
    let cap = toolbox.max_output_bytes();
    let reader = tokio::spawn(async move {
        let mut buf = Vec::new();
        let mut limited = (&mut stdout).take(cap as u64 + 1);
        limited.read_to_end(&mut buf).await?;
        Ok::<Vec<u8>, std::io::Error>(buf)
    });
    let waited = tokio::time::timeout(Duration::from_secs(timeout_secs), child.wait()).await;
    let (status, timed_out) = match waited {
        Ok(status) => {
            let status = status?;
            kill_group(pid);
            (Some(status), false)
        }
        Err(_) => {
            kill_group(pid);
            let _ = child.wait().await;
            (None, true)
        }
    };
    let bytes = reader
        .await
        .map_err(|e| ToolError::msg(format!("bash reader failed: {e}")))??;
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if text.len() > cap {
        let mut cut = cap;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        text.truncate(cut);
        text.push_str("\n[output truncated]\n");
    }
    let header = if timed_out {
        format!("timeout after {timeout_secs}s (process group killed)\n")
    } else {
        format!("exit code: {}\n", exit_label(status))
    };
    Ok(format!("{header}{text}"))
}

fn exit_label(status: Option<std::process::ExitStatus>) -> String {
    match status.and_then(|s| s.code()) {
        Some(code) => code.to_string(),
        None => "terminated by signal".to_string(),
    }
}

pub(crate) fn kill_group(pid: u32) {
    #[cfg(unix)]
    if pid > 0 {
        unsafe {
            libc::kill(-(pid as i32), libc::SIGKILL);
        }
    }
    #[cfg(not(unix))]
    let _ = pid;
}

pub(crate) fn reap_group(pid: u32) {
    #[cfg(unix)]
    if pid > 0 {
        unsafe {
            libc::waitpid(pid as i32, std::ptr::null_mut(), 0);
        }
    }
    #[cfg(not(unix))]
    let _ = pid;
}

pub(crate) fn reap_zombies() {
    #[cfg(unix)]
    while unsafe { libc::waitpid(-1, std::ptr::null_mut(), libc::WNOHANG) } > 0 {}
}

type View = (String, Option<Vec<u32>>);

fn feed_views(toolbox: &Toolbox, command: &str, output: &str) {
    let Some(body) = output.strip_prefix("exit code: 0\n") else {
        return;
    };
    if body.ends_with("[output truncated]\n") || !intercept::is_single_command(command) {
        return;
    }
    let mut parts = command.split_whitespace();
    let Some(program) = parts.next() else {
        return;
    };
    let rest: Vec<&str> = parts.collect();
    let view = match program {
        "cat" => whole_file(&rest),
        "head" => head_tail(&rest, false),
        "tail" => head_tail(&rest, true),
        "sed" => sed_view(&rest),
        "grep" => grep_view(&rest, body),
        _ => None,
    };
    if let Some((path, lines)) = view {
        record(toolbox, &path, lines);
    }
}

fn whole_file(args: &[&str]) -> Option<View> {
    let path = args.iter().find(|arg| !arg.starts_with('-'))?;
    Some((clean(path), None))
}

fn head_tail(args: &[&str], from_tail: bool) -> Option<View> {
    let mut count = VIEW_LINES;
    let mut path = None;
    let mut index = 0;
    while index < args.len() {
        let arg = args[index];
        if arg == "-n" {
            count = args.get(index + 1)?.parse().ok()?;
            index += 2;
            continue;
        }
        if let Some(value) = arg.strip_prefix('-') {
            if let Ok(parsed) = value.parse() {
                count = parsed;
            }
        } else if path.is_none() {
            path = Some(clean(arg));
        }
        index += 1;
    }
    let path = path?;
    let text = String::from_utf8(fs::read(&path).ok()?).ok()?;
    let total = line_count(&text).max(1);
    let count = count.min(total);
    if from_tail {
        let start = total + 1 - count;
        Some((path, Some((start as u32..=total as u32).collect())))
    } else {
        Some((path, Some((1..=count as u32).collect())))
    }
}

fn sed_view(args: &[&str]) -> Option<View> {
    if args.first().copied() != Some("-n") {
        return None;
    }
    let expression = args.get(1)?.trim_matches(|c| c == '\'' || c == '"');
    let (start, end): (usize, usize) = match expression.split_once(',') {
        Some((start, end)) => (start.parse().ok()?, end.parse().ok()?),
        None => {
            let line = expression.parse().ok()?;
            (line, line)
        }
    };
    let path = clean(args.get(2)?);
    Some((path, Some((start as u32..=end.max(start) as u32).collect())))
}

fn grep_view(args: &[&str], body: &str) -> Option<View> {
    let (flags, operands): (Vec<&str>, Vec<&str>) =
        args.iter().partition(|arg| arg.starts_with('-'));
    if operands.len() != 2 || !flags.iter().any(|flag| numbers_lines(flag)) {
        return None;
    }
    let lines: Vec<u32> = body
        .lines()
        .filter_map(|line| line.split_once(':')?.0.parse().ok())
        .collect();
    (!lines.is_empty()).then(|| (clean(operands[1]), Some(lines)))
}

fn numbers_lines(flag: &str) -> bool {
    flag == "--line-number"
        || (!flag.starts_with("--")
            && flag.contains('n')
            && flag[1..].chars().all(|c| "nivwxFEsaoz".contains(c)))
}

fn clean(raw: &str) -> String {
    raw.trim_matches(|c| c == '\'' || c == '"').to_string()
}

fn record(toolbox: &Toolbox, raw: &str, lines: Option<Vec<u32>>) {
    let Ok(path) = toolbox.jail().resolve_any(raw) else {
        return;
    };
    let Ok(bytes) = fs::read(&path) else {
        return;
    };
    let Ok(text) = String::from_utf8(bytes.clone()) else {
        return;
    };
    let hash = content_hash(&bytes);
    let count = line_count(&text) as u32;
    match lines {
        None => toolbox.seen().record_range(&path, &hash, 1, count),
        Some(lines) => toolbox.seen().record(
            &path,
            &hash,
            lines.into_iter().filter(|line| *line <= count),
        ),
    }
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn rtk_rewrite_leaves_rtk_empty_and_missing_rtk_alone() {
        for command in ["", "  ", "rtk git status", "rtk bypass git diff"] {
            assert_eq!(super::rtk_rewrite(command).await, command);
        }
    }

    #[tokio::test]
    async fn grep_runs_as_rg_when_rg_exists_and_rtk_never_gets_a_missing_rg() {
        let command = "grep -rn 'a\\|b' src";
        assert!(super::prepare(command, true)
            .await
            .contains("rg -n -e 'a|b' src"));
        assert!(!super::prepare(command, false).await.contains("rtk rg"));
        assert_eq!(super::prepare("rg foo src", false).await, "rg foo src");
    }
}
