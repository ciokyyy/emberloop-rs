# The SSE transport buffers until the endpoint arrives

rmcp sends `initialize` before the server's endpoint event can arrive, so the transport buffers outbound messages until the endpoint is known. A closed stream ends the forwarding task, and rmcp then reports "Transport closed".

Modules: crates/tools/src/mcpclient/sse.rs
