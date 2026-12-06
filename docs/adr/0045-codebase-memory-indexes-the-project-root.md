# codebase-memory-mcp runs in the Project root

Superseded by ADR 0076.

codebase-memory auto-indexes its working directory, so the server child starts in the Project root, not in the Session's work directory. Starting it in the work dir would index the wrong tree.

Modules: crates/tools/src/mcpclient.rs
