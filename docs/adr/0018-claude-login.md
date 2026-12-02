# Claude subscription login runs `setup-token` under a pty and keeps the printed token

The daemon spawns `claude setup-token` inside the Account's own `CLAUDE_CONFIG_DIR` and hands the
pasted code back. It must run under a pty (`script` supplies one) because the command draws a
terminal UI and prints nothing on a pipe. The CLI prints a one-year token that never refreshes, so
the daemon stores it in `<home>/oauth-token` and Sessions pass it as `CLAUDE_CODE_OAUTH_TOKEN`; a
rotating refresh token copied into many homes would be revoked by whichever home refreshed second.
One login runs at a time: a live one is adopted so a reloaded panel or a second click can finish
it, an expired one is dropped so a CLI left waiting for a code cannot block every later attempt,
and a rejected code ends the login because the CLI would otherwise sit at "Press Enter to retry".

Modules: crates/daemon/src/claude_login.rs
