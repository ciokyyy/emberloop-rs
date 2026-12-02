# The ACP driver ends when its connection does

The driver selects on the agent's transport closing as well as on its command channel: without that branch it outlives its agent and the daemon keeps a dead handle forever. A stalled start aborts the driver so no agent process survives it, a command sent to a closed connection is dropped (the process is gone either way), and a session opened mid-run is kept alive for the connection's life.

Modules: crates/harness-acp/src/lib.rs
