# The claude process lifecycle

The CLI emits `system/init` only after its first user message, so a spawn waits for the first prompt before it can be called started. A crash inside a turn resumes the conversation with the token that process already had; a cancelled process is replaced instead, because it may be on its way out and would swallow the next message, and its late error or EOF is silenced. Each spawn starts from the fresher of the Account's and the Session's credential copy, and the sync runs before the turn-finished event goes out so a consumer of the turn end sees the copies. A failed start reports the CLI's stderr tail rather than the broken pipe, and `close` kills the CLI and waits, so no zombie is left. The default cwd is the Session's own empty `agent-work` dir, so no `AGENTS.md` or `CLAUDE.md` is found.

Modules: crates/harness-claude/src/lib.rs
