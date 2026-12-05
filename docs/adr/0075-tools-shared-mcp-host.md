# Shared MCP servers live in one daemon-owned host

Two Sessions on one Project used to start one copy of every MCP server each, so a Project with five live Sessions ran five graph servers and five Craft apps to do the same work. `crates/tools/src/mcp_host.rs` now pools one `McpRegistry` per Project root (and one from the config root for `global` entries) behind a loopback HTTP link, and a Session's `emberloop-daemon mcp` process calls that link instead of spawning a child. The daemon owns the pool (`Daemon::mcp_host`, handed to `AppState::with_mcp_host`), reaps servers idle past ten minutes every 30 s, and answers `POST /api/sessions/{id}/mcp/list|call` for the Session named in the path.

Decisions this ADR takes over:

- A `root` entry (the default) runs one process per canonical Project root, `global` one process for every root (started from the config root), and `session` — plus `figcraft`, always forced — one process inside the Session's own tool process. `persistent` spares a shared server from the idle stop.
- The pool holds at most `MAX_ROOTS` (8) roots. A new root first stops the servers of the least recently used root whose servers are all stopped; when none qualifies the call answers 503 `mcp host full` instead of growing without limit.
- A shared child inherits the daemon's environment, not the Session's: the daemon's `HOME` and `PATH`, the config root for `mcp.json`, the data root for its caches. That is ADR 0022's split, moved one level up.
- The two routes stay out of `ApiDoc`, the second exception after `GET /api/sessions/{id}/history` (`crates/api/AGENTS.md:62`), so the generated TypeScript client never grows an endpoint a browser must not call.
- The gate is the Session's Project tool list: a gated entry the Project does not enable answers 404 `unknown tool`, the same answer as a `session`-scope or unknown server, so a tool process cannot reach a server the drawer has off.
- Errors keep the host's shape: `{error, kind}` with `failed`, `warming` or `timeout`, and 404, 400, 502, 503 or 504. `connectMs` and `callMs` bound the host's own work; the HTTP timeout is connect plus call plus 10 s, so the host reports `warming` or `timeout` before the client gives up.
- Tool lists still come from `<config root>/mcp-cache/<server>.json`, written by whichever process connected; a cache hit starts nothing.

Measured on this machine with the repository's Python test server (stdin/stdout MCP, `ping` tool), two Sessions on one root go from two processes and 21.9 MiB of `VmRSS` to one process and 10.9 MiB; a real `bunx`/`npx` server costs more per copy. The live process and RSS check for a running daemon lives in the build runbook.

Residual risk: the routes authenticate by the Session id in the path only, so any local process that knows a Session id can call the servers that Session's Project enables — the same trust model as the rest of `/api`. A non-loopback bind therefore exposes those servers to the network; `docs/guide/mcp-servers.md` warns about it.

Modules: crates/tools/src/mcp_host.rs, crates/api/src/mcp_host.rs, crates/daemon/src/lib.rs
