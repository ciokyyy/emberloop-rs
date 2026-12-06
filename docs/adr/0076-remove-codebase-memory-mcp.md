# The codebase-memory MCP server is gone

The daemon no longer seeds or monitors a `codebase-memory-mcp` server: `mcpServers.graph` is not written into `mcp.json`, `crates/daemon/src/binaries.rs` has no row for it, the tools crate carries no `graph.rs` project mapping, and the entry fields `project` and `setup` are gone. `<config root>/code-index` is no longer read or kept, so the 246 MB index a default install left behind is deleted.

`find`'s `architecture` and `trace` modes still call a server named `graph` when a user adds one to `mcp.json`, and fall back locally when none is configured. Such an entry now behaves like any other server: `scope`, `gated` and the idle stop apply, and its tools reach `execute` as `tools.call("graph.<tool>", ...)`.

Modules: `crates/tools/src/find.rs`, `crates/tools/src/mcpclient.rs`, `crates/daemon/src/binaries.rs`
