# The `graph` MCP entry is written once and never overwritten

Superseded by ADR 0076.

The codebase-memory-mcp entry lives in `<config root>/mcp.json` beside any server a user adds by
hand. An existing `graph` entry always wins, so a user override survives every daemon start, and a
file that exists but is not JSON is left alone rather than replaced. Nothing is spawned here; the
tools crate connects lazily.

Modules: crates/daemon/src/codegraph.rs
