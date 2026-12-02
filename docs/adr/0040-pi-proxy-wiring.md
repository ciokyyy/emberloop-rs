# pi talks to the proxy over SSE with a 600 s MCP timeout

`models.json` gives every saved provider the proxy's base URL and asks for the `sse` transport, because the model-wire proxy sees full requests over HTTP/SSE and not cached WebSocket deltas. `mcp.json` sets a 600 s call timeout over pi's own 60 s default, matching what the `el` MCP entry needs for a long tool.

Modules: crates/harness-pi/src/lib.rs
