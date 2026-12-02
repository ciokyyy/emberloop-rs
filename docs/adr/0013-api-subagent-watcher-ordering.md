# The subagent watcher subscribes before start returns and yields before a re-prompt
`Supervisor::start` subscribes to the event bus before it returns, so a caller that publishes right after `start` cannot lose that event to a task that has not been polled yet. A recovery prompt yields once first, so the watcher drains an `Error` event the previous attempt emitted before the next attempt replaces it.

Modules: crates/api/src/supervision/mod.rs, crates/api/src/supervision/recovery.rs
