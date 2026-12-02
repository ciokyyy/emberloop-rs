# FigCraft design sync uses an OS file lock

Several MCP processes, belonging to different agent Sessions, join the same project document, so the join takes a file lock rather than an in-process one. A live session that dropped (the server restarted with an empty store) never comes back by itself, so it is rejoined once and the disk document published again; only the tools that pump collaboration call `sync`, because inspect and pointer tools do not.

Modules: crates/tools/src/mcpclient/design.rs
