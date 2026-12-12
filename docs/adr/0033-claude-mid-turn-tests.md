# A mid-turn message can become a second turn

The real CLI may fold a message sent during a turn into that turn (one `result`) or answer it as a second turn after the first `result` (two), so the harness must not report the first result as the end of the work; the regression tests steer mid-turn and assert that no result is left over. The live tests need `WICK_LIVE_PROXY_URL`, a running proxy's `/proxy/<token>` URL, because the CLI reaches its `/claude` route through it, plus `LIVE_WORK` (the Project root the tools see) and `LIVE_MCP` (the MCP binary).

Modules: crates/harness-claude/tests/claude.rs, crates/harness-claude/tests/live.rs
