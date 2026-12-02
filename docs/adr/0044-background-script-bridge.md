# A background script keeps a bridge that outlives the call

A background `execute` job outlives the tool call, so its socket listener gets a `Toolbox` clone without the REPL and the active bridge state is cloned before any await. The python command runs with `-u` so the job log shows what the script printed so far, and it cannot `exec` the interpreter away because the shell trap writes the job's exit sidecar.

Modules: crates/tools/src/execute.rs
