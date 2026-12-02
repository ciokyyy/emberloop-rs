# execute degrades to its builtin stubs when MCP is slow

`execute` asks for MCP tools with a few-second budget so a cold `npx` never stalls a script. A failed or slow MCP start costs the MCP stubs only: the builtin `tools` stubs stay, and the server keeps connecting in the background.

Modules: crates/tools/src/execute.rs
