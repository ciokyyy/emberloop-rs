# The claude CLI's launch environment

Every Session owns a `CLAUDE_CONFIG_DIR` under `homes`, which is also its `HOME`: the login lives there and nothing of the User's home is read. A goldfish's cwd stays the empty `agent-work` dir even when a workdir is wired, so it never loads the Project's instruction files. The credential is the Account's long-lived `claude setup-token` token when present, because a token that never refreshes cannot race other Sessions on a rotating refresh token (the cause of cascading logouts); otherwise the login file. `ANTHROPIC_BASE_URL` points at the proxy's `/claude` route, which forwards the CLI's own Authorization header upstream, and `NO_PROXY` carries loopback so an inherited proxy setting never captures it.

Modules: crates/harness-claude/src/lib.rs
