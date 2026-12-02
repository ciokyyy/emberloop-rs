# read and execute output never spills to a ctx handle

`read` answers with its own lines and `path:raw` is how a model asks for all of them, so its output never becomes a `ctx:` stub. A script inside `execute` filters its own data, so a spill stub there would hide the content the script is working on.

Modules: crates/tools/src/lib.rs, crates/tools/src/execute.rs, crates/tools/src/read.rs
