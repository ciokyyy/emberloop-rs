# The fake MCP server mimics a real one

The scripted server in `fake/fake_mcp.rs` stands in for a real stdio server in the MCP client tests. It spawns a `sleep` grandchild inside its own process group and waits 100 ms after its last reply, so the tests exercise a group kill that must reach the grandchild and a client that reads the reply before the transport closes. Without those two shapes the tests would pass on a server whose helpers leak and whose client races the close.

Modules: crates/tools/fake/fake_mcp.rs
