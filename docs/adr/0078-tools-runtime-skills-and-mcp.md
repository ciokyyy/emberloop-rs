# Tools runtime: browser, skills, shared MCP host, execute bridge, and retry store

The `tools` crate runs all workspace and external MCP tool calls behind `emberloop_core::toolset`, enforcing role masks, filesystem confinement, and session lifetimes uniformly:

- **Browser prelude (`browser.rs`):** Every shell sources `<config root>/env` (`EMBERLOOP_ENV_FILE`) and sets `AGENT_BROWSER_EXECUTABLE_PATH` via `:=` so user env overrides win. Chrome (headless shell first) is the default engine and gets a capped V8 heap (`AGENT_BROWSER_ARGS`) and an idle timeout; obscura is opt-in via `AGENT_BROWSER_ENGINE=obscura` and rejects Chrome flags.
- **Shared MCP host (`mcp_host.rs`, `mcpclient.rs`, `mcpclient/cache.rs`, `craft.rs`):** Root-scoped servers share one LRU-evicted host process per canonical project root; `mcp.json` headers are redacted from errors, cold connects share a per-server lock and survive short call timeouts, cached tool lists track executable mtime + env hashes, and ArtCraft apps / FigCraft share one durable project design link.
- **Execute & background (`execute.rs`, `background.rs`):** A persistent Python worker speaks NDJSON over duplicated control descriptors (`prctl` sets `PR_SET_PDEATHSIG` after fork), collects read images alongside text output, clamps blocking waits below `MAX_CALL_SECS`, and tracks spawned process groups by PID + `/proc/<pid>/stat` start time + boot ID.
- **Skills, personas, and retry (`skills.rs`, `skillpath.rs`, `skillstore.rs`, `skillview.rs`, `personas.rs`, `failedcalls.rs`):** `read` pages skills at 16 KB (`SKILL_PAGE_BYTES`, under pi-rust's 20 KB MCP truncation limit); `el://skills/<root>/<name>/<rel>` requires root-qualified `agent`-origin paths read beforehand for `write`/`edit`, locks per skill, rotates backups, and appends `.usage.jsonl`; `retry_call` records failures under 128 KiB (retaining 50).

Modules: `crates/tools/src/`, `crates/core/src/steer.rs`, `crates/core/src/toolset.rs`, `crates/store/src/`
