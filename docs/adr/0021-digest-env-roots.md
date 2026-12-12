# A digest takes its roots from `WICK_*` before the config

`Roots::resolve` reads `WICK_SESSION_DIR` and `WICK_GLOBAL_SKILLS` before the config
file, because the digest runs from `bash` inside a Session, where the environment hands it paths
and no config file is available.

Modules: crates/daemon/src/digest.rs
