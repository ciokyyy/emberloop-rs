# A script's image read rides the execute result

A script's `tools.read` of an image answers marker text, and the picture itself is attached to the `execute` call's own MCP result, exactly as a direct `read` hands one to the model. The bridge protocol stays text-only.

Modules: crates/tools/src/execute.rs
