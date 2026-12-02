# Tool tests pin their environment instead of the host's

The tool tests must pass on a host with or without `rtk`, so the `rtk_rewrite` guards assert the command comes back as written either way. A test that builds a `ToolConfig` pins `env_file` to `None`, because `env_file` otherwise resolves through `HOME` and a parallel jail test swaps `HOME`.

Modules: crates/tools/src/bash.rs, crates/tools/src/execute.rs
