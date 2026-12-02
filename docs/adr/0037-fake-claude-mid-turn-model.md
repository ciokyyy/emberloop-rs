# The fake claude CLI copies the real one's mid-turn rules

The fake in `fake/fake_claude.rs` exists so the plumbing can be tested without a model, so it reproduces what the real CLI does around a running turn: `--replay-user-messages` echoes a message when the CLI takes it, a message sent mid-turn reaches stdin before the turn's `result`, `cancel` is a bare SIGINT with no line behind it, `interrupt-exits` reports the interrupted turn as an error and then exits, and `crash-once` dies on its first prompt so a respawn can be observed. Its reader thread keeps stdin from blocking the interrupt check, and every run appends to its flag log so a respawn's flags stay readable.

Modules: crates/harness-claude/fake/fake_claude.rs
