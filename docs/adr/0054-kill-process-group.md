# Kill a child's process group, not just its leader

rmcp and `stat` kill only the direct child, and a shell or server helper can leave a detached child running in the same group. So `bash` kills the group once the shell status is known, and the MCP client kills the server's group when it drops.

Modules: crates/tools/src/bash.rs, crates/tools/src/mcpclient.rs
