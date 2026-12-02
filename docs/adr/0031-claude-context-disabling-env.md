# What the claude CLI must never add to the context

The proxy owns the context, so the CLI runs with an env matrix and inline settings that switch off every feature which adds text to the model context, makes an extra model call, or sends background traffic: tool search (deferred tools cost a ToolSearch round trip), auto memory and `CLAUDE.md` injection, git instructions, GrowthBook flag fetching, feedback surveys, away summaries, prompt suggestions, the terminal-title call, bundled skill/workflow/agent/cron listings, file checkpoints, the CLI's own compaction (automatic, idle and manual) and claude.ai connector tools. `NONESSENTIAL_TRAFFIC` is deliberately not used: it would also stop the auto-update, which stays on.

Modules: crates/harness-claude/src/lib.rs
