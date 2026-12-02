# agy stalls and output caps, and the harness fits inside them

`session/new` can stall on slow Google calls, so a start is retried once instead of losing the first prompt. Antigravity cuts an MCP tool call after three minutes and then exits, ending the turn, and its `mcpMaxOutputBytes` validates `0 < x <= i32::MAX` with no boolean off toggle, so the harness sends `i32::MAX` to keep outputs inline.

Modules: crates/harness-agy/src/lib.rs
