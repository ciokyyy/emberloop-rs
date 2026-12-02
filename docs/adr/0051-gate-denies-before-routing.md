# The tool gate denies before it routes

`execute` reaches the bridge by its own path, so the deny check runs before the route. A tool that no subagent may call names the role it is denied to (`subagent`, `goldfish`), not the caller's own role, so the model reads who does get it.

Modules: crates/tools/src/lib.rs
