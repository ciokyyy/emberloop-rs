# A Session's `HOME` is a harness pi-home, so daemon paths hang off the config root

The harness gives every Session a private `HOME` that is a pi-home, not the user's. Anything the
daemon or an MCP process needs (`mcp.json`, the runtime env file, tool keys) is therefore named
from the config root, and code that runs inside a Session treats the Session's data root as the
install root instead of reading `HOME`.

Modules: crates/daemon/src/launch.rs, crates/daemon/src/lib.rs
