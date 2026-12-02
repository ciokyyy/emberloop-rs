# The runner decides and removes under one lock

`reap_idle` decides which Session to close and removes its handle under the same `handles` lock, so
a prompt that looks the handle up after that point finds none and spawns a fresh harness instead of
racing a harness that is being closed.

Modules: crates/daemon/src/runner.rs
